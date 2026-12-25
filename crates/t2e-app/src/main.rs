#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod i18n;
mod preview;
mod theme;
mod ui;
mod updater;

use gpui_kit::*;

fn main() {
    // 允许以 `t2e-app.exe <book.txt>` 启动时预载文件
    let preload = std::env::args().nth(1).filter(|arg| !arg.starts_with("--"));

    let application = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    application.run(move |cx| {
        gpui_kit::init(cx);
        theme::install(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(size(px(1120.0), px(720.0)), cx)),
            window_min_size: Some(size(px(960.0), px(620.0))),
            // 自绘标题栏：隐藏系统标题栏，由应用 header 承担拖拽与窗口控制（见 render 中的 titlebar-drag）。
            titlebar: Some(TitlebarOptions {
                title: Some("TXT to EPUB".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            app_owns_titlebar_drag: true,
            ..Default::default()
        };

        let preload = preload.clone();
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| app::AppRoot::new(window, cx, preload.clone()))
        })
        .expect("failed to open the main window");
    });
}