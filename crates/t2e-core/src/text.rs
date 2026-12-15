//! 文本规范化：换行统一、行首空白清理、分页/盗版尾巴剔除、硬换行探测。

/// 句子结束标点（中英文）。
const SENTENCE_END: &[char] = &[
    '。', '！', '？', '…', '”', '』', '」', '）', ')', '；', '：', '.', '!', '?', '"', '\'',
];

/// 盗版站点常见尾巴与广告行，长度受限以免误删正文。
const NOISE_MARKERS: &[&str] = &[
    "請記住本站", "请记住本站", "笔趣阁", "筆趣閣", "无弹窗", "無彈窗", "全文阅读", "全文閱讀",
    "最新章节", "最新章節", "本章未完", "点击下一页", "點擊下一頁", "手机阅读", "手機閱讀",
    "txt下载", "TXT下载", "免费阅读", "免費閱讀", "首发地址", "首發地址", "更新最快",
    "本章完", "欲知后事如何", "請收藏", "请收藏", "加入书签", "加入書籤",
];

/// 把原始文本切成"物理行"，同时清掉 CR、行尾空白与不可见字符。
pub fn split_lines(raw: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::with_capacity(raw.len() / 24 + 16);
    for raw_line in raw.split('\n') {
        let line = raw_line.trim_end_matches(['\r', ' ', '\t', '\u{0c}', '\u{feff}']);
        let line = line.trim_start_matches([' ', '\t', '\u{3000}', '\u{feff}']);
        lines.push(line.to_string());
    }
    lines
}

/// 中国人写的长篇小说常被按固定列宽硬折行；用长度直方图判断是否如此。
pub fn hard_wrap_width(lines: &[String]) -> Option<usize> {
    let mut histogram = std::collections::HashMap::new();
    let mut counted = 0usize;
    for line in lines {
        let width = line.chars().count();
        if !(12..=120).contains(&width) {
            continue;
        }
        counted += 1;
        *histogram.entry(width).or_insert(0usize) += 1;
    }
    if counted < 24 {
        return None;
    }
    let (&mode, &mode_count) = histogram.iter().max_by_key(|(_, count)| **count)?;
    let near = histogram
        .iter()
        .filter(|(width, _)| (**width as isize - mode as isize).abs() <= 1)
        .map(|(_, count)| *count)
        .sum::<usize>();
    if mode_count * 100 / counted >= 18 && near * 100 / counted >= 34 {
        Some(mode)
    } else {
        None
    }
}

/// 该行以句末标点收尾（说明是完整段落，不该和下一行合并）。
pub fn ends_sentence(line: &str) -> bool {
    line.chars()
        .rev()
        .find(|c| !c.is_whitespace())
        .is_some_and(|c| SENTENCE_END.contains(&c))
}

/// 分隔线：`---`、`***`、`===`、`◇◇◇` 等。
pub fn is_separator(line: &str) -> bool {
    let trimmed: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    if trimmed.len() < 3 {
        return false;
    }
    let first = trimmed[0];
    if !matches!(first, '-' | '—' | '*' | '=' | '~' | '_' | '·' | '◇' | '◆' | '☆' | '★' | '#' | '▪' | '■')
    {
        return false;
    }
    trimmed.iter().all(|c| *c == first)
}

/// 分页标记、站点广告、纯数字页码等应当直接丢弃的行。
pub fn is_noise(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let width = trimmed.chars().count();
    if width > 64 {
        return false;
    }
    if NOISE_MARKERS.iter().any(|marker| trimmed.contains(marker)) {
        return true;
    }
    // 纯数字页码：单独一行，可带括号/横线/顿号
    let digits = trimmed
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '第' | '页' | '頁'))
        .count();
    let others = width - digits;
    if digits > 0 && others <= 4 && trimmed.chars().any(|c| c.is_ascii_digit()) {
        let has_letter = trimmed.chars().any(|c| c.is_alphabetic() && !matches!(c, '第' | '页' | '頁'));
        if !has_letter {
            return true;
        }
    }
    // 裸网址
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed.starts_with("www."))
        && !trimmed.contains(' ')
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_page_numbers_and_ads() {
        assert!(is_noise("- 12 -"));
        assert!(is_noise("第 3 页"));
        assert!(is_noise("请记住本站域名 www.example.com"));
        assert!(!is_noise("他翻到第 12 页，停住了。"));
    }

    #[test]
    fn detects_hard_wrap() {
        let mut lines = Vec::new();
        for _ in 0..40 {
            lines.push("他抬头看向远处的山峦，心里忽然安静下来，像是有人在耳边轻声说话。".to_string());
        }
        let width = hard_wrap_width(&lines);
        assert!(width.is_some());
    }

    #[test]
    fn separator_lines() {
        assert!(is_separator("***"));
        assert!(is_separator("————————"));
        assert!(!is_separator("——他说"));
    }
}