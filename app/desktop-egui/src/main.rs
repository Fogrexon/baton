//! Baton 0.7.0 Phase 1 — Rust only（egui + eframe）のランチャー。
//!
//! WebView を使わない。トレイ・ホットキー・通知・単一インスタンス・自動起動・更新を
//! Tauri プラグイン無しで動かし、失敗は画面に出す。
//!
//! 描画は **wgpu**（D3D12 / Metal / Vulkan / GL）。OpenGL 2.0+ が無い環境でも
//! ソフトウェアアダプタ（Windows の WARP など）に落ちて動く。

mod control;
mod fonts;
mod i18n;
mod model;
mod platform;
mod text;
mod theme;
mod ui;
mod updater;

use std::time::SystemTime;

use eframe::egui;
use serde_json::json;

use baton::launcher::Action;
use baton::worker::{Event, Request, Worker};
use ui::{UiAction, UiModel};
use updater::{Phase, Updater};

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let show = args.iter().any(|arg| arg == "--show");

    baton::install_crypto_provider();
    if let Err(error) = baton::config::migrate_legacy() {
        eprintln!("baton: cannot migrate the old settings: {error}");
    }
    baton::autostart::cleanup_legacy();

    // 2 本目なら 1 本目に表示を頼んで終わる。
    if !platform::claim_single_instance() {
        return Ok(());
    }
    let _ = platform::spawn_show_listener();
    let _ = control::start();

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: wgpu_configuration(),
        viewport: egui::ViewportBuilder::default()
            .with_title("Baton")
            .with_inner_size([800.0, 420.0])
            .with_min_inner_size([640.0, 360.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_visible(show)
            .with_resizable(true),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "Baton",
        options,
        Box::new(|cc| Ok(Box::new(BatonApp::new(cc, show)))),
    )
}

/// wgpu の設定。**どのアダプタを選んだかを必ずログに出す**（GPU 無し Windows の実証用）。
///
/// 既定の選択はハードウェア GPU を優先するが、無い環境（CI の windows-latest、
/// GPU ドライバの無い VM / RDP）では D3D12 のソフトウェアアダプタ（WARP）に落ちる。
/// ここでは「surface に出せるアダプタ」を全部候補にし、GPU → 仮想 → CPU の順で選ぶ。
fn wgpu_configuration() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::wgpu;

    let mut config = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        setup.power_preference = wgpu::PowerPreference::HighPerformance;
        // GL しか無い環境（Vulkan の無い VM）も候補にする。
        setup.instance_descriptor.backends = wgpu::Backends::all();
        setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
            for adapter in adapters {
                let info = adapter.get_info();
                eprintln!(
                    "baton: wgpu adapter candidate: backend={:?} type={:?} name={} driver={}",
                    info.backend, info.device_type, info.name, info.driver
                );
            }
            let mut scored: Vec<(u8, usize)> = adapters
                .iter()
                .enumerate()
                .filter(|(_, adapter)| {
                    surface
                        .map(|surface| adapter.is_surface_supported(surface))
                        .unwrap_or(true)
                })
                .map(|(index, adapter)| {
                    let score = match adapter.get_info().device_type {
                        wgpu::DeviceType::DiscreteGpu => 0,
                        wgpu::DeviceType::IntegratedGpu => 1,
                        wgpu::DeviceType::VirtualGpu => 2,
                        wgpu::DeviceType::Cpu => 3,
                        wgpu::DeviceType::Other => 4,
                    };
                    (score, index)
                })
                .collect();
            scored.sort_by_key(|(score, _)| *score);
            let Some((_, index)) = scored.first() else {
                return Err("no surface-compatible wgpu adapter".to_string());
            };
            let adapter = &adapters[*index];
            let info = adapter.get_info();
            eprintln!(
                "baton: wgpu adapter selected: backend={:?} type={:?} name={}",
                info.backend, info.device_type, info.name
            );
            Ok(wgpu::Adapter::clone(adapter))
        }));
    }
    config
}

fn adapter_label(cc: &eframe::CreationContext<'_>) -> Option<String> {
    let render_state = cc.wgpu_render_state.as_ref()?;
    let info = render_state.adapter.get_info();
    Some(format!(
        "{:?} / {:?} / {}",
        info.backend, info.device_type, info.name
    ))
}

#[derive(Clone)]
struct StatusRow {
    label: &'static str,
    ok: Option<bool>,
    detail: String,
}

struct BatonApp {
    ui: UiModel,
    worker: Worker,
    updater: Updater,
    statuses: Vec<StatusRow>,
    tray: Option<platform::Tray>,
    tray_error: Option<String>,
    hotkey: Option<platform::Hotkey>,
    hotkey_error: Option<String>,
    notification: Option<String>,
    autostart: Option<bool>,
    focused: Option<bool>,
    quit: bool,
    renderer: Option<String>,
    config_error: Option<String>,
}

impl BatonApp {
    fn new(cc: &eframe::CreationContext<'_>, show: bool) -> Self {
        control::set_waker(cc.egui_ctx.clone());
        let fonts = fonts::install(&cc.egui_ctx);
        let loaded = baton::config::load();
        let config_error = loaded.as_ref().err().map(|error| format!("{error:#}"));
        let config = loaded.unwrap_or_default();
        let config_path = baton::config::config_path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "-".to_string());
        let renderer = adapter_label(cc);

        let system_dark = cc
            .egui_ctx
            .input(|input| input.raw.system_theme.map(|theme| theme == egui::Theme::Dark));
        let palette = theme::palette(config.theme.as_deref(), system_dark)
            .with_accent(config.accent.as_deref());
        if let Some(code) = config.language.as_deref() {
            baton::lang::set_override(baton::lang::Lang::parse(code));
        }

        let mut ui = UiModel::new(env!("CARGO_PKG_VERSION"), palette, &config, config_path);
        ui.show = show;

        let mut statuses = Vec::new();
        statuses.push(StatusRow {
            label: "status.window",
            ok: Some(true),
            detail: "800x420 / frameless / transparent / always on top".to_string(),
        });
        statuses.push(StatusRow {
            label: "status.tray",
            ok: None,
            detail: String::new(),
        });
        statuses.push(StatusRow {
            label: "status.hotkey",
            ok: None,
            detail: String::new(),
        });
        statuses.push(StatusRow {
            label: "status.notification",
            ok: None,
            detail: text::t("status.not_tested").to_string(),
        });
        statuses.push(StatusRow {
            label: "status.single_instance",
            ok: Some(true),
            detail: format!("127.0.0.1:{}", platform::SHOW_PORT),
        });
        statuses.push(StatusRow {
            label: "status.autostart",
            ok: None,
            detail: String::new(),
        });
        statuses.push(StatusRow {
            label: "status.fonts",
            ok: Some(fonts.ok()),
            detail: font_detail(&fonts),
        });
        statuses.push(StatusRow {
            label: "status.control",
            ok: Some(control::enabled()),
            detail: if control::enabled() {
                format!("127.0.0.1:{}", control::CONTROL_PORT)
            } else {
                "off".to_string()
            },
        });
        statuses.push(StatusRow {
            label: "status.renderer",
            ok: Some(renderer.is_some()),
            detail: renderer.clone().unwrap_or_else(|| "unknown".to_string()),
        });

        let worker = baton::worker::spawn();
        let _ = worker.tx.send(Request::Refresh);

        let mut app = Self {
            ui,
            worker,
            updater: Updater::new(),
            statuses,
            tray: None,
            tray_error: None,
            hotkey: None,
            hotkey_error: None,
            notification: None,
            autostart: None,
            focused: None,
            quit: false,
            renderer,
            config_error,
        };
        app.register_hotkey();
        Self::detect_autostart(&mut app);
        app
    }

    fn register_hotkey(&mut self) {
        let label = baton::config::load()
            .ok()
            .and_then(|config| config.hotkey)
            .unwrap_or_else(|| "Alt+Space".to_string());
        match platform::register_hotkey(&label) {
            Ok(hotkey) => {
                self.set_status("status.hotkey", Some(true), hotkey.label.clone());
                self.hotkey = Some(hotkey);
            }
            Err(error) => {
                self.set_status("status.hotkey", Some(false), error.clone());
                self.hotkey_error = Some(error);
            }
        }
    }

    fn detect_autostart(app: &mut Self) {
        match platform::autostart_enabled() {
            Ok(enabled) => {
                app.autostart = Some(enabled);
                app.set_status("status.autostart", Some(true), status_bool(enabled));
            }
            Err(error) => {
                app.set_status("status.autostart", Some(false), error);
            }
        }
    }

    fn set_status(&mut self, label: &str, ok: Option<bool>, detail: String) {
        if let Some(row) = self.statuses.iter_mut().find(|row| row.label == label) {
            row.ok = ok;
            row.detail = detail;
        }
    }

    fn ensure_tray(&mut self) {
        if self.tray.is_some() || self.tray_error.is_some() {
            return;
        }
        match platform::build_tray() {
            Ok(tray) => {
                self.set_status("status.tray", Some(true), "ksni".to_string());
                self.tray = Some(tray);
            }
            Err(error) => {
                self.set_status("status.tray", Some(false), error.clone());
                self.tray_error = Some(error);
            }
        }
    }

    fn toggle_window(&mut self, ctx: &egui::Context) {
        self.ui.show = !self.ui.show;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(self.ui.show));
        if self.ui.show {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.ui.request_input_focus();
        }
    }

    fn set_visible(&mut self, ctx: &egui::Context, visible: bool) {
        self.ui.show = visible;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(visible));
        if visible {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.ui.request_input_focus();
        }
    }

    /// 設定の保存（言語・テーマ・アクセント・既定の送信先・監視 Bot）。
    fn save_settings(&mut self, ctx: &egui::Context, draft: ui::SettingsDraft) {
        let mut config = match baton::config::load() {
            Ok(config) => config,
            Err(error) => {
                self.ui.toast(format!("{error:#}"), ui_time(ctx));
                return;
            }
        };
        config.language = Some(draft.language.clone());
        config.theme = Some(draft.theme.clone());
        config.accent = Some(draft.accent.clone());
        config.default_bot = draft.default_bot.clone();
        config.watch_bot = draft.watch_bot.clone();
        if let Err(error) = baton::config::save(&config) {
            self.ui.toast(format!("{error:#}"), ui_time(ctx));
            return;
        }
        baton::lang::set_override(baton::lang::Lang::parse(&draft.language));
        self.ui.set_language(&draft.language);
        // 言語・テーマ・アクセントは即時に反映する。
        let system_dark = ctx
            .input(|input| input.raw.system_theme.map(|theme| theme == egui::Theme::Dark));
        let palette = theme::palette(Some(&draft.theme), system_dark)
            .with_accent(Some(&draft.accent));
        self.ui.palette = palette;
        self.ui.target = draft.default_bot.clone();
        self.updater.relocalize();
        self.rebuild_texts();
        ctx.request_repaint();
    }

    /// 言語が変わったら、状態行の文言を作り直す。
    fn rebuild_texts(&mut self) {
        let entries: Vec<(String, Option<bool>, String)> = self
            .statuses
            .iter()
            .map(|row| (row.label.to_string(), row.ok, row.detail.clone()))
            .collect();
        for (label, ok, detail) in entries {
            self.set_status(&label, ok, detail);
        }
        if self.notification.is_none() {
            self.set_status(
                "status.notification",
                None,
                text::t("status.not_tested").to_string(),
            );
        }
        if let Some(enabled) = self.autostart {
            self.set_status("status.autostart", Some(true), status_bool(enabled));
        }
    }

    fn handle_control(&mut self, ctx: &egui::Context) {
        let now = ui_time(ctx);
        let mut actions = Vec::new();
        for request in control::take_commands() {
            match request.cmd.as_str() {
                "input" => ui::set_input(&mut self.ui, request.arg.as_deref().unwrap_or("")),
                "enter" => self.ui.press_enter(&mut actions, now),
                "tab" => {
                    if !self.ui.press_tab(&mut actions) {
                        println!("baton: tab had no completion");
                    }
                }
                "select" => self
                    .ui
                    .select_row(request.arg.as_deref().unwrap_or(""), &mut actions, now),
                "back" => self.ui.back(),
                "settings" => self.ui.open_settings(),
                "check" => self.updater.check(),
                "download" => self.updater.download(),
                "cancel" => self.updater.cancel(),
                "show" => self.set_visible(ctx, true),
                "hide" => self.set_visible(ctx, false),
                "quit" => {
                    self.quit = true;
                }
                "notify" => {
                    let result = platform::notify("Baton", "test notification");
                    if result.is_ok() {
                        self.notification = Some("sent".to_string());
                    }
                    self.set_status(
                        "status.notification",
                        Some(result.is_ok()),
                        match &result {
                            Ok(()) => text::t("status.tested").to_string(),
                            Err(error) => error.clone(),
                        },
                    );
                }
                "language" => {
                    if let Some(code) = request.arg.clone() {
                        if let Some(lang) = baton::lang::Lang::parse(&code) {
                            baton::lang::set_override(Some(lang));
                        }
                        self.ui.set_language(&code);
                        self.updater.relocalize();
                        self.rebuild_texts();
                        ctx.request_repaint();
                    }
                }
                "autostart" => {
                    let enable = request.arg.as_deref() == Some("on");
                    let result = platform::autostart_set(enable);
                    self.set_status(
                        "status.autostart",
                        Some(result.is_ok()),
                        match &result {
                            Ok(()) => status_bool(enable),
                            Err(error) => error.clone(),
                        },
                    );
                }
                _ => {}
            }
        }
        self.apply(ctx, actions);
    }

    /// 画面から出てきた操作を実行する。
    fn apply(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        for action in actions {
            match action {
                UiAction::Send(input) => {
                    let parsed = baton::launcher::parse_action(&input);
                    if matches!(parsed, Action::Empty) {
                        continue;
                    }
                    if self.worker.tx.send(Request::Action(parsed)).is_err() {
                        self.ui.toast("worker is gone", ui_time(ctx));
                    }
                }
                UiAction::AnswerQuestion {
                    session_id,
                    question_id,
                    selected,
                    custom,
                } => {
                    let _ = self.worker.tx.send(Request::AnswerQuestion {
                        session_id,
                        question_id,
                        selected,
                        custom,
                    });
                }
                UiAction::AnswerView {
                    session_id,
                    view_id,
                    action,
                    values,
                } => {
                    let _ = self.worker.tx.send(Request::AnswerView {
                        session_id,
                        view_id,
                        action,
                        values,
                    });
                }
                UiAction::SaveDefaultBot(bot) => {
                    // Tab 補完で確定した Bot を保存する（送信先の状態は変えない）。
                    if let Ok(mut config) = baton::config::load() {
                        if config.default_bot.as_deref() != Some(bot.as_str()) {
                            config.default_bot = Some(bot);
                            let _ = baton::config::save(&config);
                        }
                    }
                }
                UiAction::SelectBot(bot) => {
                    if bot.is_empty() {
                        continue;
                    }
                    if let Ok(mut config) = baton::config::load() {
                        // 最後に選んだ Bot を既定の送信先として保存する（他の設定は触らない）。
                        config.default_bot = Some(bot);
                        let _ = baton::config::save(&config);
                    }
                }
                UiAction::CheckUpdate => self.updater.check(),
                UiAction::SaveSettings(draft) => self.save_settings(ctx, draft),
                UiAction::Quit => self.quit = true,
                UiAction::Copy(text) => ctx.copy_text(text),
                UiAction::Hide => self.set_visible(ctx, false),
            }
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        let now = SystemTime::now();
        let time = ui_time(ctx);
        loop {
            let event = match self.worker.rx.try_recv() {
                Ok(event) => event,
                Err(_) => break,
            };
            if let Event::Incoming { bot, text } = &event {
                let visible = self.ui.show;
                if !visible {
                    let _ = platform::notify(
                        &baton::lang::tf("notify.new_from", &[bot]),
                        &text.chars().take(180).collect::<String>(),
                    );
                }
            }
            self.ui.on_event(event, now, time);
        }
    }

    fn publish_state(&self) {
        if !control::enabled() {
            return;
        }
        let status: Vec<serde_json::Value> = self
            .statuses
            .iter()
            .map(|row| {
                json!({
                    "label": row.label,
                    "ok": row.ok,
                    "detail": row.detail,
                })
            })
            .collect();
        control::publish(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "language": baton::lang::current().code(),
            "phase": self.updater.phase.as_str(),
            "renderer": self.renderer,
            "update": {
                "version": self.updater.version,
                "message": self.updater.message,
                "downloaded": self.updater.downloaded,
                "total": self.updater.total,
                "can_self_update": self.updater.can_self_update,
                "endpoint": self.updater.endpoint,
            },
            "config": {
                "path": self.ui.config_path,
                "paired": self.ui.host,
                "identity": self.ui.device.is_some(),
                "device": self.ui.device,
                "error": self.config_error,
            },
            "status": status,
            "ui": self.ui.snapshot(),
        }));
    }
}

fn ui_time(ctx: &egui::Context) -> f64 {
    ctx.input(|input| input.time)
}

fn status_bool(value: bool) -> String {
    if value {
        text::t("status.on").to_string()
    } else {
        text::t("status.off").to_string()
    }
}

fn font_detail(fonts: &fonts::FontReport) -> String {
    let mut parts = Vec::new();
    if let Some(name) = &fonts.japanese {
        parts.push(format!("ja: {name}"));
    }
    if let Some(name) = &fonts.chinese {
        parts.push(format!("zh: {name}"));
    }
    if let Some(note) = &fonts.note {
        parts.push(note.clone());
    }
    parts.join(" / ")
}

impl eframe::App for BatonApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    /// ウィンドウが隠れていても呼ばれる。OS 側の処理はここで回す。
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // ホットキー・トレイ・制御コマンドはフレームが来ないと拾えない。
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
        self.ensure_tray();
        if platform::hotkey_pressed() {
            self.toggle_window(ctx);
        }
        if platform::take_show_request() {
            self.set_visible(ctx, true);
        }
        if let Some("quit") = platform::poll_tray() {
            self.quit = true;
        }
        self.handle_control(ctx);
        self.drain_events(ctx);

        // フォーカスを失ったら隠す（試験では WIN_DEV_NO_AUTOHIDE=1 で無効）。
        let focused = ctx.input(|input| input.viewport().focused);
        if let (Some(false), Some(true)) = (focused, self.focused) {
            if std::env::var("WIN_DEV_NO_AUTOHIDE").is_err() {
                self.set_visible(ctx, false);
            }
        }
        if focused.is_some() {
            self.focused = focused;
        }

        if self.updater.poll() {
            ctx.request_repaint();
        }
        self.publish_state();

        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ui_time(&ctx);
        let actions = self.ui.show(ui, now);
        self.apply(&ctx, actions);

        if !self.ui.show {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }
}
