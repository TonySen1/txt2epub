//! 章节结构识别：候选标题规则引擎 + 文档级校验 + 分卷/合并策略。

use crate::text;
use regex::Regex;
use std::sync::OnceLock;

/// 识别模式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectionMode {
    /// 自动：内置规则（第 N 章 / Chapter N / 楔子 / 序章 …）
    Auto,
    /// 自定义正则：匹配到的行视为标题
    Pattern(String),
    /// 不识别标题，按字数均分成卷
    BySize,
}

impl Default for DetectionMode {
    fn default() -> Self {
        DetectionMode::Auto
    }
}

#[derive(Debug, Clone)]
pub struct ChapterOptions {
    pub mode: DetectionMode,
    /// 标题最大长度（字符数），超出视为正文
    pub max_title_chars: usize,
    /// 小于该字数的分卷并入相邻分卷
    pub min_chapter_chars: usize,
    /// 大于该字数的分卷在段落边界处切开
    pub max_chapter_chars: usize,
    /// 丢弃正文前的目录列表
    pub drop_source_toc: bool,
}

impl Default for ChapterOptions {
    fn default() -> Self {
        Self {
            mode: DetectionMode::Auto,
            max_title_chars: 42,
            min_chapter_chars: 200,
            max_chapter_chars: 40_000,
            drop_source_toc: true,
        }
    }
}

/// 正文块。标题不放在这里，它属于章节。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Paragraph(String),
    Separator,
}

#[derive(Debug, Clone)]
pub struct Chapter {
    pub title: String,
    pub blocks: Vec<Block>,
    pub chars: usize,
}

impl Chapter {
    fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), blocks: Vec::new(), chars: 0 }
    }

    fn push(&mut self, block: Block) {
        if let Block::Paragraph(text) = &block {
            self.chars += text.chars().count();
        }
        self.blocks.push(block);
    }

    fn absorb(&mut self, other: &mut Chapter) {
        let mut blocks = std::mem::take(&mut other.blocks);
        self.blocks.append(&mut blocks);
        self.chars += other.chars;
    }
}

#[derive(Debug, Clone)]
pub struct Outline {
    pub chapters: Vec<Chapter>,
    /// 命中的识别方式，给界面展示用
    pub detected_by: &'static str,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Chapter,
    Volume,
    Special,
    English,
    NumericDot,
}

#[derive(Debug, Clone)]
struct Candidate {
    title: String,
    family: Family,
}

const CN_DIGITS: &str = "0-9０-９零〇一二三四五六七八九十百千万两壹贰叁肆伍陆柒捌玖拾佰仟廿卅";

fn cn_chapter() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(r"^第\s*[{CN_DIGITS}]{{1,12}}\s*[章回节節话話幕]")).expect("cn chapter regex")
    })
}

fn cn_volume() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(r"^第\s*[{CN_DIGITS}]{{1,12}}\s*[卷部篇集]")).expect("cn volume regex")
    })
}

fn cn_special() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(序章|序言|序曲|序|楔子|引子|引言|前言|后记|後記|尾声|尾聲|终章|終章|结局|結局|番外|外传|外傳|附录|附錄|完本感言|作者的话|作者的話|本书完|全書完|写在前面|寫在前面)(\s|$|[:：、·\-—（(]|[0-9０-９])",
        )
        .expect("cn special regex")
    })
}

fn english() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(chapter|chap\.?|part|prologue|epilogue|interlude|foreword|afterword|book)\b\s*[0-9ivxlcdm]*",
        )
        .expect("english regex")
    })
}

fn numeric_dot() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(r"^[{CN_DIGITS}]{{1,4}}\s*[\.、．:：]\s*\S")).expect("numeric dot regex")
    })
}

/// 单行是否为候选标题。
fn classify(line: &str, max_title_chars: usize) -> Option<Candidate> {
    let trimmed = line.trim();
    let width = trimmed.chars().count();
    if width == 0 || width > max_title_chars {
        return None;
    }
    // 以成句标点开头或收尾的，几乎一定是正文
    let first = trimmed.chars().next()?;
    if matches!(first, '。' | '，' | '、' | '！' | '？' | '：' | '；' | '”' | '』' | '」' | ')' | '）') {
        return None;
    }
    let last = trimmed.chars().last()?;
    if matches!(last, '，' | '、' | '：' | ':' | '；' | ';' | '“' | '‘' | '《' | '（' | '(' | '…') {
        return None;
    }
    // 句中标点过多说明是正文
    let sentence_marks = trimmed.chars().filter(|c| matches!(c, '。' | '！' | '？' | '，' | '；')).count();
    if sentence_marks > 1 {
        return None;
    }
    if trimmed.chars().filter(|c| *c == '。').count() > 0 && width > 24 {
        return None;
    }
    let family = if cn_volume().is_match(trimmed) {
        Family::Volume
    } else if cn_chapter().is_match(trimmed) {
        Family::Chapter
    } else if cn_special().is_match(trimmed) {
        Family::Special
    } else if english().is_match(trimmed) {
        Family::English
    } else if numeric_dot().is_match(trimmed) {
        Family::NumericDot
    } else {
        return None;
    };
    Some(Candidate { title: trimmed.to_string(), family })
}

fn custom_candidate(line: &str, re: &Regex) -> Option<Candidate> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !re.is_match(trimmed) {
        return None;
    }
    Some(Candidate { title: trimmed.to_string(), family: Family::Special })
}

/// 主入口：把物理行装配成章节结构。
pub fn build(lines: &[String], options: &ChapterOptions) -> Outline {
    let mut warnings = Vec::new();
    let wrap_width = text::hard_wrap_width(lines);
    let custom = match &options.mode {
        DetectionMode::Pattern(pattern) => Regex::new(pattern).ok(),
        _ => None,
    };
    if matches!(options.mode, DetectionMode::Pattern(_)) && custom.is_none() {
        warnings.push("自定义正则无效，已回退到自动识别".to_string());
    }

    // 第一遍：候选标题
    let mut candidates: Vec<Option<Candidate>> = Vec::with_capacity(lines.len());
    for line in lines {
        let candidate = if let Some(re) = &custom {
            custom_candidate(line, re)
        } else if matches!(options.mode, DetectionMode::BySize) {
            None
        } else {
            classify(line, options.max_title_chars)
        };
        candidates.push(candidate);
    }

    // 第二遍：文档级校验
    let numeric_count = candidates.iter().flatten().filter(|c| c.family == Family::NumericDot).count();
    if numeric_count < 3 {
        for slot in candidates.iter_mut() {
            if slot.as_ref().is_some_and(|c| c.family == Family::NumericDot) {
                *slot = None;
            }
        }
    }
    let mut skip = vec![false; lines.len()];
    if options.drop_source_toc && custom.is_none() && !matches!(options.mode, DetectionMode::BySize) {
        drop_front_toc(lines, &mut candidates, &mut skip, &mut warnings);
    }

    // 第三遍：装配
    let mut chapters: Vec<Chapter> = Vec::new();
    let mut current = Chapter::new("");
    let mut buffer = String::new();
    let mut buffer_width = 0usize;

    for (index, line) in lines.iter().enumerate() {
        if skip[index] {
            continue;
        }
        let heading = candidates[index].as_ref();
        if let Some(candidate) = heading {
            flush_paragraph(&mut current, &mut buffer);
            buffer_width = 0;
            if !current.title.is_empty() || current.chars > 0 {
                chapters.push(std::mem::replace(&mut current, Chapter::new(candidate.title.clone())));
            } else {
                current.title = candidate.title.clone();
            }
            continue;
        }
        if text::is_noise(line) {
            continue;
        }
        if text::is_separator(line) {
            flush_paragraph(&mut current, &mut buffer);
            buffer_width = 0;
            current.push(Block::Separator);
            continue;
        }
        if line.trim().is_empty() {
            flush_paragraph(&mut current, &mut buffer);
            buffer_width = 0;
            continue;
        }
        // 硬换行合并：上一行未收句且已接近列宽时，接到同一段落
        let width = line.chars().count();
        if !buffer.is_empty()
            && wrap_width.is_some_and(|target| buffer_width + 4 >= target)
            && !text::ends_sentence(&buffer)
        {
            join_inline(&mut buffer, line);
        } else {
            flush_paragraph(&mut current, &mut buffer);
            buffer.push_str(line);
        }
        buffer_width = width;
    }
    flush_paragraph(&mut current, &mut buffer);
    if !current.title.is_empty() || current.chars > 0 {
        chapters.push(current);
    }

    // 前置内容（标题为空的第一个分卷）
    if let Some(first) = chapters.first() {
        if first.title.is_empty() && chapters.len() > 1 && first.chars < options.min_chapter_chars {
            // 书前小字（书名/作者/简介）并入第一个正式章节
            let mut head = chapters.remove(0);
            if let Some(next) = chapters.first_mut() {
                let mut blocks = std::mem::take(&mut head.blocks);
                blocks.append(&mut next.blocks);
                next.blocks = blocks;
                next.chars += head.chars;
            }
        } else if first.title.is_empty() {
            if let Some(entry) = chapters.first_mut() {
                entry.title = "前言".to_string();
            }
        }
    }

    let heading_count = candidates.iter().flatten().count();
    // 只丢弃空分卷；同名不删正文，避免误删内容
    chapters.retain(|chapter| chapter.chars > 0 || !chapter.title.is_empty());

    if heading_count == 0 {
        // 一个标题都没认出来：按字数分卷，避免整本书变成一块
        chapters = chunk_by_size(chapters, options);
        warnings.push("未识别到章节标题，已按字数分卷".to_string());
    } else {
        merge_short(&mut chapters, options);
        split_long(&mut chapters, options);
    }

    let detected_by = if custom.is_some() {
        "自定义正则"
    } else if matches!(options.mode, DetectionMode::BySize) {
        "按大小分卷"
    } else if heading_count > 0 {
        "自动识别"
    } else {
        "未识别到标题"
    };

    Outline { chapters, detected_by, warnings }
}

fn join_inline(buffer: &mut String, line: &str) {
    let last_cjk = buffer.chars().last().is_some_and(crate::util::is_cjk);
    let first_cjk = line.chars().next().is_some_and(crate::util::is_cjk);
    if !last_cjk && !first_cjk {
        buffer.push(' ');
    }
    buffer.push_str(line);
}

fn flush_paragraph(chapter: &mut Chapter, buffer: &mut String) {
    let text = buffer.trim();
    if !text.is_empty() {
        chapter.push(Block::Paragraph(text.to_string()));
    }
    buffer.clear();
}

/// 丢掉正文开头的目录：连续多个候选标题且中间没有正文。
fn drop_front_toc(
    lines: &[String],
    candidates: &mut [Option<Candidate>],
    skip: &mut [bool],
    warnings: &mut Vec<String>,
) {
    // 目录只可能出现在正文之前：以第一行长正文为界
    let first_body = lines
        .iter()
        .position(|line| line.chars().count() >= 60 && !line.trim().is_empty())
        .unwrap_or(lines.len());
    let front: Vec<(usize, String)> = candidates
        .iter()
        .enumerate()
        .take(first_body)
        .filter_map(|(index, candidate)| {
            candidate.as_ref().map(|found| (index, found.title.clone()))
        })
        .collect();
    if front.len() < 3 {
        return;
    }
    // 判定依据：目录条目会在正文里再次出现；真正的首个标题只出现一次
    // “目录 / Contents”这类标签行本身也算目录的一部分
    for (index, line) in lines.iter().enumerate().take(first_body) {
        let label = line.trim().trim_end_matches(['：', ':']);
        if matches!(label, "目录" | "目 录" | "目錄" | "contents" | "CONTENTS" | "Contents" | "table of contents")
        {
            skip[index] = true;
        }
    }
    let mut dropped = 0usize;
    for (row, title) in front {
        let repeats_later = candidates
            .iter()
            .skip(row + 1)
            .flatten()
            .any(|candidate| candidate.title == title);
        if repeats_later {
            candidates[row] = None;
            skip[row] = true;
            dropped += 1;
        }
    }
    if dropped >= 3 {
        warnings.push(format!("已忽略正文前的目录（{} 行）", dropped));
    }
}

fn chunk_by_size(chapters: Vec<Chapter>, options: &ChapterOptions) -> Vec<Chapter> {
    let mut all: Vec<Block> = Vec::new();
    let mut title = String::new();
    for chapter in chapters {
        if title.is_empty() && !chapter.title.is_empty() {
            title = chapter.title.clone();
        }
        all.extend(chapter.blocks);
    }
    let total: usize = all
        .iter()
        .map(|block| match block {
            Block::Paragraph(text) => text.chars().count(),
            Block::Separator => 0,
        })
        .sum();
    if total == 0 {
        return Vec::new();
    }
    let limit = options.max_chapter_chars.max(2_000);
    let parts = total.div_ceil(limit).max(1);
    if parts <= 1 {
        let mut chapter = Chapter::new(if title.is_empty() { "正文".to_string() } else { title });
        for block in all {
            chapter.push(block);
        }
        return vec![chapter];
    }
    let mut out: Vec<Chapter> = Vec::with_capacity(parts);
    let mut current = Chapter::new(format!("{}/{}", 1, parts));
    let mut chars = 0usize;
    for block in all {
        let len = match &block {
            Block::Paragraph(text) => text.chars().count(),
            Block::Separator => 0,
        };
        if chars > 0 && chars + len > limit {
            out.push(current);
            current = Chapter::new(format!("{}/{}", out.len() + 1, parts));
            chars = 0;
        }
        chars += len;
        current.push(block);
    }
    if current.chars > 0 {
        out.push(current);
    }
    out
}

fn merge_short(chapters: &mut Vec<Chapter>, options: &ChapterOptions) {
    if options.min_chapter_chars == 0 || chapters.len() < 3 {
        return;
    }
    // 只并入少量"伪标题"碎片：最多并掉四分之一，且合并后不超过单章上限
    let budget = (chapters.len() / 4).max(1);
    let mut merges = 0usize;
    let mut index = 0usize;
    while index < chapters.len() && merges < budget {
        // 只有"碎片章"（短且段落极少）才并入相邻章，正常短章保留结构
        if chapters[index].chars < options.min_chapter_chars && chapters[index].blocks.len() <= 2 {
            if index > 0 {
                let combined = chapters[index - 1].chars + chapters[index].chars;
                if combined <= options.max_chapter_chars {
                    let mut piece = chapters.remove(index);
                    chapters[index - 1].absorb(&mut piece);
                    merges += 1;
                    continue;
                }
            } else {
                let mut piece = chapters.remove(0);
                let mut blocks = std::mem::take(&mut piece.blocks);
                blocks.append(&mut chapters[0].blocks);
                chapters[0].blocks = blocks;
                chapters[0].text_prepend(piece.chars);
                merges += 1;
                continue;
            }
        }
        index += 1;
    }
}

fn split_long(chapters: &mut Vec<Chapter>, options: &ChapterOptions) {
    let limit = options.max_chapter_chars;
    if limit == 0 {
        return;
    }
    let mut out: Vec<Chapter> = Vec::with_capacity(chapters.len());
    for chapter in chapters.drain(..) {
        if chapter.chars <= limit {
            out.push(chapter);
            continue;
        }
        let parts = chapter.chars.div_ceil(limit);
        let mut pieces: Vec<Chapter> = Vec::new();
        let mut current = Chapter::new(chapter.title.clone());
        let mut chars = 0usize;
        for block in chapter.blocks {
            let len = match &block {
                Block::Paragraph(text) => text.chars().count(),
                Block::Separator => 0,
            };
            if chars > 0 && chars + len > limit {
                pieces.push(current);
                current = Chapter::new(chapter.title.clone());
                chars = 0;
            }
            chars += len;
            current.push(block);
        }
        if current.chars > 0 {
            pieces.push(current);
        }
        let total = pieces.len().max(parts);
        for (index, mut piece) in pieces.into_iter().enumerate() {
            piece.title = format!("{}（{}）", chapter.title, chinese_number(index + 1, total));
            out.push(piece);
        }
    }
    *chapters = out;
}

fn chinese_number(value: usize, _total: usize) -> String {
    const DIGITS: [&str; 10] = ["零", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    if value <= 10 {
        return DIGITS[value % 10].to_string();
    }
    if value < 20 {
        return format!("十{}", DIGITS[value - 10]);
    }
    value.to_string()
}

impl Chapter {
    fn text_prepend(&mut self, chars: usize) {
        self.chars += chars;
    }
}