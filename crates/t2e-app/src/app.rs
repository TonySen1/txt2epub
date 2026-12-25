//! 主视图：单窗口、单任务的状态机，重活全部丢到后台线程。

use crate::i18n::Lang;
use crate::preview::{self, Block};
use crate::theme as t;
use crate::ui;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use t2e_core::chapter::{ChapterOptions, DetectionMode};
use crate::updater;
use t2e_core::{ConvertOptions, CoverOptions, Document, Meta, Outline, Progress, SourceInfo, Summary};

#[derive(Clone, Debug, PartialEq)]
enum Stage {
    Empty,
    Loading,
    Ready,
    Converting,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available { version: String, url: String },
    NoAsset,
    Failed(updater::CheckError),
}

/// 需要显示在错误条里的失败原因；渲染时按当前语言取文案，切换语言会同步刷新。
#[derive(Debug)]
enum Problem {
    Load(t2e_core::Error),
    Convert(t2e_core::Error),
    Outline(t2e_core::Error),
    Cancelled,
    Unreadable,
    Cover(t2e_core::cover::CoverError),
}

impl Problem {
    fn text(&self, lang: Lang) -> String {
        match self {
            Problem::Load(error) | Problem::Convert(error) | Problem::Outline(error) => {
                lang.core_error(error)
            }
            Problem::Cancelled => lang.strings().err_cancelled.to_string(),
            Problem::Unreadable => lang.strings().err_unreadable.to_string(),
            Problem::Cover(error) => lang.cover_error(*error),
        }
    }
}

/// 状态栏左侧文案的结构化表示；同样在渲染时按语言取文案。
#[derive(Debug)]
enum Status {
    Ready,
    Reading,
    Parsing,
    Converting,
    Cancelling,
    Outline {
        chapters: usize,
        chars: usize,
        detected_by: &'static str,
        encoding: &'static str,
    },
    Writing {
        index: usize,
        total: usize,
    },
    Converted {
        chapters: usize,
        bytes: u64,
    },
    ReadFailed,
    ConvertFailed,
    CoverImported {
        width: u32,
        height: u32,
    },
}

impl Status {
    fn text(&self, lang: Lang) -> String {
        let s = lang.strings();
        match self {
            Status::Ready => s.status_ready.to_string(),
            Status::Reading => s.status_reading.to_string(),
            Status::Parsing => s.status_parsing.to_string(),
            Status::Converting => s.status_converting.to_string(),
            Status::Cancelling => s.status_cancelling.to_string(),
            Status::Outline { chapters, chars, detected_by, encoding } => {
                lang.outline_summary(*chapters, *chars, detected_by, encoding)
            }
            Status::Writing { index, total } => lang.writing_progress(*index, *total),
            Status::Converted { chapters, bytes } => lang.converted(*chapters, *bytes),
            Status::ReadFailed => s.status_read_failed.to_string(),
            Status::ConvertFailed => s.status_convert_failed.to_string(),
            Status::CoverImported { width, height } => lang.cover_imported(*width, *height),
        }
    }
}

/// 后台线程与界面之间唯一的通道：只放消息，不碰界面。
#[derive(Default)]
struct Bridge {
    messages: Mutex<Vec<Message>>,
}

enum Message {
    Loaded(Option<Document>, Option<SourceInfo>, Option<t2e_core::Error>),
    Outlined(Outline),
    Progress(usize, usize),
    Finished(Summary),
    Failed(Problem),
    Update(Result<updater::Outcome, updater::CheckError>),
}

impl Bridge {
    fn push(&self, message: Message) {
        if let Ok(mut queue) = self.messages.lock() {
            queue.push(message);
        }
    }

    fn drain(&self) -> Vec<Message> {
        match self.messages.lock() {
            Ok(mut queue) => std::mem::take(&mut *queue),
            Err(_) => Vec::new(),
        }
    }
}

pub struct AppRoot {
    stage: Stage,
    doc: Option<Arc<Document>>,
    info: Option<SourceInfo>,
    outline: Option<Arc<Outline>>,
    selected: usize,
    blocks: Vec<Block>,

    title_input: Entity<InputState>,
    author_input: Entity<InputState>,
    lang_input: Entity<InputState>,
    regex_input: Entity<InputState>,

    mode: DetectionMode,
    max_chars: usize,
    indent_em: f32,
    justify: bool,
    cover: bool,
    /// 用户导入的封面图片
    cover_image: Option<PathBuf>,
    output: Option<PathBuf>,
    update: UpdateState,

    bridge: Arc<Bridge>,
    cancel: Arc<AtomicBool>,
    writing: (usize, usize),
    summary: Option<Summary>,
    error: Option<Problem>,
    status: Status,
    lang: Lang,
    elapsed_ms: u128,

    _subscriptions: Vec<Subscription>,
}

impl AppRoot {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, preload: Option<String>) -> Self {
        let lang = Lang::default();
        let s = lang.strings();
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder(s.ph_title));
        let author_input = cx.new(|cx| InputState::new(window, cx).placeholder(s.ph_author));
        let lang_input = cx.new(|cx| InputState::new(window, cx).placeholder(s.ph_lang));
        let regex_input = cx.new(|cx| InputState::new(window, cx).placeholder(s.ph_regex));

        let mut this = Self {
            stage: Stage::Empty,
            doc: None,
            info: None,
            outline: None,
            selected: 0,
            blocks: Vec::new(),
            title_input,
            author_input,
            lang_input,
            regex_input,
            mode: DetectionMode::Auto,
            max_chars: 40_000,
            indent_em: 2.0,
            justify: true,
            cover: false,
            cover_image: None,
            update: UpdateState::Idle,
            output: None,
            bridge: Arc::new(Bridge::default()),
            cancel: Arc::new(AtomicBool::new(false)),
            writing: (0, 0),
            summary: None,
            error: None,
            status: Status::Ready,
            lang,
            elapsed_ms: 0,
            _subscriptions: Vec::new(),
        };

        // 正则输入回车即重新识别
        let regex_sub =
            cx.subscribe_in(&this.regex_input, window, |this, _state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.apply_pattern(window, cx);
                }
            });
        this._subscriptions.push(regex_sub);

        this.pump(window, cx);

        // 启动后静默检查一次更新
        let bridge = this.bridge.clone();
        updater::spawn_check(updater::CURRENT_VERSION, Some(updater::STARTUP_DELAY), move |result| {
            bridge.push(Message::Update(result));
        });

        if let Some(path) = preload {
            this.load_path(PathBuf::from(path), window, cx);
        }
        this
    }

    /// 前台循环：把后台线程的消息搬进界面状态。
    fn pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bridge = self.bridge.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let messages = bridge.drain();
                if messages.is_empty() {
                    continue;
                }
                let alive = this
                    .update_in(cx, |this, window, cx| this.apply(messages, window, cx))
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn apply(&mut self, messages: Vec<Message>, window: &mut Window, cx: &mut Context<Self>) {
        for message in messages {
            match message {
                Message::Loaded(doc, info, error) => match (doc, info) {
                    (Some(doc), Some(info)) => {
                        if let Some(stem) = info.path.file_stem().and_then(|s| s.to_str()) {
                            let title = stem.to_string();
                            if self.title_input.read(cx).value().is_empty() {
                                self.title_input.update(cx, |state, cx| {
                                    state.set_value(title, window, cx);
                                });
                            }
                        }
                        self.output = Some(t2e_core::default_output_path(&info.path));
                        self.doc = Some(Arc::new(doc));
                        self.info = Some(info);
                        self.stage = Stage::Loading;
                        self.error = None;
                        self.summary = None;
                        self.elapsed_ms = 0;
                        self.start_outline();
                    }
                    _ => {
                        self.stage = Stage::Failed;
                        self.error = Some(error.map(Problem::Load).unwrap_or(Problem::Unreadable));
                        self.status = Status::ReadFailed;
                    }
                },
                Message::Outlined(outline) => {
                    self.selected = self.selected.min(outline.chapters.len().saturating_sub(1));
                    self.status = Status::Outline {
                        chapters: outline.chapters.len(),
                        chars: outline.total_chars,
                        detected_by: outline.detected_by,
                        encoding: self.info.as_ref().map(|info| info.encoding).unwrap_or(""),
                    };
                    self.outline = Some(Arc::new(outline));
                    self.stage = Stage::Ready;
                    self.refresh_preview();
                }
                Message::Progress(index, total) => {
                    self.writing = (index, total);
                    self.status = Status::Writing { index, total };
                }
                Message::Finished(summary) => {
                    self.elapsed_ms = summary.elapsed_ms;
                    self.status = Status::Converted {
                        chapters: summary.chapters,
                        bytes: summary.bytes,
                    };
                    self.summary = Some(summary);
                    self.stage = Stage::Done;
                }
                Message::Failed(problem) => {
                    self.stage = Stage::Failed;
                    self.error = Some(problem);
                    self.status = Status::ConvertFailed;
                }
                Message::Update(result) => {
                    self.update = match result {
                        Ok(updater::Outcome::Available { version, url }) => {
                            UpdateState::Available { version, url }
                        }
                        Ok(updater::Outcome::UpToDate) => UpdateState::UpToDate,
                        Ok(updater::Outcome::NoAsset) => UpdateState::NoAsset,
                        Err(error) => UpdateState::Failed(error),
                    };
                }
            }
            cx.notify();
        }
    }

    fn typography(&self) -> t2e_core::TypographyOptions {
        t2e_core::TypographyOptions { indent_em: self.indent_em, justify: self.justify, ..Default::default() }
    }

    fn meta(&self, cx: &App) -> Meta {
        let title = self.title_input.read(cx).value().to_string();
        let author = self.author_input.read(cx).value().to_string();
        let language = self.lang_input.read(cx).value().to_string();
        let title = if title.trim().is_empty() {
            self.info
                .as_ref()
                .and_then(|info| info.path.file_stem().and_then(|s| s.to_str()).map(str::to_string))
                .unwrap_or_else(|| self.lang.strings().untitled.to_string())
        } else {
            title
        };
        let mut meta = Meta::new(title);
        if !author.trim().is_empty() {
            meta.author = author;
        }
        if !language.trim().is_empty() {
            meta.language = language;
        }
        meta
    }

    fn start_outline(&mut self) {
        let Some(doc) = self.doc.clone() else { return };
        let options = self.chapter_options_pending();
        let bridge = self.bridge.clone();
        self.status = Status::Parsing;
        std::thread::spawn(move || match doc.outline(&options) {
            Ok(outline) => bridge.push(Message::Outlined(outline)),
            Err(error) => bridge.push(Message::Failed(Problem::Outline(error))),
        });
    }

    /// 后台线程里读不到界面输入，这里用最近一次同步过的正则文本。
    fn chapter_options_pending(&self) -> ChapterOptions {
        ChapterOptions {
            mode: self.mode.clone(),
            max_chapter_chars: self.max_chars,
            ..Default::default()
        }
    }

    fn refresh_preview(&mut self) {
        self.blocks = match (&self.doc, &self.outline) {
            (Some(doc), Some(outline)) if !outline.chapters.is_empty() => {
                let html = doc.preview(outline, self.selected, &self.typography());
                preview::parse(&html)
            }
            _ => Vec::new(),
        };
    }

    fn load_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = Stage::Loading;
        self.status = Status::Reading;
        self.error = None;
        self.selected = 0;
        let _ = window;
        let bridge = self.bridge.clone();
        let input = path.clone();
        cx.notify();
        std::thread::spawn(move || match Document::load(&input) {
            Ok(doc) => {
                let info = doc.info().clone();
                bridge.push(Message::Loaded(Some(doc), Some(info), None));
            }
            Err(error) => bridge.push(Message::Loaded(None, None, Some(error))),
        });
    }

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.lang.strings();
        let picked = rfd::FileDialog::new()
            .add_filter(s.dlg_txt_filter, &["txt"])
            .set_title(s.dlg_choose_txt)
            .pick_file();
        if let Some(path) = picked {
            self.load_path(path, window, cx);
        }
    }

    fn choose_output(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let mut dialog = rfd::FileDialog::new().add_filter("EPUB", &["epub"]);
        if let Some(current) = &self.output {
            if let Some(parent) = current.parent() {
                dialog = dialog.set_directory(parent);
            }
            if let Some(name) = current.file_name().and_then(|n| n.to_str()) {
                dialog = dialog.set_file_name(name);
            }
        }
        if let Some(path) = dialog.save_file() {
            self.output = Some(path);
            cx.notify();
        }
    }

    fn start_convert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(doc), Some(output)) = (self.doc.clone(), self.output.clone()) else { return };
        let options = build_options(
            self.meta(cx),
            self.chapter_options_pending(),
            self.typography(),
            self.cover,
            self.cover_image.clone(),
        );
        let bridge = self.bridge.clone();
        self.cancel.store(false, Ordering::SeqCst);
        t2e_core::cancel::reset();
        self.stage = Stage::Converting;
        self.writing = (0, 0);
        self.status = Status::Converting;
        let cancel = self.cancel.clone();
        let _ = window;
        cx.notify();
        std::thread::spawn(move || {
            let mut report = |progress: Progress| {
                if let Progress::Writing { index, total } = progress {
                    bridge.push(Message::Progress(index, total));
                }
            };
            let result = doc.convert(&output, &options, &mut report);
            if cancel.load(Ordering::SeqCst) {
                bridge.push(Message::Failed(Problem::Cancelled));
                return;
            }
            match result {
                Ok(summary) => bridge.push(Message::Finished(summary)),
                Err(error) => bridge.push(Message::Failed(Problem::Convert(error))),
            }
        });
    }

    fn cancel_convert(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.cancel.store(true, Ordering::SeqCst);
        t2e_core::cancel::cancel_all();
        self.status = Status::Cancelling;
        cx.notify();
    }

    fn apply_pattern(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pattern = self.regex_input.read(cx).value().to_string();
        // 正则文本随 mode 一起保存，后台线程直接读 mode
        self.mode = DetectionMode::Pattern(pattern);
        self.start_outline();
        let _ = window;
        cx.notify();
    }

    fn set_selected(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected != index {
            self.selected = index;
            self.refresh_preview();
            cx.notify();
        }
    }

    fn reveal(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        if let Some(summary) = &self.summary {
            let path = summary.output.clone();
            let mut command = std::process::Command::new("explorer.exe");
            command.arg(format!("/select,{}", path.display()));
            let _ = command.spawn();
        }
    }

    /// 选择一张本地图片作为封面（PNG / JPEG）。先校验再采用，失败时把原因写入错误条。
    fn choose_cover_image(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let s = self.lang.strings();
        let picked = rfd::FileDialog::new()
            .add_filter(s.dlg_image_filter, &["png", "jpg", "jpeg"])
            .set_title(s.dlg_choose_cover)
            .pick_file();
        let Some(path) = picked else { return };
        match t2e_core::cover::from_file(&path) {
            Ok(image) => {
                self.cover_image = Some(path);
                self.error = None;
                self.status = Status::CoverImported { width: image.width, height: image.height };
            }
            Err(error) => {
                self.cover_image = None;
                self.error = Some(Problem::Cover(error));
            }
        }
        cx.notify();
    }

    fn clear_cover_image(&mut self, cx: &mut Context<Self>) {
        self.cover_image = None;
        self.error = None;
        cx.notify();
    }

    /// 中英切换：更新界面语言与输入框占位符；状态、错误、更新提示的文案在渲染时按当前语言取。
    fn toggle_lang(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lang = self.lang.toggled();
        let s = self.lang.strings();
        self.title_input.update(cx, |state, cx| state.set_placeholder(s.ph_title, window, cx));
        self.author_input.update(cx, |state, cx| state.set_placeholder(s.ph_author, window, cx));
        self.lang_input.update(cx, |state, cx| state.set_placeholder(s.ph_lang, window, cx));
        self.regex_input.update(cx, |state, cx| state.set_placeholder(s.ph_regex, window, cx));
        cx.notify();
    }

    /// 手动重新检查更新（右下角提示被点击时）。
    fn recheck_update(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update, UpdateState::Checking) {
            return;
        }
        self.update = UpdateState::Checking;
        let bridge = self.bridge.clone();
        updater::spawn_check(updater::CURRENT_VERSION, None, move |result| {
            bridge.push(Message::Update(result));
        });
        cx.notify();
    }

    /// 打开新版本发布页（系统浏览器）。
    fn open_release_page(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        if let UpdateState::Available { url, .. } = &self.update {
            let mut command = std::process::Command::new("cmd");
            command.args(["/C", "start", "", url]);
            let _ = command.spawn();
        }
    }
}

impl Render for AppRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = matches!(self.stage, Stage::Ready | Stage::Done);
        let converting = self.stage == Stage::Converting;

        let maximized = window.is_maximized();
        let lang = self.lang;
        let s = lang.strings();
        let header = div()
            .h(px(56.0))
            .flex()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(t::hairline(0.07))
            .child(
                // 自绘标题栏的拖拽区：只覆盖品牌字标和中间的空白，不放任何可点控件，
                // 否则 Windows 命中测试会把控件当成标题栏（HTCAPTION）吞掉点击。
                div()
                    .id("titlebar-drag")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .pl(px(24.0))
                    .when(cfg!(target_os = "windows"), |this| {
                        this.window_control_area(WindowControlArea::Drag)
                    })
                    .when(!cfg!(target_os = "windows"), |this| {
                        this.on_mouse_down(MouseButton::Left, |_, window, _| {
                            window.start_window_move()
                        })
                    })
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t::color(t::TEXT))
                            .child("TXT to EPUB"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t::color(t::TEXT_MUTED))
                            .child(s.subtitle),
                    ),
            )
            .child({
                let open_entity = cx.entity();
                let convert_entity = cx.entity();
                let cancel_entity = cx.entity();
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .pr(px(12.0))
                    .child(ui::action_button("open", s.open_txt, false, !converting, move |_, window, cx| {
                        open_entity.update(cx, |this, cx| this.choose_file(window, cx));
                    }))
                    .when(converting, |this| {
                        this.child(ui::action_button("cancel", s.cancel, false, true, move |_, window, cx| {
                            cancel_entity.update(cx, |this, cx| this.cancel_convert(window, cx));
                        }))
                    })
                    .when(!converting, |this| {
                        this.child(ui::action_button("convert", s.convert_save, true, ready, move |_, window, cx| {
                            convert_entity.update(cx, |this, cx| this.start_convert(window, cx));
                        }))
                    })
            })
            // 窗口控制按钮：Windows 下交给系统按命中区处理最小化 / 最大化 / 关闭。
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .pr(px(16.0))
                    .child(ui::window_button(
                        "win-min",
                        IconName::WindowMinimize,
                        WindowControlArea::Min,
                        false,
                        |_, window, _| window.minimize_window(),
                    ))
                    .child(ui::window_button(
                        "win-max",
                        if maximized { IconName::WindowRestore } else { IconName::WindowMaximize },
                        WindowControlArea::Max,
                        false,
                        |_, window, _| window.zoom_window(),
                    ))
                    .child(ui::window_button(
                        "win-close",
                        IconName::WindowClose,
                        WindowControlArea::Close,
                        true,
                        |_, window, _| window.remove_window(),
                    )),
            );

        let (index, total) = self.writing;
        let fraction = if total == 0 { 0.0 } else { index as f32 / total as f32 };

        let file_card = self.render_file_card();
        let has_outline = self.outline.is_some();

        let left = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .gap_4()
            .p_6()
            .when(self.info.is_none(), |this| this.items_center().justify_center())
            .child(file_card)
            .when(has_outline, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .min_h_0()
                        .gap_4()
                        .child(self.render_outline(cx))
                        .child(self.render_preview()),
                )
            });

        let rail = self.render_rail(cx);
        let status = self.render_status(cx);

        div()
            .id("root")
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(t::color(0x161412)) )
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                let picked = paths
                    .paths()
                    .iter()
                    .find(|path| {
                        path.extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
                    })
                    .cloned();
                if let Some(path) = picked {
                    this.load_path(path, window, cx);
                }
            }))
            .bg(t::color(t::CANVAS))
            .text_color(t::color(t::TEXT))
            .child(header)
            .when(converting, |this| this.child(ui::progress_bar(fraction)))
            .when(self.error.is_some(), |this| this.child(self.render_error()))
            .child(div().flex().flex_row().flex_1().min_h_0().min_w_0().overflow_hidden().child(left).child(rail))
            .child(status)
    }
}

impl AppRoot {
    fn render_error(&self) -> Div {
        let message = self.error.as_ref().map(|problem| problem.text(self.lang)).unwrap_or_default();
        div()
            .mx_6()
            .mt_3()
            .pl_3()
            .py_2()
            .rounded(px(8.0))
            .bg(t::color(t::RAISED))
            .border_l_2()
            .border_color(t::color(t::DANGER))
            .child(div().text_size(px(12.0)).text_color(t::color(0xE0C3BF)).child(message))
    }

    fn render_file_card(&self) -> Div {
        let lang = self.lang;
        let s = lang.strings();
        let empty = self.info.is_none();
        // 有文件：卡片通栏铺底；空态：拖放区只保留红框大小的一块居中背景。
        let card = if empty {
            div()
                .w(px(360.0))
                .h(px(200.0))
                .rounded(px(10.0))
                .bg(t::color(t::SURFACE))
                .p_6()
                .flex()
                .flex_col()
        } else {
            div().w_full().rounded(px(10.0)).bg(t::color(t::SURFACE)).p_6()
        };

        match (&self.info, &self.outline) {
            (Some(info), _) => {
                let name = info
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(s.untitled)
                    .to_string();
                let chapters = self.outline.as_ref().map(|o| o.chapters.len()).unwrap_or(0);
                let chars = self.outline.as_ref().map(|o| o.total_chars).unwrap_or(0);
                let size = format!("{:.1} MB", info.bytes as f64 / 1_048_576.0);
                let detected = self.outline.as_ref().map(|o| o.detected_by).unwrap_or("");
                card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t::color(t::TEXT))
                                .child(name),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(ui::chip(info.encoding, false))
                                .child(ui::chip(size, false))
                                .child(ui::chip(lang.chapters(chapters), false))
                                .child(ui::chip(lang.chars(chars), false))
                                .when(!detected.is_empty(), |this| {
                                    this.child(ui::chip(lang.detected_by(detected), true))
                                }),
                        ),
                )
            }
            _ => card.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(t::color(t::TEXT_SECONDARY))
                            .child(s.empty_drop),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t::color(t::TEXT_MUTED))
                            .child(s.empty_support),
                    ),
            ),
        }
    }

    fn render_outline(&self, cx: &mut Context<Self>) -> Div {
        let s = self.lang.strings();
        let mut list = div()
            .id("outline-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();

        if let Some(outline) = &self.outline {
            for (index, chapter) in outline.chapters.iter().enumerate() {
                let selected = index == self.selected;
                let title = if chapter.title.is_empty() {
                    s.untitled_chapter.to_string()
                } else {
                    chapter.title.clone()
                };
                let entity = cx.entity();
                let chars = chapter.chars;
                list = list.child(
                    div()
                        .id(SharedString::from(format!("chapter-{}", index)))
                        .h(px(34.0))
                        .pl_3()
                        .pr_3()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .border_l_2()
                        .border_color(t::color(if selected { t::ACCENT } else { t::SURFACE }))
                        .bg(t::color(if selected { t::RAISED } else { t::SURFACE }))
                        .cursor_pointer()
                        .hover(|style| style.bg(t::color(t::RAISED)))
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |this, cx| this.set_selected(index, cx));
                        })
                        .child(
                            div()
                                .w(px(28.0))
                                .text_size(px(11.0))
                                .font_family("Consolas")
                                .text_color(t::color(t::TEXT_MUTED))
                                .child(format!("{:02}", index + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.0))
                                .text_color(t::color(if selected { t::TEXT } else { 0xC9C9C9 }))
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_family("Consolas")
                                .text_color(t::color(t::TEXT_MUTED))
                                .child(format!("{}", chars)),
                        ),
                );
            }
        }

        div()
            .w(px(300.0))
            .flex()
            .flex_col()
            .gap_2()
            .child(ui::section_label(s.chapters_section))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(10.0))
                    .bg(t::color(t::SURFACE))
                    .child(list),
            )
    }

    fn render_preview(&self) -> Div {
        let s = self.lang.strings();
        let mut body = div()
            .id("preview-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_6()
            .gap_2()
            .font_family("Source Han Serif SC");

        if self.blocks.is_empty() {
            body = body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(t::color(t::TEXT_MUTED))
                    .child(s.preview_empty),
            );
        }

        for block in &self.blocks {
            body = match block {
                Block::Heading(text) => body.child(
                    div()
                        .py_2()
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t::color(t::TEXT))
                        .child(text.clone()),
                ),
                Block::Paragraph(text) => {
                    let indent = "\u{3000}".repeat(self.indent_em as usize);
                    body.child(
                        div()
                            .text_size(px(14.0))
                            .text_color(t::color(0xD2D2D2))
                            .child(format!("{}{}", indent, text)),
                    )
                }
                Block::Break => body.child(
                    div().h(px(1.0)).w(px(64.0)).my_2().bg(t::color(0x3A3A3A)),
                ),
            };
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(ui::section_label(s.preview_section))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(10.0))
                    .bg(t::color(t::SUNKEN))
                    .child(body),
            )
    }

    fn render_rail(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let s = lang.strings();
        let auto = self.mode == DetectionMode::Auto;
        let by_size = self.mode == DetectionMode::BySize;
        let by_pattern = matches!(self.mode, DetectionMode::Pattern(_));

        let mode_entity_auto = cx.entity();
        let mode_entity_size = cx.entity();
        let mode_entity_regex = cx.entity();
        let indent_entity_1 = cx.entity();
        let indent_entity_2 = cx.entity();
        let indent_entity_3 = cx.entity();
        let justify_entity = cx.entity();
        let cover_entity = cx.entity();
        let cover_pick_entity = cx.entity();
        let cover_clear_entity = cx.entity();
        let output_entity = cx.entity();

        div()
            .w(px(240.0))
            .flex_shrink_0()
            .min_h_0()
            .overflow_hidden()
            .bg(t::color(t::SURFACE))
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .border_l_1()
            .border_color(t::hairline(0.07))
            // 元数据
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(ui::section_label(s.meta_section))
                    .child(div().w_full().child(Input::new(&self.title_input)))
                    .child(div().w_full().child(Input::new(&self.author_input)))
                    .child(div().w_full().child(Input::new(&self.lang_input))),
            )
            // 封面（放在元数据下面）
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(ui::section_label(s.cover_section))
                    .when(self.cover_image.is_some(), |this| {
                        let name = self
                            .cover_image
                            .as_ref()
                            .and_then(|path| path.file_name())
                            .and_then(|name| name.to_str())
                            .unwrap_or(s.cover_chosen)
                            .to_string();
                        this.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t::color(t::TEXT))
                                        .child(name),
                                )
                                .child(ui::text_button("cover-clear", s.remove, move |_, _, cx| {
                                    cover_clear_entity.update(cx, |this, cx| this.clear_cover_image(cx));
                                })),
                        )
                    })
                    .when(self.cover_image.is_none(), |this| {
                        this.child(div().flex().flex_row().items_center().child(
                            ui::text_button("cover-pick", s.choose_image, move |_, window, cx| {
                                cover_pick_entity
                                    .update(cx, |this, cx| this.choose_cover_image(window, cx));
                            }),
                        ))
                    })
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(t::color(t::TEXT_MUTED))
                            .child(if self.cover_image.is_some() {
                                s.cover_imported_hint
                            } else {
                                s.cover_hint
                            }),
                    ),
            )
            // 章节识别
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(ui::section_label(s.detect_section))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .child(ui::segment("mode-auto", s.mode_auto, auto, move |_, _, cx| {
                                mode_entity_auto.update(cx, |this, cx| {
                                    this.mode = DetectionMode::Auto;
                                    this.start_outline();
                                    cx.notify();
                                });
                            }))
                            .child(ui::segment("mode-size", s.mode_size, by_size, move |_, _, cx| {
                                mode_entity_size.update(cx, |this, cx| {
                                    this.mode = DetectionMode::BySize;
                                    this.start_outline();
                                    cx.notify();
                                });
                            }))
                            .child(ui::segment("mode-regex", s.mode_regex, by_pattern, move |_, window, cx| {
                                mode_entity_regex.update(cx, |this, cx| this.apply_pattern(window, cx));
                            })),
                    )
                    .when(by_pattern, |this| this.child(div().w_full().child(Input::new(&self.regex_input))))
                    .child(ui::stat_row(s.max_chars_label, lang.chars(self.max_chars))),
            )
            // 排版
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(ui::section_label(s.typo_section))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .child(ui::segment("indent-1", "1 em", self.indent_em == 1.0, move |_, _, cx| {
                                indent_entity_1.update(cx, |this, cx| {
                                    this.indent_em = 1.0;
                                    this.refresh_preview();
                                    cx.notify();
                                });
                            }))
                            .child(ui::segment("indent-2", "2 em", self.indent_em == 2.0, move |_, _, cx| {
                                indent_entity_2.update(cx, |this, cx| {
                                    this.indent_em = 2.0;
                                    this.refresh_preview();
                                    cx.notify();
                                });
                            }))
                            .child(ui::segment("indent-3", "3 em", self.indent_em == 3.0, move |_, _, cx| {
                                indent_entity_3.update(cx, |this, cx| {
                                    this.indent_em = 3.0;
                                    this.refresh_preview();
                                    cx.notify();
                                });
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(ui::muted(s.justify))
                            .child(ui::toggle("justify", self.justify, move |_, _, cx| {
                                justify_entity.update(cx, |this, cx| {
                                    this.justify = !this.justify;
                                    this.refresh_preview();
                                    cx.notify();
                                });
                            })),
                    ),
            )
            // 封面与输出
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(ui::section_label(s.cover_output_section))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(ui::muted(s.auto_cover))
                            .child(ui::toggle("cover", self.cover, move |_, _, cx| {
                                cover_entity.update(cx, |this, cx| {
                                    this.cover = !this.cover;
                                    cx.notify();
                                });
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family("Consolas")
                            .text_color(t::color(t::TEXT_MUTED))
                            .child(
                                self.output
                                    .as_ref()
                                    .map(|path| path.display().to_string())
                                    .unwrap_or_else(|| s.output_none.to_string()),
                            ),
                    )
                    .child(ui::text_button("choose-output", s.change_output, move |_, window, cx| {
                        output_entity.update(cx, |this, cx| this.choose_output(window, cx));
                    })),
            )
    }

    fn render_status(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let s = lang.strings();
        let tone = match self.stage {
            Stage::Done => t::SUCCESS,
            Stage::Failed => t::DANGER,
            _ => t::TEXT_SECONDARY,
        };
        let elapsed = if self.elapsed_ms > 0 { format!("{} ms", self.elapsed_ms) } else { String::new() };
        let done = self.stage == Stage::Done;
        let reveal_entity = cx.entity();
        let hint_entity = cx.entity();
        let version_entity = cx.entity();
        let lang_entity = cx.entity();

        let (hint_text, hint_tone) = match &self.update {
            UpdateState::Idle => (String::new(), t::TEXT_MUTED),
            UpdateState::Checking => (s.checking_update.to_string(), t::TEXT_MUTED),
            UpdateState::UpToDate => (s.up_to_date.to_string(), t::TEXT_MUTED),
            UpdateState::Available { version, .. } => (lang.update_available(version), t::ACCENT),
            UpdateState::NoAsset => (s.update_no_asset.to_string(), t::TEXT_MUTED),
            UpdateState::Failed(reason) => {
                (lang.update_failed(&lang.check_error(reason)), t::TEXT_MUTED)
            }
        };
        let hint_clickable = !matches!(self.update, UpdateState::Idle | UpdateState::Checking);
        let update_hint = div()
            .id("update-hint")
            .text_size(px(11.5))
            .text_color(t::color(hint_tone))
            .px_1()
            .child(hint_text)
            .when(hint_clickable, |this| {
                this.cursor_pointer()
                    .hover(|style| style.text_color(t::color(t::TEXT)))
                    .on_click(move |_, window, cx| {
                        hint_entity.update(cx, |this, cx| {
                            if matches!(this.update, UpdateState::Available { .. }) {
                                this.open_release_page(window, cx);
                            } else {
                                this.recheck_update(cx);
                            }
                        });
                    })
            });
        let version_label = div()
            .id("version-label")
            .text_size(px(11.0))
            .font_family("Consolas")
            .text_color(t::color(t::TEXT_MUTED))
            .px_1()
            .cursor_pointer()
            .hover(|style| style.text_color(t::color(t::TEXT)))
            .on_click(move |_, _, cx| version_entity.update(cx, |this, cx| this.recheck_update(cx)))
            .child(format!("v{}", updater::CURRENT_VERSION));

        div()
            .h(px(36.0))
            .px_6()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(t::hairline(0.07))
            .child(div().text_size(px(12.0)).text_color(t::color(tone)).child(self.status.text(lang)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family("Consolas")
                            .text_color(t::color(t::TEXT_MUTED))
                            .child(elapsed),
                    )
                    .when(done, |this| {
                        this.child(ui::text_button("reveal", s.reveal, move |_, window, cx| {
                            reveal_entity.update(cx, |this, cx| this.reveal(window, cx));
                        }))
                    })
                    .child(update_hint)
                    .child(version_label)
                    .child(ui::lang_toggle(lang.is_zh(), move |_, window, cx| {
                        lang_entity.update(cx, |this, cx| this.toggle_lang(window, cx));
                    })),
            )
    }
}
/// 组装转换选项：界面状态 → 核心选项，独立成函数便于测试。
fn build_options(
    meta: Meta,
    chapters: ChapterOptions,
    typography: t2e_core::TypographyOptions,
    cover: bool,
    cover_image: Option<PathBuf>,
) -> ConvertOptions {
    ConvertOptions {
        meta,
        chapters,
        typography,
        cover: CoverOptions { enabled: cover, image: cover_image, ..Default::default() },
    }
}

#[cfg(test)]
mod tests {
    use super::build_options;
    use t2e_core::chapter::{ChapterOptions, DetectionMode};
    use t2e_core::{Document, Meta};

    #[test]
    fn options_carry_ui_choices() {
        let options = build_options(
            Meta::new("书名"),
            ChapterOptions { mode: DetectionMode::Auto, max_chapter_chars: 20_000, ..Default::default() },
            t2e_core::TypographyOptions { indent_em: 3.0, justify: false, ..Default::default() },
            true,
            Some(std::path::PathBuf::from("cover.png")),
        );
        assert_eq!(options.meta.title, "书名");
        assert_eq!(options.chapters.max_chapter_chars, 20_000);
        assert_eq!(options.typography.indent_em, 3.0);
        assert!(!options.typography.justify);
        assert!(options.cover.enabled);
        assert_eq!(options.cover.image.as_deref(), Some(std::path::Path::new("cover.png")));
    }

    /// 走一遍界面按钮背后的完整链路：读文件 → 识别章节 → 写 EPUB。
    #[test]
    fn converts_sample_book_end_to_end() {
        let dir = std::env::temp_dir().join("t2e_app_e2e");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("sample.txt");
        let mut text = String::from("目 录\n");
        for index in 1..=8 {
            text.push_str(&format!("第{}章 测试章节\n", index));
        }
        text.push('\n');
        for index in 1..=8 {
            text.push_str(&format!("第{}章 测试章节\n", index));
            for _ in 0..6 {
                text.push_str("　　他抬头看向远处的山峦，心里忽然安静下来。天边的云被风推着走。\n");
            }
            text.push('\n');
        }
        std::fs::write(&source, text).expect("write sample");

        let document = Document::load(&source).expect("load");
        let outline = document.outline(&ChapterOptions::default()).expect("outline");
        assert_eq!(outline.chapters.len(), 8, "目录应被丢弃，正文 8 章");

        let options = build_options(
            Meta::new("测试书名"),
            ChapterOptions::default(),
            t2e_core::TypographyOptions::default(),
            true,
            None,
        );
        let target = dir.join("sample.epub");
        let mut steps = 0usize;
        let summary = document
            .convert(&target, &options, &mut |_progress| steps += 1)
            .expect("convert");
        assert!(target.exists());
        assert!(summary.bytes > 10_000, "epub 体积过小：{}", summary.bytes);
        assert_eq!(summary.chapters, 8);
        assert!(summary.cover, "应生成封面");
        assert!(steps > 0, "转换应上报进度");
    }
}