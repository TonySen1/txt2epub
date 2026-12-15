//! 封面生成：手写 SVG（纸质扉页风格）→ resvg 光栅化 → PNG。
//!
//! 任何一步失败都返回 `None`，由调用方跳过封面，不影响正文转换。

use std::sync::{Arc, OnceLock};

use crate::util;

/// 米色纸面。
pub const PAPER: &str = "#F4F0E9";
/// 墨色正文。
pub const INK: &str = "#1A1714";
/// 灰褐色辅助文字。
pub const MUTED: &str = "#6B6459";
/// 砖红点缀色。
pub const ACCENT: &str = "#C2562F";

/// 封面尺寸（像素）。
pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 1800;

const TITLE_FONT: &str = "Source Han Serif SC, Noto Serif SC, Songti SC, SimSun, serif";
const SANS_FONT: &str = "Microsoft YaHei, Segoe UI, sans-serif";

/// 标题折行宽度（按显示宽度计，CJK 记 2），约等于 880px @96px 字号。
const TITLE_UNITS: usize = 18;
/// 标题最多行数。
const TITLE_LINES: usize = 4;
/// 点缀横线所在高度。
const RULE_Y: f32 = 640.0;
/// 点缀横线长度。
const RULE_WIDTH: f32 = 240.0;
/// 标题块的视觉中心。
const CENTER_Y: f32 = 900.0;

/// 光栅化后的封面图。
#[derive(Debug, Clone)]
pub struct CoverImage {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
    pub width: u32,
    pub height: u32,
}

/// 封面版式参数。
#[derive(Debug, Clone)]
pub struct CoverDesign {
    pub title: String,
    pub author: String,
    /// 点缀色，如 `#C2562F`
    pub accent: String,
    /// 纸面色，如 `#F4F0E9`
    pub paper: String,
    /// 正文字色，如 `#1A1714`
    pub ink: String,
    /// 辅助文字色，如 `#6B6459`
    pub muted: String,
}

impl Default for CoverDesign {
    fn default() -> Self {
        Self {
            title: String::new(),
            author: String::new(),
            accent: ACCENT.to_string(),
            paper: PAPER.to_string(),
            ink: INK.to_string(),
            muted: MUTED.to_string(),
        }
    }
}

/// 生成封面 PNG；失败（字体库缺失、SVG 解析失败、光栅化失败）时返回 `None`。
pub fn generate(design: &CoverDesign) -> Option<CoverImage> {
    let svg = render_svg(design);

    let mut options = usvg::Options::default();
    options.font_family = TITLE_FONT.to_string();
    options.fontdb = font_database();
    options.languages = vec!["zh".to_string(), "en".to_string()];

    let tree = usvg::Tree::from_str(&svg, &options).ok()?;
    let tree_size = tree.size();
    if tree_size.width() <= 0.0 || tree_size.height() <= 0.0 {
        return None;
    }

    let mut pixmap = tiny_skia::Pixmap::new(WIDTH, HEIGHT)?;
    let transform = tiny_skia::Transform::from_scale(
        WIDTH as f32 / tree_size.width(),
        HEIGHT as f32 / tree_size.height(),
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let bytes = pixmap.encode_png().ok()?;
    Some(CoverImage { bytes, media_type: "image/png", width: WIDTH, height: HEIGHT })
}

/// 生成封面 SVG 源码（单独暴露，便于检查版式）。
pub fn render_svg(design: &CoverDesign) -> String {
    let paper = sanitize_color(&design.paper, PAPER);
    let ink = sanitize_color(&design.ink, INK);
    let muted = sanitize_color(&design.muted, MUTED);
    let accent = sanitize_color(&design.accent, ACCENT);

    let raw_title = design.title.trim();
    let raw_title = if raw_title.is_empty() { "未命名" } else { raw_title };
    let lines = util::wrap_by_width(raw_title, TITLE_UNITS, TITLE_LINES);
    let font_size = match lines.len() {
        0..=2 => 96.0_f32,
        3 => 84.0,
        _ => 72.0,
    };
    let line_height = font_size * 1.32;
    let title_height = if lines.is_empty() {
        0.0
    } else {
        font_size + line_height * (lines.len() as f32 - 1.0)
    };

    let author = design.author.trim();
    let author_size = 40.0_f32;
    let gap = 96.0_f32;
    let block_height = title_height + if author.is_empty() { 0.0 } else { gap + author_size };
    let mut top = CENTER_Y - block_height / 2.0;
    if top < RULE_Y + 104.0 {
        top = RULE_Y + 104.0;
    }
    let first_baseline = top + font_size * 0.88;

    let mut svg = String::with_capacity(1536);
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{WIDTH}\" height=\"{HEIGHT}\" viewBox=\"0 0 {WIDTH} {HEIGHT}\">"
    ));
    // 纸面
    svg.push_str(&format!("<rect x=\"0\" y=\"0\" width=\"{WIDTH}\" height=\"{HEIGHT}\" fill=\"{paper}\"/>"));
    // 标题块上方的点缀横线
    svg.push_str(&format!(
        "<rect x=\"{x}\" y=\"{RULE_Y}\" width=\"{RULE_WIDTH}\" height=\"2\" fill=\"{accent}\"/>",
        x = num(600.0 - RULE_WIDTH / 2.0)
    ));

    // 书名
    for (index, line) in lines.iter().enumerate() {
        let baseline = first_baseline + line_height * index as f32;
        svg.push_str(&format!(
            "<text x=\"600\" y=\"{y}\" text-anchor=\"middle\" font-family=\"{TITLE_FONT}\" font-size=\"{size}\" fill=\"{ink}\" letter-spacing=\"1\">{text}</text>",
            y = num(baseline),
            size = num(font_size),
            text = util::escape(line)
        ));
    }

    // 作者
    if !author.is_empty() {
        let last_baseline = first_baseline + line_height * (lines.len().max(1) as f32 - 1.0);
        let baseline = last_baseline + gap + author_size * 0.78;
        svg.push_str(&format!(
            "<text x=\"600\" y=\"{y}\" text-anchor=\"middle\" font-family=\"{SANS_FONT}\" font-size=\"{size}\" fill=\"{muted}\" letter-spacing=\"6\">{text}</text>",
            y = num(baseline),
            size = num(author_size),
            text = util::escape(author)
        ));
    }

    // 页脚细线与标记
    svg.push_str(&format!(
        "<rect x=\"180\" y=\"1588\" width=\"840\" height=\"1\" fill=\"{muted}\" fill-opacity=\"0.45\"/>"
    ));
    svg.push_str(&format!(
        "<text x=\"600\" y=\"1640\" text-anchor=\"middle\" font-family=\"{SANS_FONT}\" font-size=\"26\" fill=\"{muted}\" letter-spacing=\"10\">EPUB</text>"
    ));
    svg.push_str("</svg>");
    svg
}

/// 系统字体只加载一次，供后续封面复用。
fn font_database() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

/// 只接受 `#RRGGBB` / `#RGB`，其它一律回落到默认色，避免把非法值送进 SVG。
fn sanitize_color(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    let hex = trimmed.strip_prefix('#');
    if let Some(hex) = hex {
        let valid_len = hex.len() == 3 || hex.len() == 6;
        if valid_len && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return trimmed.to_string();
        }
    }
    fallback.to_string()
}

/// 去掉浮点数多余的小数位，让 SVG 源码更干净。
fn num(value: f32) -> String {
    if (value.fract()).abs() < 0.005 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_has_expected_pieces() {
        let design = CoverDesign {
            title: "测试书名".to_string(),
            author: "测试作者".to_string(),
            ..CoverDesign::default()
        };
        let svg = render_svg(&design);
        assert!(svg.starts_with("<svg "));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains(ACCENT));
        assert!(svg.contains(PAPER));
        assert!(svg.contains("测试书名"));
        assert!(svg.contains("测试作者"));
        assert!(svg.contains(">EPUB<"));
    }

    #[test]
    fn invalid_colors_fall_back() {
        assert_eq!(sanitize_color("#C2562F", PAPER), "#C2562F");
        assert_eq!(sanitize_color("#f2f", PAPER), "#f2f");
        assert_eq!(sanitize_color("red", PAPER), PAPER);
        assert_eq!(sanitize_color("#GGGGGG", PAPER), PAPER);
    }

    #[test]
    fn generates_png_with_expected_size() {
        let design = CoverDesign {
            title: "第一章 风起".to_string(),
            author: "某人".to_string(),
            ..CoverDesign::default()
        };
        let Some(cover) = generate(&design) else {
            // 没有可用系统字体时允许失败（此时调用方跳过封面）
            return;
        };
        assert_eq!(cover.media_type, "image/png");
        assert_eq!(cover.width, WIDTH);
        assert_eq!(cover.height, HEIGHT);
        assert_eq!(&cover.bytes[..8], b"\x89PNG\r\n\x1a\n");
        // IHDR 宽高
        let width = u32::from_be_bytes([cover.bytes[16], cover.bytes[17], cover.bytes[18], cover.bytes[19]]);
        let height = u32::from_be_bytes([cover.bytes[20], cover.bytes[21], cover.bytes[22], cover.bytes[23]]);
        assert_eq!((width, height), (WIDTH, HEIGHT));
    }
}