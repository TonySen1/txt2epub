//! 界面色彩与排版令牌。深色中性底 + 单一暖色强调，见 docs/design.md。

use gpui::px;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;

/// 画布底。
pub const CANVAS: u32 = 0x101010;
/// 面板底。
pub const SURFACE: u32 = 0x161616;
/// 卡片 / hover 底。
pub const RAISED: u32 = 0x1D1D1D;
/// 内嵌区域（预览、输入框）底。
pub const SUNKEN: u32 = 0x0B0B0B;
/// 主文字。
pub const TEXT: u32 = 0xEDEDED;
/// 次级文字。
pub const TEXT_SECONDARY: u32 = 0x9A9A9A;
/// 弱化文字。
pub const TEXT_MUTED: u32 = 0x6E6E6E;
/// 唯一强调色。
pub const ACCENT: u32 = 0xC75C34;
/// 强调色上的文字。
pub const ON_ACCENT: u32 = 0x14100D;
/// 完成态。
pub const SUCCESS: u32 = 0x4E8C64;
/// 警示。
pub const WARNING: u32 = 0xB9892F;
/// 失败。
pub const DANGER: u32 = 0xB4463C;

pub fn color(value: u32) -> Rgba {
    rgb(value)
}

/// 半透明白，用作 1px 分隔线（≤8%）。
pub fn hairline(alpha: f32) -> Hsla {
    hsla(0.0, 0.0, 1.0, alpha)
}

/// 安装深色中性主题，覆盖组件库默认配色。
pub fn install(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    // 组件读的是 tokens，界面读的是 colors；两处都要写，配色才真正生效。
    Theme::update(cx, |theme| {
        let colors = &mut theme.colors;
        colors.background = color(CANVAS).into();
        colors.foreground = color(TEXT).into();
        colors.border = hairline(0.07);
        colors.muted = color(SURFACE).into();
        colors.muted_foreground = color(TEXT_MUTED).into();
        colors.secondary = color(RAISED).into();
        colors.secondary_hover = color(0x242424).into();
        colors.secondary_active = color(0x2B2B2B).into();
        colors.secondary_foreground = color(TEXT).into();

        colors.primary = color(ACCENT).into();
        colors.primary_hover = color(0xD16B43).into();
        colors.primary_active = color(0xB14E2B).into();
        colors.primary_foreground = color(ON_ACCENT).into();
        colors.accent = color(ACCENT).into();
        colors.accent_foreground = color(ON_ACCENT).into();
        colors.ring = color(ACCENT).into();

        colors.input = color(0x1C1C1C).into();
        colors.caret = color(ACCENT).into();
        colors.selection = hsla(0.06, 0.45, 0.45, 0.35);
        colors.progress_bar = color(ACCENT).into();
        colors.scrollbar = color(SURFACE).into();
        colors.scrollbar_thumb = hairline(0.16);
        colors.scrollbar_thumb_hover = hairline(0.26);
        colors.switch = color(ACCENT).into();
        colors.switch_thumb = color(TEXT).into();

        colors.danger = color(DANGER).into();
        colors.success = color(SUCCESS).into();
        colors.warning = color(WARNING).into();
        colors.danger_foreground = color(0xFFFFFF).into();
        colors.success_foreground = color(0x0F1410).into();

        colors.button = color(RAISED).into();
        colors.button_hover = color(0x252525).into();
        colors.button_active = color(0x2C2C2C).into();
        colors.button_foreground = color(TEXT).into();
        colors.button_primary = color(ACCENT).into();
        colors.button_primary_hover = color(0xD16B43).into();
        colors.button_primary_active = color(0xB14E2B).into();
        colors.button_primary_foreground = color(ON_ACCENT).into();
        colors.button_secondary = color(RAISED).into();
        colors.button_secondary_hover = color(0x252525).into();
        colors.button_secondary_active = color(0x2C2C2C).into();
        colors.button_secondary_foreground = color(TEXT).into();
        colors.button_danger = color(DANGER).into();
        colors.button_danger_foreground = color(0xFFFFFF).into();

        colors.popover = color(RAISED).into();
        colors.popover_foreground = color(TEXT).into();
        colors.list = color(SURFACE).into();
        colors.list_hover = color(RAISED).into();
        colors.list_active = color(RAISED).into();
        colors.list_active_border = color(ACCENT).into();
        colors.tab = color(SURFACE).into();
        colors.tab_active = color(RAISED).into();
        colors.tab_bar = color(CANVAS).into();
        colors.sidebar = color(SURFACE).into();
        colors.sidebar_border = hairline(0.06);
        colors.drop_target = hsla(0.06, 0.45, 0.45, 0.18);
        colors.drag_border = color(ACCENT).into();

        theme.radius = px(8.0);
        theme.radius_lg = px(12.0);
        theme.font_family = "Microsoft YaHei UI".into();
        theme.font_size = px(14.0);
        theme.mono_font_family = "Consolas".into();
        theme.shadow = false;
        theme.focus_ring = true;

    });
}