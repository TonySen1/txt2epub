//! 界面文案的中英双语表。
//!
//! 界面只保存结构化状态（阶段、错误类型等），渲染时按当前 [`Lang`] 取文案，
//! 这样切换语言后已有状态与错误提示都会立即跟着变。

use t2e_core::cover::CoverError;

use crate::updater::CheckError;

/// 界面语言。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Zh,
    En,
}

impl Lang {
    pub fn toggled(self) -> Self {
        match self {
            Lang::Zh => Lang::En,
            Lang::En => Lang::Zh,
        }
    }

    pub fn is_zh(self) -> bool {
        self == Lang::Zh
    }

    pub fn strings(self) -> &'static Strings {
        match self {
            Lang::Zh => &ZH,
            Lang::En => &EN,
        }
    }

    /// 「N 章」/「N chapter(s)」。
    pub fn chapters(self, count: usize) -> String {
        match self {
            Lang::Zh => format!("{count} 章"),
            Lang::En if count == 1 => "1 chapter".to_string(),
            Lang::En => format!("{count} chapters"),
        }
    }

    /// 「N 字」/「N char(s)」。
    pub fn chars(self, count: usize) -> String {
        match self {
            Lang::Zh => format!("{count} 字"),
            Lang::En if count == 1 => "1 char".to_string(),
            Lang::En => format!("{count} chars"),
        }
    }

    /// 核心库给出的 `detected_by` 是固定中文常量，这里按语言映射。
    pub fn detected_by(self, raw: &str) -> String {
        match self {
            Lang::Zh => raw.to_string(),
            Lang::En => match raw {
                "自定义正则" => "Custom regex",
                "按大小分卷" => "Split by size",
                "自动识别" => "Auto-detected",
                "未识别到标题" => "No headings found",
                other => other,
            }
            .to_string(),
        }
    }

    /// 状态栏摘要：章节数 · 字数 · 识别方式 · 编码。
    pub fn outline_summary(self, chapters: usize, chars: usize, detected_by: &str, encoding: &str) -> String {
        let detected = self.detected_by(detected_by);
        match self {
            Lang::Zh => format!("{chapters} 章 · {chars} 字 · {detected} · {encoding}"),
            Lang::En => format!("{} · {chars} chars · {detected} · {encoding}", self.chapters(chapters)),
        }
    }

    pub fn writing_progress(self, index: usize, total: usize) -> String {
        match self {
            Lang::Zh => format!("正在写入第 {index} / {total} 章"),
            Lang::En => format!("Writing chapter {index} / {total}"),
        }
    }

    pub fn converted(self, chapters: usize, bytes: u64) -> String {
        let mb = bytes as f64 / 1_048_576.0;
        match self {
            Lang::Zh => format!("已转换 {chapters} 章 · {mb:.1} MB"),
            Lang::En if chapters == 1 => format!("Converted 1 chapter · {mb:.1} MB"),
            Lang::En => format!("Converted {chapters} chapters · {mb:.1} MB"),
        }
    }

    pub fn cover_imported(self, width: u32, height: u32) -> String {
        match self {
            Lang::Zh => format!("封面已导入 · {width}×{height}"),
            Lang::En => format!("Cover imported · {width}×{height}"),
        }
    }

    pub fn update_available(self, version: &str) -> String {
        match self {
            Lang::Zh => format!("有新版本 v{version}"),
            Lang::En => format!("New version v{version} available"),
        }
    }

    pub fn update_failed(self, reason: &str) -> String {
        match self {
            Lang::Zh => format!("检查更新失败：{reason}，点击重试"),
            Lang::En => format!("Update check failed: {reason}. Click to retry"),
        }
    }

    /// 更新检测失败的说明（原来放在 `CheckError::message` 里）。
    pub fn check_error(self, error: &CheckError) -> String {
        let zh = match error {
            CheckError::Network(_) => "网络不可用，稍后可重试",
            CheckError::RateLimited => "请求过于频繁，稍后再试",
            CheckError::Http(_) => "",
            CheckError::Invalid => "更新信息格式异常",
        };
        match (self, error) {
            (Lang::Zh, CheckError::Http(code)) => format!("更新服务返回 {code}"),
            (Lang::En, CheckError::Network(_)) => "Network unavailable; try again later".to_string(),
            (Lang::En, CheckError::RateLimited) => "Too many requests; try again later".to_string(),
            (Lang::En, CheckError::Http(code)) => format!("Update service returned HTTP {code}"),
            (Lang::En, CheckError::Invalid) => "Unexpected update metadata format".to_string(),
            (Lang::Zh, _) => zh.to_string(),
        }
    }

    /// 导入封面失败的原因（带「封面：」前缀）。
    pub fn cover_error(self, error: CoverError) -> String {
        let body = match error {
            CoverError::Unreadable => match self {
                Lang::Zh => "无法读取该图片文件",
                Lang::En => "Could not read the image file",
            },
            CoverError::TooLarge => match self {
                Lang::Zh => "图片超过 24 MB，请先压缩后再导入",
                Lang::En => "Image exceeds 24 MB; compress it before importing",
            },
            CoverError::Unsupported => match self {
                Lang::Zh => "仅支持 PNG 或 JPEG 格式的封面图",
                Lang::En => "Only PNG or JPEG covers are supported",
            },
        };
        match self {
            Lang::Zh => format!("封面：{body}"),
            Lang::En => format!("Cover: {body}"),
        }
    }

    /// 核心库错误（[`t2e_core::Error`]）的说明。
    pub fn core_error(self, error: &t2e_core::Error) -> String {
        match error {
            t2e_core::Error::Io(source) => match self {
                Lang::Zh => format!("读写失败：{source}"),
                Lang::En => format!("I/O error: {source}"),
            },
            t2e_core::Error::Encode(detail) => match self {
                Lang::Zh => format!("EPUB 生成失败：{detail}"),
                Lang::En => format!("EPUB generation failed: {detail}"),
            },
            t2e_core::Error::Empty => match self {
                Lang::Zh => "文本内容为空，无法转换".to_string(),
                Lang::En => "The text is empty; nothing to convert".to_string(),
            },
            t2e_core::Error::InvalidInput(detail) => match self {
                Lang::Zh => format!("输入无效：{detail}"),
                Lang::En => format!("Invalid input: {detail}"),
            },
        }
    }
}

/// 静态界面文案。两种语言各一份，字段一一对应。
pub struct Strings {
    // 顶栏
    pub subtitle: &'static str,
    pub open_txt: &'static str,
    pub cancel: &'static str,
    pub convert_save: &'static str,
    // 输入框占位
    pub ph_title: &'static str,
    pub ph_author: &'static str,
    pub ph_lang: &'static str,
    pub ph_regex: &'static str,
    // 文件对话框
    pub dlg_txt_filter: &'static str,
    pub dlg_choose_txt: &'static str,
    pub dlg_image_filter: &'static str,
    pub dlg_choose_cover: &'static str,
    // 空态
    pub empty_drop: &'static str,
    pub empty_support: &'static str,
    // 通用
    pub untitled: &'static str,
    // 章节结构 / 预览
    pub chapters_section: &'static str,
    pub untitled_chapter: &'static str,
    pub preview_section: &'static str,
    pub preview_empty: &'static str,
    // 右栏
    pub meta_section: &'static str,
    pub cover_section: &'static str,
    pub cover_chosen: &'static str,
    pub remove: &'static str,
    pub choose_image: &'static str,
    pub cover_imported_hint: &'static str,
    pub cover_hint: &'static str,
    pub detect_section: &'static str,
    pub mode_auto: &'static str,
    pub mode_size: &'static str,
    pub mode_regex: &'static str,
    pub max_chars_label: &'static str,
    pub typo_section: &'static str,
    pub justify: &'static str,
    pub cover_output_section: &'static str,
    pub auto_cover: &'static str,
    pub output_none: &'static str,
    pub change_output: &'static str,
    // 状态栏
    pub status_ready: &'static str,
    pub status_reading: &'static str,
    pub status_parsing: &'static str,
    pub status_converting: &'static str,
    pub status_cancelling: &'static str,
    pub status_read_failed: &'static str,
    pub status_convert_failed: &'static str,
    pub reveal: &'static str,
    pub checking_update: &'static str,
    pub up_to_date: &'static str,
    pub update_no_asset: &'static str,
    // 错误
    pub err_cancelled: &'static str,
    pub err_unreadable: &'static str,
}

impl Strings {
    /// 供测试遍历全部字段，防止新增文案漏填英文。
    #[cfg(test)]
    pub fn all(&self) -> Vec<&'static str> {
        vec![
            self.subtitle,
            self.open_txt,
            self.cancel,
            self.convert_save,
            self.ph_title,
            self.ph_author,
            self.ph_lang,
            self.ph_regex,
            self.dlg_txt_filter,
            self.dlg_choose_txt,
            self.dlg_image_filter,
            self.dlg_choose_cover,
            self.empty_drop,
            self.empty_support,
            self.untitled,
            self.chapters_section,
            self.untitled_chapter,
            self.preview_section,
            self.preview_empty,
            self.meta_section,
            self.cover_section,
            self.cover_chosen,
            self.remove,
            self.choose_image,
            self.cover_imported_hint,
            self.cover_hint,
            self.detect_section,
            self.mode_auto,
            self.mode_size,
            self.mode_regex,
            self.max_chars_label,
            self.typo_section,
            self.justify,
            self.cover_output_section,
            self.auto_cover,
            self.output_none,
            self.change_output,
            self.status_ready,
            self.status_reading,
            self.status_parsing,
            self.status_converting,
            self.status_cancelling,
            self.status_read_failed,
            self.status_convert_failed,
            self.reveal,
            self.checking_update,
            self.up_to_date,
            self.update_no_asset,
            self.err_cancelled,
            self.err_unreadable,
        ]
    }
}

pub const ZH: Strings = Strings {
    subtitle: "纯文本转 EPUB 3",
    open_txt: "打开 TXT",
    cancel: "取消",
    convert_save: "转换并保存",
    ph_title: "默认取文件名",
    ph_author: "佚名",
    ph_lang: "zh",
    ph_regex: "^第.{1,6}章",
    dlg_txt_filter: "文本文件",
    dlg_choose_txt: "选择 TXT 文件",
    dlg_image_filter: "图片",
    dlg_choose_cover: "选择封面图片",
    empty_drop: "把 .txt 拖进来，或点右上角「打开 TXT」",
    empty_support: "支持 UTF-8 / GBK / Big5，自动识别章节",
    untitled: "未命名",
    chapters_section: "章节结构",
    untitled_chapter: "正文",
    preview_section: "排版预览",
    preview_empty: "选择左侧章节查看排版预览",
    meta_section: "元数据",
    cover_section: "封面",
    cover_chosen: "已选择图片",
    remove: "移除",
    choose_image: "选择图片…",
    cover_imported_hint: "使用导入的封面，自动生成已让位",
    cover_hint: "PNG 或 JPEG，建议竖版 1200×1800",
    detect_section: "章节识别",
    mode_auto: "自动",
    mode_size: "按大小",
    mode_regex: "正则",
    max_chars_label: "单章上限",
    typo_section: "排版",
    justify: "两端对齐",
    cover_output_section: "封面与输出",
    auto_cover: "自动生成封面",
    output_none: "尚未选择输出位置",
    change_output: "更改位置",
    status_ready: "就绪",
    status_reading: "正在读取文件",
    status_parsing: "正在解析章节",
    status_converting: "正在转换",
    status_cancelling: "正在取消",
    status_read_failed: "读取失败",
    status_convert_failed: "转换失败",
    reveal: "打开文件夹",
    checking_update: "正在检查更新…",
    up_to_date: "已是最新",
    update_no_asset: "有新版本发布，暂无安装包",
    err_cancelled: "已取消转换",
    err_unreadable: "无法读取该文件",
};

pub const EN: Strings = Strings {
    subtitle: "Plain text to EPUB 3",
    open_txt: "Open TXT",
    cancel: "Cancel",
    convert_save: "Convert & Save",
    ph_title: "Defaults to file name",
    ph_author: "Anonymous",
    ph_lang: "zh",
    ph_regex: r"^Chapter\s+\d+",
    dlg_txt_filter: "Text files",
    dlg_choose_txt: "Choose a TXT file",
    dlg_image_filter: "Images",
    dlg_choose_cover: "Choose a cover image",
    empty_drop: "Drop a .txt here, or click \"Open TXT\" in the top-right",
    empty_support: "Supports UTF-8 / GBK / Big5; detects chapters automatically",
    untitled: "Untitled",
    chapters_section: "Chapters",
    untitled_chapter: "Body",
    preview_section: "Preview",
    preview_empty: "Select a chapter on the left to preview its typography",
    meta_section: "Metadata",
    cover_section: "Cover",
    cover_chosen: "Image selected",
    remove: "Remove",
    choose_image: "Choose image…",
    cover_imported_hint: "Imported cover in use; auto-generated cover is skipped",
    cover_hint: "PNG or JPEG; portrait 1200×1800 recommended",
    detect_section: "Chapter detection",
    mode_auto: "Auto",
    mode_size: "By size",
    mode_regex: "Regex",
    max_chars_label: "Chapter limit",
    typo_section: "Typography",
    justify: "Justify",
    cover_output_section: "Cover & output",
    auto_cover: "Generate cover",
    output_none: "No output location chosen",
    change_output: "Change location",
    status_ready: "Ready",
    status_reading: "Reading file",
    status_parsing: "Detecting chapters",
    status_converting: "Converting",
    status_cancelling: "Cancelling",
    status_read_failed: "Read failed",
    status_convert_failed: "Conversion failed",
    reveal: "Open folder",
    checking_update: "Checking for updates…",
    up_to_date: "Up to date",
    update_no_asset: "New release found, but no package for this platform yet",
    err_cancelled: "Conversion cancelled",
    err_unreadable: "Could not read this file",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_between_chinese_and_english() {
        assert_eq!(Lang::default(), Lang::Zh);
        assert_eq!(Lang::Zh.toggled(), Lang::En);
        assert_eq!(Lang::En.toggled(), Lang::Zh);
        assert!(Lang::Zh.is_zh());
        assert!(!Lang::En.is_zh());
    }

    #[test]
    fn every_string_is_filled_in_both_languages() {
        for lang in [Lang::Zh, Lang::En] {
            for (index, text) in lang.strings().all().into_iter().enumerate() {
                assert!(!text.trim().is_empty(), "{lang:?} 第 {index} 条文案为空");
            }
        }
        assert_eq!(Lang::Zh.strings().all().len(), Lang::En.strings().all().len());
    }

    #[test]
    fn english_and_chinese_differ() {
        for (zh, en) in Lang::Zh.strings().all().into_iter().zip(Lang::En.strings().all()) {
            if zh == "zh" {
                // 语言代码占位在两种语言下都保留 "zh"
                assert_eq!(zh, en);
            } else {
                assert_ne!(zh, en, "中英文案不应相同：{zh}");
            }
        }
    }

    #[test]
    fn dynamic_text_uses_both_languages() {
        assert_eq!(Lang::Zh.writing_progress(2, 9), "正在写入第 2 / 9 章");
        assert_eq!(Lang::En.writing_progress(2, 9), "Writing chapter 2 / 9");
        assert_eq!(Lang::Zh.chapters(8), "8 章");
        assert_eq!(Lang::En.chapters(1), "1 chapter");
        assert_eq!(Lang::En.chapters(8), "8 chapters");
        assert_eq!(Lang::Zh.chars(8), "8 字");
        assert_eq!(Lang::En.chars(1), "1 char");
        assert_eq!(Lang::En.chars(8), "8 chars");
        assert_eq!(Lang::Zh.detected_by("自动识别"), "自动识别");
        assert_eq!(Lang::En.detected_by("自动识别"), "Auto-detected");
        assert_eq!(Lang::En.detected_by("自定义正则"), "Custom regex");
        assert_eq!(Lang::En.detected_by("未知"), "未知");
        assert_eq!(
            Lang::Zh.outline_summary(8, 1234, "自动识别", "UTF-8"),
            "8 章 · 1234 字 · 自动识别 · UTF-8"
        );
        assert_eq!(
            Lang::En.outline_summary(8, 1234, "自动识别", "UTF-8"),
            "8 chapters · 1234 chars · Auto-detected · UTF-8"
        );
        assert_eq!(Lang::Zh.converted(8, 2_097_152), "已转换 8 章 · 2.0 MB");
        assert_eq!(Lang::En.converted(8, 2_097_152), "Converted 8 chapters · 2.0 MB");
        assert_eq!(Lang::En.converted(1, 1_048_576), "Converted 1 chapter · 1.0 MB");
        assert_eq!(Lang::Zh.cover_imported(600, 900), "封面已导入 · 600×900");
        assert_eq!(Lang::En.cover_imported(600, 900), "Cover imported · 600×900");
        assert_eq!(Lang::Zh.update_available("0.2.0"), "有新版本 v0.2.0");
        assert_eq!(Lang::En.update_available("0.2.0"), "New version v0.2.0 available");
        assert_eq!(Lang::Zh.update_failed("网络不可用"), "检查更新失败：网络不可用，点击重试");
        assert_eq!(
            Lang::En.update_failed("Network unavailable"),
            "Update check failed: Network unavailable. Click to retry"
        );
    }

    #[test]
    fn check_errors_are_localized() {
        assert_eq!(Lang::Zh.check_error(&CheckError::RateLimited), "请求过于频繁，稍后再试");
        assert_eq!(Lang::En.check_error(&CheckError::RateLimited), "Too many requests; try again later");
        assert_eq!(Lang::Zh.check_error(&CheckError::Http(503)), "更新服务返回 503");
        assert_eq!(Lang::En.check_error(&CheckError::Http(503)), "Update service returned HTTP 503");
        assert_eq!(Lang::Zh.check_error(&CheckError::Invalid), "更新信息格式异常");
        assert_eq!(Lang::En.check_error(&CheckError::Invalid), "Unexpected update metadata format");
    }

    #[test]
    fn cover_errors_are_localized() {
        assert_eq!(Lang::Zh.cover_error(CoverError::TooLarge), "封面：图片超过 24 MB，请先压缩后再导入");
        assert_eq!(
            Lang::En.cover_error(CoverError::TooLarge),
            "Cover: Image exceeds 24 MB; compress it before importing"
        );
        assert_eq!(Lang::Zh.cover_error(CoverError::Unsupported), "封面：仅支持 PNG 或 JPEG 格式的封面图");
        assert_eq!(
            Lang::En.cover_error(CoverError::Unsupported),
            "Cover: Only PNG or JPEG covers are supported"
        );
    }

    #[test]
    fn core_errors_are_localized() {
        let empty = t2e_core::Error::Empty;
        assert_eq!(Lang::Zh.core_error(&empty), "文本内容为空，无法转换");
        assert_eq!(Lang::En.core_error(&empty), "The text is empty; nothing to convert");
        let invalid = t2e_core::Error::InvalidInput("bad range".to_string());
        assert_eq!(Lang::Zh.core_error(&invalid), "输入无效：bad range");
        assert_eq!(Lang::En.core_error(&invalid), "Invalid input: bad range");
    }
}
