//! t2e-core：TXT → EPUB 3 转换核心。
//!
//! 分层：`encoding`（探测解码）→ `text`（行规范化）→ `chapter`（章节识别）→
//! `epub`（排版与打包），`cover` 负责生成封面，`cancel` 提供取消信号。
//! GUI 只需要 [`Document`] 与 [`ConvertOptions`] 两个入口。

pub mod cancel;
pub mod chapter;
pub mod cover;
pub mod encoding;
pub mod epub;
pub mod text;
pub mod util;

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use chapter::ChapterOptions;

/// 统一错误类型。
#[derive(Debug)]
pub enum Error {
    /// 文件读写失败
    Io(std::io::Error),
    /// EPUB 编码/打包失败
    Encode(String),
    /// 源文本没有可用内容
    Empty,
    /// 参数或输入无效
    InvalidInput(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(err) => write!(f, "读写失败：{err}"),
            Error::Encode(message) => write!(f, "EPUB 生成失败：{message}"),
            Error::Empty => write!(f, "文本内容为空，无法转换"),
            Error::InvalidInput(message) => write!(f, "输入无效：{message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::Io(err)
    }
}

/// 书籍元数据。
#[derive(Debug, Clone)]
pub struct Meta {
    pub title: String,
    pub author: String,
    pub language: String,
    pub publisher: String,
    pub description: String,
    pub identifier: String,
}

impl Meta {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            author: String::new(),
            language: "zh".to_string(),
            publisher: String::new(),
            description: String::new(),
            identifier: util::book_identifier(),
        }
    }

    /// 标识符为空时补一个新的 urn:uuid。
    pub fn identifier_or_new(&self) -> String {
        let trimmed = self.identifier.trim();
        if trimmed.is_empty() {
            util::book_identifier()
        } else {
            trimmed.to_string()
        }
    }
}

impl Default for Meta {
    fn default() -> Self {
        Self::new("未命名")
    }
}

/// 排版参数。
#[derive(Debug, Clone)]
pub struct TypographyOptions {
    pub indent_em: f32,
    pub line_height: f32,
    pub paragraph_gap_em: f32,
    pub justify: bool,
    pub font_family: String,
}

impl Default for TypographyOptions {
    fn default() -> Self {
        Self {
            indent_em: 2.0,
            line_height: 1.75,
            paragraph_gap_em: 0.6,
            justify: true,
            font_family: "Source Han Serif SC, Noto Serif SC, Songti SC, SimSun, serif".to_string(),
        }
    }
}

impl TypographyOptions {
    /// 转成打包用的样式；`accent` 用封面点缀色，保证 CSS 与封面同调。
    pub fn to_epub_style(&self, accent: &str) -> epub::Style {
        epub::Style {
            indent_em: self.indent_em,
            line_height: self.line_height,
            paragraph_gap_em: self.paragraph_gap_em,
            justify: self.justify,
            font_family: self.font_family.clone(),
            accent: accent.to_string(),
        }
    }
}

/// 封面开关与配色。
#[derive(Debug, Clone)]
pub struct CoverOptions {
    pub enabled: bool,
    pub accent: String,
    /// 用户导入的封面图（PNG/JPEG）；设置后优先于自动生成
    pub image: Option<PathBuf>,
}

impl Default for CoverOptions {
    fn default() -> Self {
        Self { enabled: false, accent: cover::ACCENT.to_string(), image: None }
    }
}

/// 转换参数。
#[derive(Debug, Clone, Default)]
pub struct ConvertOptions {
    pub meta: Meta,
    pub chapters: ChapterOptions,
    pub typography: TypographyOptions,
    pub cover: CoverOptions,
}

/// 源文件信息。
#[derive(Debug, Clone)]
pub struct SourceInfo {
    pub path: PathBuf,
    pub encoding: &'static str,
    pub had_bom: bool,
    pub confidence: u8,
    pub lossy: bool,
    pub bytes: u64,
}

/// 章节识别结果摘要。
#[derive(Debug, Clone)]
pub struct Outline {
    pub chapters: Vec<chapter::Chapter>,
    pub detected_by: &'static str,
    pub warnings: Vec<String>,
    pub total_chars: usize,
    pub paragraphs: usize,
}

/// 转换进度。
#[derive(Debug, Clone, Copy)]
pub enum Progress {
    Analyzing,
    Outlined { chapters: usize, chars: usize },
    Writing { index: usize, total: usize },
    Cover,
    Finished { bytes: u64 },
}

/// 转换结果。
#[derive(Debug, Clone)]
pub struct Summary {
    pub output: PathBuf,
    pub bytes: u64,
    pub chapters: usize,
    pub chars: usize,
    pub encoding: &'static str,
    pub cover: bool,
    pub elapsed_ms: u128,
    pub warnings: Vec<String>,
}

/// 一篇已经解码、切行的源文本。
#[derive(Debug, Clone)]
pub struct Document {
    lines: Vec<String>,
    info: SourceInfo,
}

impl Document {
    /// 读文件 → 探测编码 → 解码 → 切物理行。
    pub fn load(path: &Path) -> Result<Document, Error> {
        let bytes = std::fs::read(path)?;
        let decoded = encoding::decode(&bytes);
        let info = SourceInfo {
            path: path.to_path_buf(),
            encoding: decoded.label,
            had_bom: decoded.had_bom,
            confidence: decoded.confidence,
            lossy: decoded.lossy,
            bytes: bytes.len() as u64,
        };
        Ok(Document { lines: text::split_lines(&decoded.text), info })
    }

    /// 直接从内存文本构造（测试、剪贴板粘贴）。
    pub fn from_text(text: &str) -> Document {
        Document {
            lines: text::split_lines(text),
            info: SourceInfo {
                path: PathBuf::new(),
                encoding: "UTF-8",
                had_bom: false,
                confidence: 255,
                lossy: false,
                bytes: text.len() as u64,
            },
        }
    }

    pub fn info(&self) -> &SourceInfo {
        &self.info
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// 没有任何非空行时视为空文档。
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|line| line.trim().is_empty())
    }

    /// 识别章节结构。
    pub fn outline(&self, options: &ChapterOptions) -> Result<Outline, Error> {
        if self.is_empty() {
            return Err(Error::Empty);
        }
        let built = chapter::build(&self.lines, options);
        if built.chapters.is_empty() {
            return Err(Error::Empty);
        }
        let mut warnings = built.warnings;
        if self.info.lossy {
            warnings.push(format!("编码推测可能有误（{}），部分字符可能已损坏", self.info.encoding));
        }
        let total_chars = built.chapters.iter().map(|chapter| chapter.chars).sum();
        let paragraphs = built
            .chapters
            .iter()
            .flat_map(|chapter| chapter.blocks.iter())
            .filter(|block| matches!(block, chapter::Block::Paragraph(_)))
            .count();
        Ok(Outline {
            chapters: built.chapters,
            detected_by: built.detected_by,
            warnings,
            total_chars,
            paragraphs,
        })
    }

    /// 预览片段（自带内联样式的 HTML）。
    pub fn preview(&self, outline: &Outline, index: usize, typography: &TypographyOptions) -> String {
        let accent = CoverOptions::default().accent;
        epub::html_preview(&outline.chapters, index, &typography.to_epub_style(&accent))
    }

    /// 识别 → 可选封面 → 打包 EPUB。
    pub fn convert(
        &self,
        output: &Path,
        options: &ConvertOptions,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Summary, Error> {
        let started = Instant::now();
        progress(Progress::Analyzing);
        let outline = self.outline(&options.chapters)?;
        progress(Progress::Outlined {
            chapters: outline.chapters.len(),
            chars: outline.total_chars,
        });

        let cover_image = if let Some(path) = options.cover.image.as_deref() {
            progress(Progress::Cover);
            Some(
                cover::from_file(path)
                    .map_err(|error| Error::InvalidInput(format!("封面：{error}")))?,
            )
        } else if options.cover.enabled {
            progress(Progress::Cover);
            let design = cover::CoverDesign {
                title: options.meta.title.clone(),
                author: options.meta.author.clone(),
                accent: options.cover.accent.clone(),
                paper: cover::PAPER.to_string(),
                ink: cover::INK.to_string(),
                muted: cover::MUTED.to_string(),
            };
            cover::generate(&design)
        } else {
            None
        };

        let style = options.typography.to_epub_style(&options.cover.accent);
        let mut writing = |index: usize, total: usize| {
            progress(Progress::Writing { index, total });
        };
        let bytes = epub::write(
            output,
            &options.meta,
            &outline.chapters,
            &style,
            cover_image.as_ref(),
            &mut writing,
        )?;

        let summary = Summary {
            output: output.to_path_buf(),
            bytes,
            chapters: outline.chapters.len(),
            chars: outline.total_chars,
            encoding: self.info.encoding,
            cover: cover_image.is_some(),
            elapsed_ms: started.elapsed().as_millis(),
            warnings: outline.warnings,
        };
        progress(Progress::Finished { bytes });
        Ok(summary)
    }
}

/// 默认输出路径：同目录 `<stem>.epub`。
pub fn default_output_path(input: &Path) -> PathBuf {
    let stem = input.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default();
    let stem = if stem.trim().is_empty() { "book".to_string() } else { stem };
    input.with_file_name(format!("{}.epub", util::safe_file_stem(&stem)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_text() -> String {
        let mut text = String::from("测试书名\n测试作者\n\n");
        for index in 1..=3 {
            text.push_str(&format!("第{index}章 试读\n\n"));
            for _ in 0..45 {
                text.push_str("他抬起头，天色已经暗下来，远处的山影压在窗上。\n");
            }
            text.push('\n');
        }
        text
    }

    fn temp_dir() -> PathBuf {
        let mut dir = std::env::temp_dir();
        dir.push(format!("t2e-lib-{}", std::process::id()));
        dir
    }

    #[test]
    fn default_path_swaps_extension() {
        let path = default_output_path(Path::new("C:/books/某书.txt"));
        assert_eq!(path.file_name().unwrap().to_string_lossy(), "某书.epub");
    }

    #[test]
    fn outline_and_preview_work() {
        let document = Document::from_text(&sample_text());
        let outline = document.outline(&ChapterOptions::default()).unwrap();
        assert!(outline.chapters.len() >= 2);
        assert!(outline.total_chars > 0);
        assert!(outline.paragraphs > 0);

        let html = document.preview(&outline, 0, &TypographyOptions::default());
        assert!(html.contains("t2e-preview"));
        assert!(html.contains("<p>"));
    }

    #[test]
    fn empty_document_is_rejected() {
        let document = Document::from_text("  \n\n   \n");
        assert!(document.is_empty());
        assert!(matches!(document.outline(&ChapterOptions::default()), Err(Error::Empty)));
    }

    #[test]
    fn convert_writes_epub_and_reports_progress() {
        let dir = temp_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("book.epub");
        let document = Document::from_text(&sample_text());
        let mut options = ConvertOptions::default();
        options.meta = Meta::new("测试书名");
        options.meta.author = "测试作者".to_string();

        let mut events = Vec::new();
        let mut progress = |event: Progress| events.push(event);
        let summary = document.convert(&output, &options, &mut progress).unwrap();

        assert_eq!(summary.output, output);
        assert!(summary.bytes > 0);
        assert_eq!(summary.bytes, std::fs::metadata(&output).unwrap().len());
        assert!(summary.chapters >= 2);
        assert!(summary.chars > 0);
        assert!(!summary.cover);

        assert!(matches!(events.first(), Some(Progress::Analyzing)));
        assert!(matches!(events.last(), Some(Progress::Finished { .. })));
        assert!(events.iter().any(|event| matches!(event, Progress::Writing { .. })));

        let data = std::fs::read(&output).unwrap();
        assert_eq!(&data[..4], b"PK\x03\x04");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn imported_cover_is_embedded_and_uses_image_media_type() {
        let dir = std::env::temp_dir().join("t2e_import_cover");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let cover_path = dir.join("my-cover.png");
        let pixmap = tiny_skia::Pixmap::new(40, 60).unwrap();
        std::fs::write(&cover_path, pixmap.encode_png().unwrap()).unwrap();

        let document = Document::from_text("第一章 起\n正文一。\n\n第二章 承\n正文二。\n");
        let output = dir.join("book.epub");
        let options = ConvertOptions {
            meta: Meta::new("导入封面测试"),
            cover: CoverOptions { enabled: false, image: Some(cover_path), ..Default::default() },
            ..Default::default()
        };
        let mut ignore = |_: Progress| {};
        let summary = document.convert(&output, &options, &mut ignore).unwrap();
        assert!(summary.cover, "导入封面应被写入");

        let data = std::fs::read(&output).unwrap();
        let text = String::from_utf8_lossy(&data);
        assert!(text.contains("OEBPS/images/cover.png"), "包内应有封面图条目");
        assert!(text.contains("OEBPS/text/cover.xhtml"), "包内应有封面页");

        // 无效图片应给出明确错误而不是静默丢弃封面
        let bad = dir.join("bad.png");
        std::fs::write(&bad, b"not an image").unwrap();
        let bad_options = ConvertOptions {
            meta: Meta::new("坏封面"),
            cover: CoverOptions { image: Some(bad), ..Default::default() },
            ..Default::default()
        };
        let error = document.convert(&output, &bad_options, &mut ignore).unwrap_err();
        assert!(error.to_string().contains("封面"), "错误信息应指向封面问题: {error}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}