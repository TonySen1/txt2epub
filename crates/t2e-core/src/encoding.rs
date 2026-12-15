//! 编码探测与解码：BOM 优先，其次 UTF-16 奇偶零字节，再次 UTF-8 校验，最后 chardetng 统计推测。

use encoding_rs::{BIG5, GB18030, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};

/// 解码结果。`label` 是给用户看的编码名（如 `UTF-8`、`GB18030`）。
#[derive(Debug, Clone)]
pub struct Decoded {
    pub text: String,
    pub label: &'static str,
    pub had_bom: bool,
    /// 0–255，越高越可信；BOM 或严格 UTF-8 校验成功时为 255。
    pub confidence: u8,
    /// 解码时出现过替换字符（说明推测不准）。
    pub lossy: bool,
}

pub fn decode(bytes: &[u8]) -> Decoded {
    if bytes.is_empty() {
        return Decoded {
            text: String::new(),
            label: "UTF-8",
            had_bom: false,
            confidence: 255,
            lossy: false,
        };
    }

    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return decode_with(UTF_8, rest, "UTF-8", true, 255);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_with(UTF_16LE, rest, "UTF-16 LE", true, 255);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_with(UTF_16BE, rest, "UTF-16 BE", true, 255);
    }

    // 无 BOM 的 UTF-16：ASCII 文本里会出现大量间隔零字节。
    if let Some(guess) = sniff_utf16(bytes) {
        return decode_with(guess.0, bytes, guess.1, false, 200);
    }

    // 严格 UTF-8：很多 TXT 其实已是 UTF-8，先走这条快路。
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Decoded {
            text: text.to_string(),
            label: "UTF-8",
            had_bom: false,
            confidence: 255,
            lossy: false,
        };
    }

    let mut detector = chardetng::EncodingDetector::new();
    detector.feed(bytes, true);
    let encoding = detector.guess(None, true);
    // 中文文本上 chardetng 常给 GB18030：它是 GBK 的严格超集，解码更安全。
    let (encoding, label): (&'static encoding_rs::Encoding, &'static str) =
        if encoding == GB18030 || encoding == BIG5 {
            (encoding, if encoding == GB18030 { "GB18030" } else { "Big5" })
        } else if encoding == WINDOWS_1252 {
            // 西文兜底：1252 能解一切单字节，但中文文件被误判成 1252 时会满屏乱码。
            (GB18030, "GB18030")
        } else {
            (encoding, encoding.name())
        };

    let (text, _, lossy) = encoding.decode(bytes);
    let confidence = if lossy { 60 } else { 170 };
    Decoded {
        text: text.into_owned(),
        label,
        had_bom: false,
        confidence,
        lossy,
    }
}

fn decode_with(
    encoding: &'static encoding_rs::Encoding,
    bytes: &[u8],
    label: &'static str,
    had_bom: bool,
    confidence: u8,
) -> Decoded {
    let (text, _, lossy) = encoding.decode(bytes);
    Decoded {
        text: text.into_owned(),
        label,
        had_bom,
        confidence,
        lossy,
    }
}

/// 通过零字节在奇/偶位置的分布推断 UTF-16。
fn sniff_utf16(bytes: &[u8]) -> Option<(&'static encoding_rs::Encoding, &'static str)> {
    let sample = &bytes[..bytes.len().min(4096)];
    if sample.len() < 4 {
        return None;
    }
    let zeros_even = sample.iter().step_by(2).filter(|b| **b == 0).count();
    let zeros_odd = sample.iter().skip(1).step_by(2).filter(|b| **b == 0).count();
    let pairs = sample.len() / 2;
    if pairs == 0 {
        return None;
    }
    let ratio_even = zeros_even as f32 / pairs as f32;
    let ratio_odd = zeros_odd as f32 / pairs as f32;
    if ratio_odd > 0.6 && ratio_even < 0.1 {
        Some((UTF_16LE, "UTF-16 LE"))
    } else if ratio_even > 0.6 && ratio_odd < 0.1 {
        Some((UTF_16BE, "UTF-16 BE"))
    } else {
        // 全中文的 UTF-16 几乎没有零字节，零字节启发式失效，改用文本合理性兜底
        utf16_text_guess(bytes)
    }
}

/// 兜底：按 UTF-16 严格解码后必须是"以汉字为主的可打印文本"。
/// GBK/Big5 等双字节编码被误读成 UTF-16 时，要么出现孤立代理项（lossy），
/// 要么解出谚文/生僻符号，因此用字符集白名单 + 汉字占比双重把关。
fn utf16_text_guess(bytes: &[u8]) -> Option<(&'static encoding_rs::Encoding, &'static str)> {
    if bytes.len() < 4 || bytes.len() % 2 != 0 || !bytes.iter().any(|b| *b >= 0x80) {
        return None;
    }
    let le = utf16_score(bytes, UTF_16LE);
    let be = utf16_score(bytes, UTF_16BE);
    match (le, be) {
        (Some(le), Some(be)) if be > le => Some((UTF_16BE, "UTF-16 BE")),
        (Some(_), _) => Some((UTF_16LE, "UTF-16 LE")),
        (None, Some(_)) => Some((UTF_16BE, "UTF-16 BE")),
        _ => None,
    }
}

/// 汉字占比（0–100）；不符合"中文文本"特征时返回 None。
fn utf16_score(bytes: &[u8], encoding: &'static encoding_rs::Encoding) -> Option<usize> {
    let (text, _, lossy) = encoding.decode(bytes);
    if lossy || text.is_empty() {
        return None;
    }
    let mut total = 0usize;
    let mut han = 0usize;
    for ch in text.chars() {
        total += 1;
        if !utf16_acceptable(ch) {
            return None;
        }
        if matches!(ch as u32, 0x4E00..=0x9FFF) {
            han += 1;
        }
    }
    let score = han * 100 / total.max(1);
    if score >= 50 { Some(score) } else { None }
}

fn utf16_acceptable(ch: char) -> bool {
    let code = ch as u32;
    matches!(code,
        0x09 | 0x0A | 0x0D | 0x20..=0x7E
        | 0x00B7
        | 0x2000..=0x206F
        | 0x3000..=0x303F
        | 0x4E00..=0x9FFF
        | 0xFE10..=0xFE1F
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_without_bom() {
        let d = decode("第一章 风起".as_bytes());
        assert_eq!(d.label, "UTF-8");
        assert!(!d.lossy);
        assert_eq!(d.text, "第一章 风起");
    }

    #[test]
    fn utf8_with_bom() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("正文".as_bytes());
        let d = decode(&bytes);
        assert!(d.had_bom);
        assert_eq!(d.text, "正文");
    }

    #[test]
    fn gb18030_chinese() {
        let (bytes, _, _) = GB18030.encode("第一章 风起\n他抬起头。");
        let d = decode(&bytes);
        assert_eq!(d.text, "第一章 风起\n他抬起头。");
        assert!(d.label.contains("GB"));
    }

    #[test]
    fn utf16le_without_bom() {
        let mut bytes = Vec::new();
        for unit in "第一章".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let d = decode(&bytes);
        assert_eq!(d.text, "第一章");
        assert_eq!(d.label, "UTF-16 LE");
    }
}