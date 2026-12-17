#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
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
            titlebar: Some(TitlebarOptions {
                title: Some("TXT to EPUB".into()),
                ..Default::default()
            }),
            ..Default::default()
        };

        let preload = preload.clone();
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| app::AppRoot::new(window, cx, preload.clone()))
        })
        .expect("failed to open the main window");
    });
}