//! `txt2epub`：TXT → EPUB 3 命令行转换器（手写参数解析，不依赖 clap）。

use std::path::PathBuf;
use std::process::ExitCode;

use t2e_core::chapter::DetectionMode;
use t2e_core::{CoverOptions, ConvertOptions, Document, Meta, Progress, TypographyOptions, chapter, default_output_path};

const AUTHOR_FALLBACK: &str = "佚名";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("错误：{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        print_help();
        return Err("缺少输入文件".to_string());
    }

    let parsed = match parse_args(args)? {
        Some(parsed) => parsed,
        None => {
            print_help();
            return Ok(());
        }
    };

    let document = Document::load(&parsed.input).map_err(|err| err.to_string())?;
    let info = document.info();
    let options = parsed.options;

    // 先识别一次，好在摘要里报告识别方式与警告
    let outline = document.outline(&options.chapters).map_err(|err| err.to_string())?;

    if !parsed.quiet {
        eprintln!(
            "识别：{} · {} 章 · {} 字",
            outline.detected_by,
            outline.chapters.len(),
            outline.total_chars
        );
    }

    let mut progress = |event: Progress| {
        if parsed.quiet {
            return;
        }
        match event {
            Progress::Analyzing => eprintln!("读取与识别中…"),
            Progress::Outlined { chapters, chars } => {
                eprintln!("章节：{chapters} 章 / {chars} 字")
            }
            Progress::Cover => eprintln!("生成封面…"),
            Progress::Writing { index, total } => {
                eprint!("\r写入 {index}/{total}");
            }
            Progress::Finished { bytes } => {
                eprintln!("\r写入完成 · {bytes} 字节");
            }
        }
    };

    let summary = document.convert(&parsed.output, &options, &mut progress).map_err(|err| err.to_string())?;
    if !parsed.quiet {
        eprint!("\r");
    }

    println!("编码：{}{}", summary.encoding, encoding_note(info));
    println!(
        "章节：{} 章 · {} 字 · 识别方式：{}",
        summary.chapters, summary.chars, outline.detected_by
    );
    println!("输出：{}", summary.output.display());
    println!("体积：{} 字节（{:.1} KB）", summary.bytes, summary.bytes as f64 / 1024.0);
    println!("封面：{}", if summary.cover { "已生成" } else { "无" });
    println!("耗时：{} ms", summary.elapsed_ms);
    for warning in &summary.warnings {
        println!("提示：{warning}");
    }
    Ok(())
}

fn encoding_note(info: &t2e_core::SourceInfo) -> String {
    let bom = if info.had_bom { "，含 BOM" } else { "" };
    let lossy = if info.lossy { "，可能有损" } else { "" };
    format!("（置信度 {}{bom}{lossy}）", info.confidence)
}

struct Parsed {
    input: PathBuf,
    output: PathBuf,
    options: ConvertOptions,
    quiet: bool,
}

/// `None` 表示用户只要帮助。
fn parse_args(args: &[String]) -> Result<Option<Parsed>, String> {
    let mut positional: Vec<String> = Vec::new();
    let mut title: Option<String> = None;
    let mut author: Option<String> = None;
    let mut language: Option<String> = Some("zh".to_string());
    let mut cover = false;
    let mut cover_image: Option<String> = None;
    let mut quiet = false;
    let mut indent = 2.0_f32;
    let mut justify = true;
    let mut max_chars: Option<usize> = None;
    let mut min_chars: Option<usize> = None;
    let mut pattern: Option<String> = None;
    let mut by_size = false;

    let mut index = 0;
    while index < args.len() {
        let raw = args[index].as_str();
        // 支持 `--key=value` 与 `--key value`
        let (flag, inline) = match raw.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (raw, None),
        };

        match flag {
            "--help" | "-h" => return Ok(None),
            "--cover" => cover = true,
            "--cover-image" => cover_image = Some(take_value(&mut index, args, inline, flag)?),
            "--quiet" | "-q" => quiet = true,
            "--no-justify" => justify = false,
            "--justify" => justify = true,
            "--by-size" => by_size = true,
            "--title" => title = Some(take_value(&mut index, args, inline, flag)?),
            "--author" => author = Some(take_value(&mut index, args, inline, flag)?),
            "--lang" => language = Some(take_value(&mut index, args, inline, flag)?),
            "--indent" => {
                let value = take_value(&mut index, args, inline, flag)?;
                indent = value
                    .parse::<f32>()
                    .map_err(|_| format!("--indent 需要数字，收到 {value}"))?;
                if !(0.0..=8.0).contains(&indent) {
                    return Err("--indent 应在 0–8 之间".to_string());
                }
            }
            "--max-chars" => {
                let value = take_value(&mut index, args, inline, flag)?;
                let parsed = value
                    .parse::<usize>()
                    .map_err(|_| format!("--max-chars 需要正整数，收到 {value}"))?;
                if parsed < 500 {
                    return Err("--max-chars 至少为 500".to_string());
                }
                max_chars = Some(parsed);
            }
            "--min-chars" => {
                let value = take_value(&mut index, args, inline, flag)?;
                min_chars = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| format!("--min-chars 需要正整数，收到 {value}"))?,
                );
            }
            "--pattern" => pattern = Some(take_value(&mut index, args, inline, flag)?),
            other if other.starts_with("--") && !other.starts_with("---") => {
                return Err(format!("未知选项 {other}（用 --help 查看用法）"));
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(format!("未知选项 {other}（用 --help 查看用法）"));
            }
            _ => positional.push(raw.to_string()),
        }
        index += 1;
    }

    let input = positional
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| "缺少输入文件（用 --help 查看用法）".to_string())?;
    if positional.len() > 2 {
        return Err(format!("多余的参数：{}", positional[2..].join(" ")));
    }
    let output = positional.get(1).map(PathBuf::from).unwrap_or_else(|| default_output_path(&input));

    if !input.is_file() {
        return Err(format!("找不到输入文件 {}", input.display()));
    }

    let title = match title {
        Some(title) if !title.trim().is_empty() => title,
        _ => input
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "未命名".to_string()),
    };

    let mut meta = Meta::new(title);
    meta.author = match author {
        Some(author) if !author.trim().is_empty() => author,
        _ => AUTHOR_FALLBACK.to_string(),
    };
    if let Some(language) = language {
        if !language.trim().is_empty() {
            meta.language = language;
        }
    }

    let mut chapter_options = chapter::ChapterOptions::default();
    if let Some(max_chars) = max_chars {
        chapter_options.max_chapter_chars = max_chars;
    }
    if let Some(min_chars) = min_chars {
        chapter_options.min_chapter_chars = min_chars;
    }
    chapter_options.mode = match (pattern, by_size) {
        (Some(pattern), _) => DetectionMode::Pattern(pattern),
        (None, true) => DetectionMode::BySize,
        (None, false) => DetectionMode::Auto,
    };

    let options = ConvertOptions {
        meta,
        chapters: chapter_options,
        typography: TypographyOptions { indent_em: indent, justify, ..TypographyOptions::default() },
        cover: CoverOptions { enabled: cover, image: cover_image.map(std::path::PathBuf::from), ..CoverOptions::default() },
    };

    Ok(Some(Parsed { input, output, options, quiet }))
}

fn take_value(index: &mut usize, args: &[String], inline: Option<String>, flag: &str) -> Result<String, String> {
    if let Some(value) = inline {
        return Ok(value);
    }
    *index += 1;
    args.get(*index).cloned().ok_or_else(|| format!("{flag} 缺少参数值"))
}

fn print_help() {
    println!(
        "\
txt2epub {} — 纯文本转 EPUB 3

用法：
  txt2epub <input.txt> [output.epub] [选项]

选项：
  --title <T>       书名，默认取文件名
  --author <A>      作者，默认“{AUTHOR_FALLBACK}”
  --lang <L>        语言标签，默认 zh
  --cover           按书名自动生成封面
  --cover-image <P> 导入指定图片作为封面（PNG/JPEG），优先于 --cover
  --indent <N>      段首缩进（em），默认 2
  --no-justify      关闭两端对齐
  --max-chars <N>   单章最大字数，默认 40000
  --min-chars <N>   单章最小字数，小于则并入相邻章，默认 800
  --pattern <REGEX> 自定义章节标题正则
  --by-size         不识别标题，按字数分卷
  --quiet, -q       不打印进度
  --help, -h        显示本帮助

示例：
  txt2epub 某书.txt --title 某书 --author 某人 --cover",
        env!("CARGO_PKG_VERSION")
    );
}