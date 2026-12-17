//! EPUB 3 打包：自带最小 ZIP 写入器（local header / central directory / EOCD）。
//!
//! `zip` crate 在离线环境下无法编译，因此这里按 ZIP 规范手写容器：
//! - 第一项固定为 `mimetype`，**存储不压缩**且不带 extra field（OCF 要求）
//! - 其余条目走原始 deflate（`flate2::write::DeflateEncoder`），压缩不划算时回退存储
//! - 时间戳固定为 1980-01-01，保证产物可复现
//! - 不使用 ZIP64（单个文件都很小）

use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::Path;

use crate::chapter::{Block, Chapter};
use crate::cover::CoverImage;
use crate::{Error, Meta, util};

/// 排版样式，对应 `book.css` 与 GUI 预览共用的一套规则。
#[derive(Debug, Clone)]
pub struct Style {
    pub indent_em: f32,
    pub line_height: f32,
    pub paragraph_gap_em: f32,
    pub justify: bool,
    pub font_family: String,
    pub accent: String,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            indent_em: 2.0,
            line_height: 1.75,
            paragraph_gap_em: 0.6,
            justify: true,
            font_family: "Source Han Serif SC, Noto Serif SC, Songti SC, SimSun, serif".to_string(),
            accent: crate::cover::ACCENT.to_string(),
        }
    }
}

/// 预览里最多呈现的正文字数。
const PREVIEW_CHARS: usize = 4000;

/// 写出 EPUB，返回文件字节数。
///
/// `progress(index, total)` 在写每个章节文件前调用（`index` 从 1 开始）。
pub fn write(
    path: &Path,
    meta: &Meta,
    chapters: &[Chapter],
    style: &Style,
    cover: Option<&CoverImage>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<u64, Error> {
    let identifier = meta.identifier_or_new();
    let language = if meta.language.trim().is_empty() { "zh" } else { meta.language.trim() };
    let stamp = util::modified_stamp();

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let file = std::fs::File::create(path)?;
    let mut zip = ZipWriter::new(Counter::new(io::BufWriter::new(file)));

    // 1. mimetype 必须排第一、必须存储
    zip.store("mimetype", b"application/epub+zip")?;

    // 2. 固定结构
    zip.deflate("META-INF/container.xml", container_xml().as_bytes())?;
    zip.deflate(
        "OEBPS/content.opf",
        package_document(meta, &identifier, language, &stamp, chapters, cover).as_bytes(),
    )?;
    zip.deflate("OEBPS/nav.xhtml", nav_document(meta, language, chapters, cover.is_some()).as_bytes())?;
    zip.deflate("OEBPS/toc.ncx", ncx_document(meta, &identifier, language, chapters).as_bytes())?;
    zip.deflate("OEBPS/css/book.css", css(style).as_bytes())?;

    // 3. 封面
    if let Some(image) = cover {
        // 图片本身已压缩，再 deflate 只会变大，直接存储
        zip.store(&format!("OEBPS/images/{}", image.file_name()), &image.bytes)?;
        zip.deflate(
            "OEBPS/text/cover.xhtml",
            cover_document(meta, language, image).as_bytes(),
        )?;
    }

    // 4. 章节
    let total = chapters.len();
    for (index, chapter) in chapters.iter().enumerate() {
        if crate::cancel::is_cancelled() {
            return Err(Error::InvalidInput("转换已取消".to_string()));
        }
        progress(index + 1, total);
        let name = format!("OEBPS/text/chapter-{:04}.xhtml", index + 1);
        zip.deflate(&name, chapter_document(chapter, meta, language, index).as_bytes())?;
    }

    Ok(zip.finish()?)
}

// ---------------------------------------------------------------------------
// ZIP 容器
// ---------------------------------------------------------------------------

/// 统计实际写出的字节数，同时提供最终文件大小。
struct Counter<W: Write> {
    inner: W,
    written: u64,
}

impl<W: Write> Counter<W> {
    fn new(inner: W) -> Self {
        Self { inner, written: 0 }
    }
}

impl<W: Write> Write for Counter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct Entry {
    name: String,
    crc: u32,
    compressed: u32,
    uncompressed: u32,
    offset: u32,
    method: u16,
}

const SIG_LOCAL: u32 = 0x0403_4b50;
const SIG_CENTRAL: u32 = 0x0201_4b50;
const SIG_EOCD: u32 = 0x0605_4b50;
const VERSION: u16 = 20;
/// bit 11：文件名是 UTF-8（本项目文件名全是 ASCII，置位只是规范做法）
const FLAG_UTF8: u16 = 0x0800;
const METHOD_STORE: u16 = 0;
const METHOD_DEFLATE: u16 = 8;
/// DOS 时间 0，日期 0x0021 = 1980-01-01
const DOS_TIME: u16 = 0x0000;
const DOS_DATE: u16 = 0x0021;

struct ZipWriter<W: Write> {
    out: Counter<W>,
    entries: Vec<Entry>,
}

impl<W: Write> ZipWriter<W> {
    fn new(out: Counter<W>) -> Self {
        Self { out, entries: Vec::new() }
    }

    /// 存储（不压缩）。
    fn store(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        self.push(name, data, false)
    }

    /// deflate；压缩后反而更大时自动回退为存储。
    fn deflate(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        self.push(name, data, true)
    }

    fn push(&mut self, name: &str, data: &[u8], try_deflate: bool) -> io::Result<()> {
        let crc = crc32fast::hash(data);
        let mut deflated: Vec<u8> = Vec::new();
        if try_deflate && !data.is_empty() {
            deflated = deflate_raw(data)?;
        }
        let (method, payload): (u16, &[u8]) = if !deflated.is_empty() && deflated.len() < data.len() {
            (METHOD_DEFLATE, &deflated)
        } else {
            (METHOD_STORE, data)
        };

        let offset = self.out.written;
        if offset > u32::MAX as u64 {
            return Err(io::Error::new(io::ErrorKind::Other, "EPUB 超过 4GB，超出本实现的 ZIP 范围"));
        }
        let name_bytes = name.as_bytes();

        let mut header = Vec::with_capacity(30 + name_bytes.len());
        header.extend_from_slice(&SIG_LOCAL.to_le_bytes());
        header.extend_from_slice(&VERSION.to_le_bytes());
        header.extend_from_slice(&FLAG_UTF8.to_le_bytes());
        header.extend_from_slice(&method.to_le_bytes());
        header.extend_from_slice(&DOS_TIME.to_le_bytes());
        header.extend_from_slice(&DOS_DATE.to_le_bytes());
        header.extend_from_slice(&crc.to_le_bytes());
        header.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        header.extend_from_slice(&(data.len() as u32).to_le_bytes());
        header.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        header.extend_from_slice(&0u16.to_le_bytes()); // extra field 长度 0
        header.extend_from_slice(name_bytes);

        self.out.write_all(&header)?;
        self.out.write_all(payload)?;

        self.entries.push(Entry {
            name: name.to_string(),
            crc,
            compressed: payload.len() as u32,
            uncompressed: data.len() as u32,
            offset: offset as u32,
            method,
        });
        Ok(())
    }

    /// 写中央目录与 EOCD，返回文件总字节数。
    fn finish(mut self) -> io::Result<u64> {
        if self.entries.len() > u16::MAX as usize {
            return Err(io::Error::new(io::ErrorKind::Other, "条目过多"));
        }
        let cd_offset = self.out.written;

        let mut central = Vec::with_capacity(self.entries.len() * 64);
        for entry in &self.entries {
            central.extend_from_slice(&SIG_CENTRAL.to_le_bytes());
            central.extend_from_slice(&VERSION.to_le_bytes()); // version made by
            central.extend_from_slice(&VERSION.to_le_bytes()); // version needed
            central.extend_from_slice(&FLAG_UTF8.to_le_bytes());
            central.extend_from_slice(&entry.method.to_le_bytes());
            central.extend_from_slice(&DOS_TIME.to_le_bytes());
            central.extend_from_slice(&DOS_DATE.to_le_bytes());
            central.extend_from_slice(&entry.crc.to_le_bytes());
            central.extend_from_slice(&entry.compressed.to_le_bytes());
            central.extend_from_slice(&entry.uncompressed.to_le_bytes());
            central.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // extra
            central.extend_from_slice(&0u16.to_le_bytes()); // comment
            central.extend_from_slice(&0u16.to_le_bytes()); // disk start
            central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
            central.extend_from_slice(&entry.offset.to_le_bytes());
            central.extend_from_slice(entry.name.as_bytes());
        }
        self.out.write_all(&central)?;

        let count = self.entries.len() as u16;
        let mut eocd = Vec::with_capacity(22);
        eocd.extend_from_slice(&SIG_EOCD.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes()); // 本磁盘编号
        eocd.extend_from_slice(&0u16.to_le_bytes()); // 中央目录起始磁盘
        eocd.extend_from_slice(&count.to_le_bytes());
        eocd.extend_from_slice(&count.to_le_bytes());
        eocd.extend_from_slice(&(central.len() as u32).to_le_bytes());
        eocd.extend_from_slice(&(cd_offset as u32).to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes()); // 注释长度
        self.out.write_all(&eocd)?;
        self.out.flush()?;

        Ok(self.out.written)
    }
}

/// 原始 deflate（不带 zlib 头），ZIP method 8 要的就是这个。
fn deflate_raw(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
    encoder.write_all(data)?;
    encoder.finish()
}

// ---------------------------------------------------------------------------
// 包内文件
// ---------------------------------------------------------------------------

fn container_xml() -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n");
    out.push_str("  <rootfiles>\n");
    out.push_str(
        "    <rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n",
    );
    out.push_str("  </rootfiles>\n");
    out.push_str("</container>\n");
    out
}

fn package_document(
    meta: &Meta,
    identifier: &str,
    language: &str,
    stamp: &str,
    chapters: &[Chapter],
    cover: Option<&CoverImage>,
) -> String {
    let title = meta.title.trim();
    let title = if title.is_empty() { "未命名" } else { title };
    let author = meta.author.trim();
    let has_cover = cover.is_some();

    let mut out = String::with_capacity(2048);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\" xml:lang=\"{}\">\n",
        util::escape(language)
    ));
    out.push_str("  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
    out.push_str(&format!(
        "    <dc:identifier id=\"bookid\">{}</dc:identifier>\n",
        util::escape(identifier)
    ));
    out.push_str(&format!("    <dc:title>{}</dc:title>\n", util::escape(title)));
    if !author.is_empty() {
        out.push_str(&format!("    <dc:creator id=\"creator\">{}</dc:creator>\n", util::escape(author)));
        out.push_str(
            "    <meta refines=\"#creator\" property=\"role\" scheme=\"marc:relators\">aut</meta>\n",
        );
    }
    out.push_str(&format!("    <dc:language>{}</dc:language>\n", util::escape(language)));
    let publisher = meta.publisher.trim();
    if !publisher.is_empty() {
        out.push_str(&format!("    <dc:publisher>{}</dc:publisher>\n", util::escape(publisher)));
    }
    let description = meta.description.trim();
    if !description.is_empty() {
        out.push_str(&format!("    <dc:description>{}</dc:description>\n", util::escape(description)));
    }
    out.push_str(&format!(
        "    <meta property=\"dcterms:modified\">{}</meta>\n",
        util::escape(stamp)
    ));
    if has_cover {
        // EPUB 2 阅读器靠这个 meta 找封面
        out.push_str("    <meta name=\"cover\" content=\"cover-image\"/>\n");
    }
    out.push_str("  </metadata>\n");

    out.push_str("  <manifest>\n");
    out.push_str("    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n");
    out.push_str("    <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n");
    out.push_str("    <item id=\"css\" href=\"css/book.css\" media-type=\"text/css\"/>\n");
    if let Some(image) = cover {
        let _ = writeln!(
            out,
            "    <item id=\"cover-image\" href=\"images/{}\" media-type=\"{}\" properties=\"cover-image\"/>",
            image.file_name(),
            image.media_type
        );
        out.push_str(
            "    <item id=\"cover-page\" href=\"text/cover.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
        );
    }
    for index in 0..chapters.len() {
        let _ = writeln!(
            out,
            "    <item id=\"chapter-{:04}\" href=\"text/chapter-{:04}.xhtml\" media-type=\"application/xhtml+xml\"/>",
            index + 1,
            index + 1
        );
    }
    out.push_str("  </manifest>\n");

    out.push_str("  <spine toc=\"ncx\">\n");
    if has_cover {
        out.push_str("    <itemref idref=\"cover-page\"/>\n");
    }
    for index in 0..chapters.len() {
        let _ = writeln!(out, "    <itemref idref=\"chapter-{:04}\"/>", index + 1);
    }
    out.push_str("  </spine>\n");
    out.push_str("</package>\n");
    out
}

fn nav_document(meta: &Meta, language: &str, chapters: &[Chapter], has_cover: bool) -> String {
    let book_title = meta.title.trim();
    let book_title = if book_title.is_empty() { "未命名" } else { book_title };

    let mut out = String::with_capacity(1024 + chapters.len() * 96);
    out.push_str(&xhtml_head(&format!("目录 - {book_title}"), language, Some("css/book.css"), None));
    out.push_str("<body>\n");
    out.push_str("  <nav epub:type=\"toc\" id=\"toc\">\n");
    out.push_str("    <h1>目录</h1>\n");
    out.push_str("    <ol>\n");
    for (index, chapter) in chapters.iter().enumerate() {
        let _ = writeln!(
            out,
            "      <li><a href=\"text/chapter-{:04}.xhtml\">{}</a></li>",
            index + 1,
            util::escape(&nav_label(chapter, index))
        );
    }
    out.push_str("    </ol>\n");
    out.push_str("  </nav>\n");
    out.push_str("  <nav epub:type=\"landmarks\" hidden=\"\">\n");
    out.push_str("    <ol>\n");
    if has_cover {
        out.push_str("      <li><a epub:type=\"cover\" href=\"text/cover.xhtml\">封面</a></li>\n");
    }
    out.push_str("      <li><a epub:type=\"toc\" href=\"nav.xhtml\">目录</a></li>\n");
    out.push_str("    </ol>\n");
    out.push_str("  </nav>\n");
    out.push_str("</body>\n</html>\n");
    out
}

fn ncx_document(meta: &Meta, identifier: &str, language: &str, chapters: &[Chapter]) -> String {
    let book_title = meta.title.trim();
    let book_title = if book_title.is_empty() { "未命名" } else { book_title };

    let mut out = String::with_capacity(512 + chapters.len() * 128);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\" xml:lang=\"{}\">\n",
        util::escape(language)
    ));
    out.push_str("  <head>\n");
    out.push_str(&format!(
        "    <meta name=\"dtb:uid\" content=\"{}\"/>\n",
        util::escape(identifier)
    ));
    out.push_str("    <meta name=\"dtb:depth\" content=\"1\"/>\n");
    out.push_str("    <meta name=\"dtb:totalPageCount\" content=\"0\"/>\n");
    out.push_str("    <meta name=\"dtb:maxPageNumber\" content=\"0\"/>\n");
    out.push_str("  </head>\n");
    out.push_str(&format!(
        "  <docTitle><text>{}</text></docTitle>\n",
        util::escape(book_title)
    ));
    out.push_str("  <navMap>\n");
    for (index, chapter) in chapters.iter().enumerate() {
        let _ = writeln!(
            out,
            "    <navPoint id=\"navPoint-{n}\" playOrder=\"{n}\">\n      <navLabel><text>{label}</text></navLabel>\n      <content src=\"text/chapter-{n:04}.xhtml\"/>\n    </navPoint>",
            n = index + 1,
            label = util::escape(&nav_label(chapter, index))
        );
    }
    out.push_str("  </navMap>\n");
    out.push_str("</ncx>\n");
    out
}

fn cover_document(meta: &Meta, language: &str, image: &CoverImage) -> String {
    let book_title = meta.title.trim();
    let book_title = if book_title.is_empty() { "未命名" } else { book_title };

    let mut out = String::new();
    let viewport = if image.width > 0 && image.height > 0 {
        Some(format!("<meta name=\"viewport\" content=\"width={}, height={}\"/>", image.width, image.height))
    } else {
        None
    };
    out.push_str(&xhtml_head(
        &format!("封面 - {book_title}"),
        language,
        Some("../css/book.css"),
        viewport.as_deref(),
    ));
    out.push_str("<body class=\"cover-page\">\n");
    out.push_str(&format!(
        "  <div class=\"cover\"><img src=\"../images/{}\" alt=\"封面\"/></div>\n",
        image.file_name()
    ));
    out.push_str("</body>\n</html>\n");
    out
}

fn chapter_document(chapter: &Chapter, meta: &Meta, language: &str, index: usize) -> String {
    let book_title = meta.title.trim();
    let book_title = if book_title.is_empty() { "未命名" } else { book_title };
    let title = chapter.title.trim();
    // 章节标题为空，或章节回退标题"正文"与书名相同时，不重复印一遍
    let heading = !title.is_empty() && !(title == "正文" && title == book_title);
    let document_title = if title.is_empty() {
        format!("{book_title}（{}）", index + 1)
    } else {
        title.to_string()
    };

    let mut out = String::with_capacity(1024);
    out.push_str(&xhtml_head(&document_title, language, Some("../css/book.css"), None));
    out.push_str("<body>\n");
    out.push_str("  <section epub:type=\"chapter\">\n");
    if heading {
        out.push_str(&format!("    <h1>{}</h1>\n", util::escape(title)));
    }
    for block in &chapter.blocks {
        match block {
            Block::Paragraph(text) => {
                if text.trim().is_empty() {
                    continue;
                }
                out.push_str(&format!("    <p>{}</p>\n", util::escape(text)));
            }
            Block::Separator => out.push_str("    <hr class=\"sep\"/>\n"),
        }
    }
    out.push_str("  </section>\n");
    out.push_str("</body>\n</html>\n");
    out
}

fn xhtml_head(title: &str, language: &str, css_href: Option<&str>, extra: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE html>\n");
    out.push_str(&format!(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"{lang}\" xml:lang=\"{lang}\">\n",
        lang = util::escape(language)
    ));
    out.push_str("<head>\n");
    out.push_str("  <meta charset=\"utf-8\"/>\n");
    out.push_str(&format!("  <title>{}</title>\n", util::escape(title)));
    if let Some(extra) = extra {
        out.push_str(&format!("  {extra}\n"));
    }
    if let Some(href) = css_href {
        out.push_str(&format!("  <link rel=\"stylesheet\" type=\"text/css\" href=\"{}\"/>\n", util::escape(href)));
    }
    out.push_str("</head>\n");
    out
}

/// 目录里显示的章节名：标题为空时用序号兜底。
fn nav_label(chapter: &Chapter, index: usize) -> String {
    let title = chapter.title.trim();
    if title.is_empty() {
        format!("第 {} 部分", index + 1)
    } else {
        title.to_string()
    }
}

/// `book.css`，正文与预览共用同一套规则。
pub fn css(style: &Style) -> String {
    let family = if style.font_family.trim().is_empty() {
        Style::default().font_family
    } else {
        style.font_family.trim().to_string()
    };
    let accent = if style.accent.trim().is_empty() { crate::cover::ACCENT } else { style.accent.trim() };

    let mut out = String::with_capacity(768);
    out.push_str("@charset \"utf-8\";\n\n");
    out.push_str("html, body { margin: 0; padding: 0; }\n\n");
    out.push_str("body {\n");
    let _ = writeln!(out, "  font-family: {family};");
    out.push_str("  font-size: 1em;\n");
    let _ = writeln!(out, "  line-height: {};", number(style.line_height));
    out.push_str("  color: #1a1714;\n");
    out.push_str("  margin: 1.1em 1.4em;\n");
    if style.justify {
        out.push_str("  text-align: justify;\n");
    }
    out.push_str("}\n\n");
    let _ = writeln!(
        out,
        "p {{ text-indent: {}em; margin: 0 0 {}em; }}",
        number(style.indent_em),
        number(style.paragraph_gap_em)
    );
    out.push_str("\n");
    out.push_str("h1 { font-size: 1.35em; font-weight: 600; text-align: center; margin: 2em 0 1.4em; letter-spacing: 0.02em; }\n");
    out.push_str("\n");
    out.push_str(".sep { border: 0; border-top: 1px solid #b9b2a4; width: 6em; margin: 1.6em auto; }\n");
    out.push_str("\n");
    out.push_str("body.cover-page { margin: 0; padding: 0; }\n");
    out.push_str(".cover { margin: 0; padding: 0; text-align: center; }\n");
    out.push_str(".cover img { width: 100%; height: auto; }\n");
    out.push_str("\n");
    out.push_str(".title-block { text-align: center; margin: 6em 2em 0; }\n");
    let _ = writeln!(out, ".title-block .rule {{ width: 4em; height: 2px; background: {accent}; margin: 0 auto 2em; }}");
    out.push_str(".title-block h1 { font-size: 2em; letter-spacing: 0.06em; margin: 0 0 1.2em; }\n");
    out.push_str(".title-block .author { font-size: 1em; color: #6b6459; letter-spacing: 0.08em; }\n");
    out
}

/// HTML 预览片段（自带 `<style>`，可直接塞进 GUI 的预览页）。
pub fn html_preview(chapters: &[Chapter], index: usize, style: &Style) -> String {
    let mut out = String::with_capacity(1024);
    out.push_str("<style>\n");
    out.push_str(&preview_css(style));
    out.push_str("</style>\n<div class=\"t2e-preview\">\n");

    let chapter = match chapters.get(index).or_else(|| chapters.first()) {
        Some(chapter) => chapter,
        None => {
            out.push_str("  <p class=\"empty\">（没有可预览的内容）</p>\n</div>\n");
            return out;
        }
    };

    let title = chapter.title.trim();
    if !title.is_empty() {
        out.push_str(&format!("  <h1>{}</h1>\n", util::escape(title)));
    }

    let mut used = 0usize;
    let mut truncated = false;
    for block in &chapter.blocks {
        if used >= PREVIEW_CHARS {
            out.push_str("  <p class=\"preview-note\">…</p>\n");
            break;
        }
        match block {
            Block::Separator => out.push_str("  <hr class=\"sep\"/>\n"),
            Block::Paragraph(text) => {
                if text.trim().is_empty() {
                    continue;
                }
                let remaining = PREVIEW_CHARS - used;
                let length = text.chars().count();
                let shown: String = if length > remaining {
                    truncated = true;
                    text.chars().take(remaining).collect()
                } else {
                    text.clone()
                };
                used += shown.chars().count();
                out.push_str("  <p>");
                out.push_str(&util::escape(&shown));
                if truncated {
                    out.push('…');
                }
                out.push_str("</p>\n");
                if truncated {
                    break;
                }
            }
        }
    }
    if chapters.len() > 1 {
        out.push_str(&format!(
            "  <p class=\"preview-note\">第 {} / {} 章</p>\n",
            index.min(chapters.len() - 1) + 1,
            chapters.len()
        ));
    }
    out.push_str("</div>\n");
    out
}

fn preview_css(style: &Style) -> String {
    let family = if style.font_family.trim().is_empty() {
        Style::default().font_family
    } else {
        style.font_family.trim().to_string()
    };

    let mut out = String::with_capacity(768);
    out.push_str(".t2e-preview {\n");
    let _ = writeln!(out, "  font-family: {family};");
    out.push_str("  font-size: 1em;\n");
    let _ = writeln!(out, "  line-height: {};", number(style.line_height));
    out.push_str("  color: #1a1714;\n");
    out.push_str("  max-width: 40em;\n");
    out.push_str("  margin: 0 auto;\n");
    out.push_str("  padding: 1.2em 1.4em;\n");
    if style.justify {
        out.push_str("  text-align: justify;\n");
    }
    out.push_str("}\n");
    let _ = writeln!(
        out,
        ".t2e-preview p {{ text-indent: {}em; margin: 0 0 {}em; }}",
        number(style.indent_em),
        number(style.paragraph_gap_em)
    );
    out.push_str(".t2e-preview h1 { font-size: 1.35em; font-weight: 600; text-align: center; margin: 1.6em 0 1.4em; letter-spacing: 0.02em; }\n");
    out.push_str(".t2e-preview .sep { border: 0; border-top: 1px solid #b9b2a4; width: 6em; margin: 1.6em auto; }\n");
    out.push_str(".t2e-preview .preview-note { text-indent: 0; text-align: center; color: #6b6459; font-size: 0.85em; margin-top: 1.4em; }\n");
    out.push_str(".t2e-preview .empty { text-indent: 0; color: #6b6459; text-align: center; }\n");
    out
}

/// `f32` → CSS 数值，去掉多余的零（2.0 → `2`，1.75 → `1.75`）。
fn number(value: f32) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let clamped = value.clamp(0.0, 100.0);
    if (clamped.fract()).abs() < 0.005 {
        format!("{clamped:.0}")
    } else {
        format!("{clamped:.2}").trim_end_matches('0').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_chapters() -> Vec<Chapter> {
        vec![
            Chapter {
                title: "第一章 风起".to_string(),
                blocks: vec![Block::Paragraph("他抬起头，天色已经暗了。".to_string()), Block::Separator],
                chars: 12,
            },
            Chapter {
                title: "第二章 雨落".to_string(),
                blocks: vec![Block::Paragraph("<特殊字符> & 引号\"".to_string())],
                chars: 10,
            },
        ]
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        let mut dir = std::env::temp_dir();
        dir.push(format!("t2e-test-{}-{}", std::process::id(), name));
        dir
    }

    fn read_u16(data: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([data[at], data[at + 1]])
    }

    fn read_u32(data: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
    }

    #[test]
    fn writes_epub_with_stored_mimetype_first() {
        let path = temp_path("basic.epub");
        let meta = Meta::new("测试书名");
        let mut seen = Vec::new();
        let mut progress = |index: usize, total: usize| seen.push((index, total));
        let size = write(&path, &meta, &sample_chapters(), &Style::default(), None, &mut progress).unwrap();

        assert_eq!(seen, vec![(1, 2), (2, 2)]);
        let data = std::fs::read(&path).unwrap();
        assert_eq!(size, data.len() as u64);
        assert_eq!(read_u32(&data, 0), SIG_LOCAL);
        let method = read_u16(&data, 8);
        assert_eq!(method, METHOD_STORE);
        let name_len = read_u16(&data, 26) as usize;
        let extra_len = read_u16(&data, 28) as usize;
        assert_eq!(extra_len, 0);
        let name = std::str::from_utf8(&data[30..30 + name_len]).unwrap();
        assert_eq!(name, "mimetype");
        let payload_start = 30 + name_len;
        assert_eq!(&data[payload_start..payload_start + 20], b"application/epub+zip");
        let compressed = read_u32(&data, 18);
        assert_eq!(compressed as usize, "application/epub+zip".len());

        // EOCD 必须在结尾
        let eocd_at = data.len() - 22;
        assert_eq!(read_u32(&data, eocd_at), SIG_EOCD);
        let entries = read_u16(&data, eocd_at + 10) as usize;
        assert_eq!(entries, 8); // mimetype + container + opf + nav + ncx + css + 2 章
        let cd_offset = read_u32(&data, eocd_at + 16) as usize;
        assert_eq!(read_u32(&data, cd_offset), SIG_CENTRAL);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn chapter_document_escapes_and_uses_section() {
        let meta = Meta::new("书名");
        let chapters = sample_chapters();
        let document = chapter_document(&chapters[1], &meta, "zh", 1);
        assert!(document.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(document.contains("<section epub:type=\"chapter\">"));
        assert!(document.contains("<h1>第二章 雨落</h1>"));
        assert!(document.contains("&lt;特殊字符&gt; &amp; 引号&quot;"));
        assert!(!document.contains("　　"));
    }

    #[test]
    fn preview_is_bounded() {
        let long = "字".repeat(9000);
        let chapters = vec![Chapter {
            title: "长章节".to_string(),
            blocks: vec![Block::Paragraph(long)],
            chars: 9000,
        }];
        let html = html_preview(&chapters, 0, &Style::default());
        assert!(html.contains("class=\"t2e-preview\""));
        assert!(html.contains("<h1>长章节</h1>"));
        assert!(html.contains('…'));
        // 正文最多 4000 字（CSS 与标签不计）
        assert!(html.matches('字').count() <= PREVIEW_CHARS);
    }

    #[test]
    fn css_reflects_style() {
        let style = Style { indent_em: 1.5, line_height: 2.0, paragraph_gap_em: 0.4, justify: false, ..Style::default() };
        let css = css(&style);
        assert!(css.contains("line-height: 2;"));
        assert!(css.contains("text-indent: 1.5em"));
        assert!(css.contains("margin: 0 0 0.4em"));
        assert!(!css.contains("text-align: justify"));
    }
}