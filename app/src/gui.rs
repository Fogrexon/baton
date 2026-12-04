//! Raycast 風ランチャー GUI（eframe/egui）。
//!
//! 常駐し、グローバルホットキー（既定 Alt+Space）で画面中央に入力窓を出す。
//! Esc で隠す。Windows/macOS ではトレイアイコン、返信が来たときに窓が隠れていれば OS 通知。
//! Linux はトレイ無し（X11 のホットキーと CLI で操作する。README に明記）。

use crate::launcher::{self, Action};
use crate::worker::{self, Event, Request};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

const DEFAULT_HOTKEY: &str = "Alt+Space";
const WINDOW_SIZE: [f32; 2] = [720.0, 480.0];

pub fn run() -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(WINDOW_SIZE)
            .with_min_inner_size([520.0, 320.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_visible(false)
            .with_title("win-dev"),
        ..Default::default()
    };
    eframe::run_native(
        "win-dev",
        options,
        Box::new(|cc| Ok(Box::new(LauncherApp::new(cc)))),
    )
    .map_err(|error| anyhow::anyhow!("GUI を開けません（DISPLAY が無い環境では CLI を使ってください）: {error}"))
}

struct LauncherApp {
    input: String,
    lines: Vec<String>,
    status: String,
    busy: bool,
    focus_input: bool,
    hidden: bool,
    bots: Vec<String>,
    worker_tx: Sender<Request>,
    worker_rx: Receiver<Event>,
    hotkey: Option<Hotkey>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    tray: Option<tray::Tray>,
    centered: bool,
}

struct Hotkey {
    _manager: global_hotkey::GlobalHotKeyManager,
    id: u32,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.text_styles.insert(
            eframe::egui::TextStyle::Body,
            eframe::egui::FontId::proportional(18.0),
        );
        style.text_styles.insert(
            eframe::egui::TextStyle::Heading,
            eframe::egui::FontId::proportional(22.0),
        );
        style.text_styles.insert(
            eframe::egui::TextStyle::Small,
            eframe::egui::FontId::proportional(13.0),
        );
        cc.egui_ctx.set_style(style);
        cc.egui_ctx.set_visuals(eframe::egui::Visuals::dark());

        let worker = worker::spawn();
        let (hotkey, hotkey_error) = install_hotkey();
        let visible_on_start = std::env::var("WIN_DEV_GUI_VISIBLE")
            .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        // ホットキーが使えない環境では、隠したままだと操作できないので最初から出す。
        let show_now = visible_on_start || hotkey.is_none();

        let mut app = Self {
            input: String::new(),
            lines: Vec::new(),
            status: match hotkey_error {
                Some(error) => format!("ホットキーを登録できません: {error}"),
                None => "準備中…".to_string(),
            },
            busy: false,
            focus_input: true,
            hidden: !show_now,
            bots: Vec::new(),
            worker_tx: worker.tx,
            worker_rx: worker.rx,
            hotkey,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            tray: tray::create(),
            centered: false,
        };
        let _ = app.worker_tx.send(Request::Refresh);
        if show_now {
            app.hidden = false;
        }
        app
    }

    fn show(&mut self, ctx: &eframe::egui::Context) {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Focus);
        self.hidden = false;
        self.focus_input = true;
    }

    fn hide(&mut self, ctx: &eframe::egui::Context) {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Visible(false));
        self.hidden = true;
    }

    fn submit(&mut self) {
        let action = launcher::parse_action(&self.input);
        if matches!(action, Action::Empty) {
            return;
        }
        self.lines.push(format!("> {}", self.input.trim()));
        self.input.clear();
        self.busy = true;
        let _ = self.worker_tx.send(Request::Action(action));
    }

    fn notify(&self, bot: &str, text: &str) {
        let body: String = text.chars().take(200).collect();
        let _ = notify_rust::Notification::new()
            .summary(&format!("{bot} から返信"))
            .body(&body)
            .appname("win-dev")
            .show();
    }

    fn handle_event(&mut self, ctx: &eframe::egui::Context, event: Event) {
        match event {
            Event::Status(text) => self.status = text,
            Event::Bots(names) => self.bots = names,
            Event::Line(line) => self.lines.push(line),
            Event::Reply { bot, text } => {
                self.lines.push(format!("[{bot}]"));
                for line in text.lines() {
                    self.lines.push(line.to_string());
                }
                self.status = format!("{bot} から返信");
                if self.hidden {
                    self.notify(&bot, &text);
                }
            }
            Event::Error(text) => {
                self.lines.push(format!("! {text}"));
                self.status = text;
            }
            Event::Done => self.busy = false,
        }
        let _ = ctx;
    }

    fn poll_hotkey(&mut self, ctx: &eframe::egui::Context) {
        let Some(hotkey_id) = self.hotkey.as_ref().map(|hotkey| hotkey.id) else {
            return;
        };
        while let Ok(event) = global_hotkey::GlobalHotKeyEvent::receiver().try_recv() {
            if event.id == hotkey_id && matches!(event.state, global_hotkey::HotKeyState::Pressed) {
                if self.hidden {
                    self.show(ctx);
                } else {
                    self.hide(ctx);
                }
            }
        }
    }

    fn center_once(&mut self, ctx: &eframe::egui::Context) {
        if self.centered {
            return;
        }
        let (monitor, ppi) = ctx.input(|input| {
            let viewport = input.viewport();
            (viewport.monitor_size, viewport.native_pixels_per_point)
        });
        let Some(monitor) = monitor else {
            return;
        };
        let scale = ppi.unwrap_or(1.0).max(0.5);
        let position = eframe::egui::pos2(
            ((monitor.x - WINDOW_SIZE[0]) / 2.0).max(0.0),
            ((monitor.y - WINDOW_SIZE[1]) / 2.0).max(0.0),
        );
        let _ = scale;
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::OuterPosition(position));
        self.centered = true;
    }

    fn tray_events(&mut self, ctx: &eframe::egui::Context) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        enum TrayAction {
            Show,
            Quit,
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let mut actions: Vec<TrayAction> = Vec::new();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(tray) = &self.tray {
            while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                if event.id == tray.show_id {
                    actions.push(TrayAction::Show);
                } else if event.id == tray.quit_id {
                    actions.push(TrayAction::Quit);
                }
            }
            while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
                if matches!(event, tray_icon::TrayIconEvent::DoubleClick { .. }) {
                    actions.push(TrayAction::Show);
                }
            }
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        for action in actions {
            match action {
                TrayAction::Show => self.show(ctx),
                TrayAction::Quit => {
                    ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
                }
            }
        }
        let _ = ctx;
    }
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.center_once(ctx);
        self.poll_hotkey(ctx);
        self.tray_events(ctx);
        while let Ok(event) = self.worker_rx.try_recv() {
            self.handle_event(ctx, event);
        }

        if ctx.input(|input| input.key_pressed(eframe::egui::Key::Escape)) {
            self.hide(ctx);
        }
        if ctx.input(|input| {
            (input.modifiers.command || input.modifiers.ctrl)
                && input.key_pressed(eframe::egui::Key::Q)
        }) {
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
        }

        let mut submit = false;
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("win-dev");
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        ui.label(eframe::egui::RichText::new(hotkey_label(&self.hotkey)).small());
                    },
                );
            });
            ui.add_space(6.0);
            let response = ui.add_sized(
                [ui.available_width(), 42.0],
                eframe::egui::TextEdit::singleline(&mut self.input)
                    .hint_text("指示を入力（@Bot名 / status / pair で QR ペアリング）")
                    .font(eframe::egui::FontId::proportional(20.0)),
            );
            // 入力欄が唯一の入力先。フォーカスが外れたら（ウィンドウの再アクティブ化など）
            // 毎フレーム戻して、xdotool やキーボードからの入力が確実に届くようにする。
            let nothing_focused = ui.ctx().memory(|memory| memory.focused().is_none());
            if self.focus_input || nothing_focused {
                response.request_focus();
                self.focus_input = false;
            }
            // Enter は入力欄のフォーカス有無に依存させない（ランチャーなので常に送信でよい）。
            if ui.input(|input| input.key_pressed(eframe::egui::Key::Enter))
                && !self.busy
                && !self.input.trim().is_empty()
            {
                submit = true;
            }

            if let Some(prefix) = launcher::mention_prefix(&self.input) {
                let candidates: Vec<String> = launcher::mention_candidates(&self.bots, prefix)
                    .into_iter()
                    .cloned()
                    .collect();
                if !candidates.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for name in candidates {
                            if ui.button(format!("@{name}")).clicked() {
                                self.input = format!("@{name} ");
                                self.focus_input = true;
                            }
                        }
                    });
                }
            }

            ui.add_space(8.0);
            ui.separator();
            eframe::egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for line in &self.lines {
                        if line.starts_with('>') {
                            ui.label(eframe::egui::RichText::new(line).strong());
                        } else if line.starts_with('!') {
                            ui.label(
                                eframe::egui::RichText::new(line)
                                    .color(eframe::egui::Color32::from_rgb(240, 120, 120)),
                            );
                        } else if line.starts_with('[') {
                            ui.label(
                                eframe::egui::RichText::new(line)
                                    .color(eframe::egui::Color32::from_rgb(130, 190, 255)),
                            );
                        } else {
                            ui.label(line);
                        }
                    }
                });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(eframe::egui::RichText::new(&self.status).small());
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        ui.label(
                            eframe::egui::RichText::new("Esc 隠す / Ctrl+Q 終了").small(),
                        );
                    },
                );
            });
        });

        if submit {
            self.submit();
        }

        // 返信待ちの間もイベントを拾うために回し続ける。
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

fn hotkey_label(hotkey: &Option<Hotkey>) -> String {
    if hotkey.is_some() {
        "Alt+Space".to_string()
    } else {
        "ホットキー無効".to_string()
    }
}

fn install_hotkey() -> (Option<Hotkey>, Option<String>) {
    let spec = crate::config::load()
        .ok()
        .and_then(|config| config.hotkey)
        .unwrap_or_else(|| DEFAULT_HOTKEY.to_string());
    let (modifiers, key) = match launcher::parse_hotkey(&spec) {
        Ok(parsed) => parsed,
        Err(error) => return (None, Some(format!("{error}"))),
    };
    let code_name = launcher::key_code_name(&key);
    let code: global_hotkey::hotkey::Code = match code_name.parse() {
        Ok(code) => code,
        Err(_) => return (None, Some(format!("unknown key: {key}"))),
    };
    let mut hotkey_modifiers = global_hotkey::hotkey::Modifiers::empty();
    if modifiers.alt {
        hotkey_modifiers |= global_hotkey::hotkey::Modifiers::ALT;
    }
    if modifiers.ctrl {
        hotkey_modifiers |= global_hotkey::hotkey::Modifiers::CONTROL;
    }
    if modifiers.shift {
        hotkey_modifiers |= global_hotkey::hotkey::Modifiers::SHIFT;
    }
    if modifiers.super_key {
        hotkey_modifiers |= global_hotkey::hotkey::Modifiers::SUPER;
    }
    let hotkey = global_hotkey::hotkey::HotKey::new(Some(hotkey_modifiers), code);
    match global_hotkey::GlobalHotKeyManager::new() {
        Ok(manager) => {
            let id = hotkey.id();
            match manager.register(hotkey) {
                Ok(()) => (
                    Some(Hotkey {
                        _manager: manager,
                        id,
                    }),
                    None,
                ),
                Err(error) => (None, Some(format!("{error}"))),
            }
        }
        Err(error) => (None, Some(format!("{error}"))),
    }
}

fn install_fonts(ctx: &eframe::egui::Context) {
    const CANDIDATES: &[&str] = &[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJKjp-Regular.otf",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
        "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
        "C:\\Windows\\Fonts\\meiryo.ttc",
        "C:\\Windows\\Fonts\\msgothic.ttc",
        "C:\\Windows\\Fonts\\YuGothM.ttc",
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/Library/Fonts/Arial Unicode.ttf",
    ];
    let Some(bytes) = CANDIDATES
        .iter()
        .find_map(|path| std::fs::read(path).ok())
    else {
        return;
    };
    let mut fonts = eframe::egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("jp".to_owned(), eframe::egui::FontData::from_owned(bytes).into());
    if let Some(family) = fonts
        .families
        .get_mut(&eframe::egui::FontFamily::Proportional)
    {
        family.insert(0, "jp".to_owned());
    }
    if let Some(family) = fonts
        .families
        .get_mut(&eframe::egui::FontFamily::Monospace)
    {
        family.push("jp".to_owned());
    }
    ctx.set_fonts(fonts);
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod tray {
    use tray_icon::menu::{Menu, MenuId, MenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub struct Tray {
        pub _icon: TrayIcon,
        pub show_id: MenuId,
        pub quit_id: MenuId,
    }

    pub fn create() -> Option<Tray> {
        let menu = Menu::new();
        let show = MenuItem::new("表示", true, None);
        let quit = MenuItem::new("終了", true, None);
        menu.append(&show).ok()?;
        menu.append(&quit).ok()?;
        let icon = Icon::from_rgba(icon_rgba(), 32, 32).ok()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("win-dev")
            .with_icon(icon)
            .build()
            .ok()?;
        Some(Tray {
            _icon: tray,
            show_id: show.id().clone(),
            quit_id: quit.id().clone(),
        })
    }

    /// 32x32 の簡易アイコン（青地に白の「>」）。
    fn icon_rgba() -> Vec<u8> {
        let mut rgba = Vec::with_capacity(32 * 32 * 4);
        for y in 0..32u32 {
            for x in 0..32u32 {
                let chevron = (x >= 9 && x <= 11 && (5..=26).contains(&y))
                    || (x >= 12 && x <= 16 && ((y >= 8 && y <= 15) || (y >= 16 && y <= 23)));
                if chevron {
                    rgba.extend_from_slice(&[255, 255, 255, 255]);
                } else {
                    rgba.extend_from_slice(&[40, 90, 200, 255]);
                }
            }
        }
        rgba
    }
}
