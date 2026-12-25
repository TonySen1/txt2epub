//! 界面基础件：全部用原生 div 手绘，保持 design.md 的克制视觉。

use crate::theme as t;
use gpui_kit::prelude::*;
use gpui_kit::*;
use gpui_kit::component::{Icon, IconName};

pub fn h_flex_row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn section_label(text: impl Into<SharedString>) -> impl IntoElement {
    let text: SharedString = text.into();
    div()
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t::color(t::TEXT_MUTED))
        .child(text)
}

pub fn muted(text: impl Into<SharedString>) -> impl IntoElement {
    let text: SharedString = text.into();
    div()
        .text_size(px(12.0))
        .text_color(t::color(t::TEXT_SECONDARY))
        .child(text)
}

/// 徽标：中性底 + 次级文字，不描边。
pub fn chip(text: impl Into<SharedString>, accent: bool) -> impl IntoElement {
    let text: SharedString = text.into();
    let (bg, fg) = if accent {
        (t::color(t::ACCENT), t::color(t::ON_ACCENT))
    } else {
        (t::color(t::RAISED), t::color(t::TEXT_SECONDARY))
    };
    div()
        .h(px(20.0))
        .px_2()
        .rounded(px(6.0))
        .bg(bg)
        .flex()
        .items_center()
        .text_size(px(11.0))
        .text_color(fg)
        .child(text)
}

/// 主按钮 / 次级按钮。禁用态由调用方降不透明度并置 inert。
pub fn action_button(
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let label: SharedString = label.into();
    let (bg, bg_hover, fg) = if primary {
        (
            t::color(t::ACCENT),
            t::color(0xD16B43),
            t::color(t::ON_ACCENT),
        )
    } else {
        (
            t::color(t::RAISED),
            t::color(0x252525),
            t::color(t::TEXT),
        )
    };
    div()
        .id(id)
        .h(px(32.0))
        .px_4()
        .rounded(px(8.0))
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .when(enabled, |this| {
            this.cursor_pointer().hover(move |style| style.bg(bg_hover)).on_click(on_click)
        })
        .when(!enabled, |this| this.opacity(0.4))
        .child(label)
}

/// 文字按钮（无底色，用于次要动作）。
pub fn text_button(
    id: &'static str,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(28.0))
        .px_2()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .text_size(px(12.0))
        .text_color(t::color(t::TEXT_SECONDARY))
        .cursor_pointer()
        .hover(|style| style.bg(t::color(t::RAISED)).text_color(t::color(t::TEXT)))
        .on_click(on_click)
        .child(label)
}

/// 开关：32×18 轨道 + 14 圆点。
pub fn toggle(
    id: &'static str,
    on: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let track = if on { t::color(t::ACCENT) } else { t::color(0x2E2E2E) };
    div()
        .id(id)
        .h(px(18.0))
        .w(px(32.0))
        .rounded(px(9.0))
        .bg(track)
        .flex()
        .items_center()
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .size(px(12.0))
                .rounded(px(6.0))
                .bg(t::color(if on { 0x14100D } else { 0x8A8A8A }))
                .when(on, |this| this.ml(px(17.0)))
                .when(!on, |this| this.ml(px(3.0))),
        )
}

/// 分段选择项。
pub fn segment(
    id: &'static str,
    label: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let label: SharedString = label.into();
    let fg = if selected { t::color(t::TEXT) } else { t::color(t::TEXT_MUTED) };
    div()
        .id(id)
        .h(px(26.0))
        .px_3()
        .rounded(px(6.0))
        .bg(if selected { t::color(t::RAISED) } else { t::color(t::SURFACE) })
        .flex()
        .items_center()
        .text_size(px(12.0))
        .font_weight(if selected { FontWeight::MEDIUM } else { FontWeight::NORMAL })
        .text_color(fg)
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
}

/// 2px 进度条（合法的进度指示，不做装饰动画）。
pub fn progress_bar(fraction: f32) -> impl IntoElement {
    let fraction = fraction.clamp(0.0, 1.0);
    div().h(px(2.0)).w_full().bg(t::color(0x232323)).child(
        div()
            .h(px(2.0))
            .w(relative(fraction))
            .bg(t::color(t::ACCENT)),
    )
}

/// 键值行：左标题、右数值（数值等宽）。
pub fn stat_row(label: impl Into<SharedString>, value: impl Into<SharedString>) -> impl IntoElement {
    h_flex_row()
        .justify_between()
        .w_full()
        .child(muted(label))
        .child(
            div()
                .text_size(px(12.0))
                .font_family("Consolas")
                .text_color(t::color(t::TEXT))
                .child(value.into()),
        )
}

/// 自绘标题栏上的窗口控制按钮（最小化 / 最大化 / 关闭）。
/// Windows 下注册为窗口控制区，由系统处理点击与非客户区命中；其余平台自行派发点击。
pub fn window_button(
    id: &'static str,
    icon: IconName,
    area: WindowControlArea,
    close: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover_bg = t::color(if close { t::DANGER } else { t::RAISED });
    let hover_fg = if close { rgb(0xFFFFFF) } else { t::color(t::TEXT) };
    div()
        .id(id)
        .w(px(40.0))
        .h(px(32.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .text_color(t::color(t::TEXT_SECONDARY))
        .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
        .when(cfg!(target_os = "windows"), |this| this.window_control_area(area))
        .when(!cfg!(target_os = "windows"), |this| this.on_click(on_click))
        .child(Icon::new(icon).size(px(15.0)))
}

/// 状态栏上的中英切换：显示「中 / EN」，当前语言高亮，点击切换。
pub fn lang_toggle(
    zh: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let active = t::color(t::TEXT);
    let idle = t::color(t::TEXT_MUTED);
    let label = |text: &'static str, selected: bool| {
        div()
            .text_color(if selected { active } else { idle })
            .when(selected, |this| this.font_weight(FontWeight::SEMIBOLD))
            .child(text)
    };
    div()
        .id("lang-toggle")
        .h(px(22.0))
        .px_2()
        .rounded(px(6.0))
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .text_size(px(11.0))
        .cursor_pointer()
        .hover(|style| style.bg(t::color(t::RAISED)))
        .on_click(on_click)
        .child(label("中", zh))
        .child(div().text_color(idle).child("/"))
        .child(label("EN", !zh))
}