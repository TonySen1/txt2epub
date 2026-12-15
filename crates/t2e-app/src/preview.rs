//! 把核心返回的预览 HTML 片段拆成可渲染的块，避免在界面里塞一个完整的 HTML 引擎。

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading(String),
    Paragraph(String),
    Break,
}

/// 解析 `<h1>` / `<p>` / `<hr>` 结构，其余标签一律剥掉。
pub fn parse(html: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut rest = html;

    while let Some(start) = rest.find('<') {
        let tag_end = match rest[start..].find('>') {
            Some(offset) => start + offset,
            None => break,
        };
        let tag = rest[start + 1..tag_end].trim().to_ascii_lowercase();
        let body_start = tag_end + 1;

        if tag.starts_with("h1") {
            if let Some(close) = rest[body_start..].find("</h1>") {
                let text = clean(&rest[body_start..body_start + close]);
                if !text.is_empty() {
                    blocks.push(Block::Heading(text));
                }
                rest = &rest[body_start + close + 5..];
                continue;
            }
        }
        if tag.starts_with("p") {
            if let Some(close) = rest[body_start..].find("</p>") {
                let text = clean(&rest[body_start..body_start + close]);
                if !text.is_empty() {
                    blocks.push(Block::Paragraph(text));
                }
                rest = &rest[body_start + close + 4..];
                continue;
            }
        }
        if tag.starts_with("hr") {
            blocks.push(Block::Break);
        }
        rest = &rest[body_start..];
    }
    blocks
}

fn clean(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut in_tag = false;
    for ch in fragment.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    unescape(&out).trim().to_string()
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_heading_paragraphs_and_separator() {
        let html = "<div class=\"t2e-preview\"><style>p{}</style><h1>第一章 风起</h1><p>他抬头。</p><hr class=\"sep\"/><p>风停了 &amp; 雨住了。</p></div>";
        let blocks = parse(html);
        assert_eq!(blocks.len(), 4);
        assert_eq!(blocks[0], Block::Heading("第一章 风起".to_string()));
        assert_eq!(blocks[1], Block::Paragraph("他抬头。".to_string()));
        assert_eq!(blocks[2], Block::Break);
        assert_eq!(blocks[3], Block::Paragraph("风停了 & 雨住了。".to_string()));
    }

    #[test]
    fn strips_inline_tags_and_skips_empty() {
        let html = "<h1>第一章</h1><p><span>强调</span> 正文</p><p></p>";
        let blocks = parse(html);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[1], Block::Paragraph("强调 正文".to_string()));
    }

    #[test]
    fn handles_truncated_fragment() {
        let blocks = parse("<h1>标题</h1><p>被截断的段落");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0], Block::Heading("标题".to_string()));
    }
}