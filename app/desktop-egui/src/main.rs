//! Baton 0.7.0 Phase 0 — egui + eframe の最小構成。
//!
//! WebView を使わない。トレイ・ホットキー・通知・単一インスタンス・自動起動・更新を
//! Tauri プラグイン無しで動かし、失敗は画面に出す。
//!
//! TODO(Phase 1): 既定の送信先を持たない仕様（`config.default_bot`、未設定なら
//! 「送信先を選ぶ」・素の文は送らない、最後に選んだ Bot を保存）をここでも実装する。
//! Phase 0 は起動画面だけで、送信の UI を持っていない。

mod control;
mod fonts;
mod platform;
mod text;
mod updater;

use eframe::egui;
use serde_json::json;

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

#[derive(Clone)]
struct StatusRow {
    label: &'static str,
    ok: Option<bool>,
    detail: String,
}

struct BatonApp {
    show: bool,
    language: String,
    statuses: Vec<StatusRow>,
    updater: Updater,
    fonts: fonts::FontReport,
    config_path: String,
    paired: Option<String>,
    identity: bool,
    identity_device: Option<String>,
    config_error: Option<String>,
    tray: Option<platform::Tray>,
    tray_error: Option<String>,
    hotkey: Option<platform::Hotkey>,
    hotkey_error: Option<String>,
    notification: Option<String>,
    autostart: Option<bool>,
    focused: Option<bool>,
    quit: bool,
}

static LANG_CHOICES: &[(&str, &str)] = &[("ja", "日本語"), ("en", "English"), ("zh", "简体中文")];

impl BatonApp {
    fn new(cc: &eframe::CreationContext<'_>, show: bool) -> Self {
        control::set_waker(cc.egui_ctx.clone());
        let fonts = fonts::install(&cc.egui_ctx);
        let language = baton::lang::current().code().to_string();
        let loaded = baton::config::load();
        let config_error = loaded.as_ref().err().map(|error| format!("{error:#}"));
        let config = loaded.unwrap_or_default();
        let config_path = baton::config::config_path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "-".to_string());
        let paired = config.host.as_ref().map(|host| host.name.clone());
        let identity = config.identity.is_some();
        let identity_device = config.identity.as_ref().map(|id| id.device_id.clone());

        let mut statuses = Vec::new();
        statuses.push(StatusRow {
            label: "status.window",
            ok: Some(true),
            detail: "800x420 / frameless / transparent / always on top".to_string(),
        });
        // トレイ・ホットキーはイベントループが動いてから作る（最初のフレームで）。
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

        let mut app = Self {
            show,
            language,
            statuses,
            updater: Updater::new(),
            fonts,
            config_path,
            paired,
            identity,
            identity_device,
            config_error,
            tray: None,
            tray_error: None,
            hotkey: None,
            hotkey_error: None,
            notification: None,
            autostart: None,
            focused: None,
            quit: false,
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
                app.set_status(
                    "status.autostart",
                    Some(true),
                    status_bool(enabled),
                );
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
        self.show = !self.show;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(self.show));
        if self.show {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn handle_language_change(&mut self, ctx: &egui::Context, code: &str) {
        self.language = code.to_string();
        if let Some(lang) = baton::lang::Lang::parse(code) {
            baton::lang::set_override(Some(lang));
            if let Ok(mut config) = baton::config::load() {
                config.language = Some(code.to_string());
                let _ = baton::config::save(&config);
            }
        }
        // ステータスの文言を作り直す。
        let entries: Vec<(String, Option<bool>, String)> = self
            .statuses
            .iter()
            .map(|row| (row.label.to_string(), row.ok, row.detail.clone()))
            .collect();
        for (label, ok, detail) in entries {
            self.set_status(&label, ok, detail);
        }
        if let Some(hotkey) = &self.hotkey {
            let label = hotkey.label.clone();
            self.set_status("status.hotkey", Some(true), label);
        }
        if let Some(error) = &self.tray_error {
            let error = error.clone();
            self.set_status("status.tray", Some(false), error);
        }
        if let Some(error) = &self.hotkey_error {
            let error = error.clone();
            self.set_status("status.hotkey", Some(false), error);
        }
        if let Some(enabled) = self.autostart {
            let detail = status_bool(enabled);
            self.set_status("status.autostart", Some(true), detail);
        }
        if self.notification.is_none() {
            self.set_status(
                "status.notification",
                None,
                text::t("status.not_tested").to_string(),
            );
        }
        self.updater.relocalize();
        ctx.request_repaint();
    }

    fn handle_commands(&mut self, ctx: &egui::Context) {
        for request in control::take_commands() {
            match request.cmd.as_str() {
                "check" => self.updater.check(),
                "download" => self.updater.download(),
                "cancel" => self.updater.cancel(),
                "show" => {
                    self.show = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                "hide" => {
                    self.show = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                }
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
                        self.handle_language_change(ctx, &code);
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
            "language": self.language,
            "phase": self.updater.phase.as_str(),
            "update": {
                "version": self.updater.version,
                "message": self.updater.message,
                "downloaded": self.updater.downloaded,
                "total": self.updater.total,
                "can_self_update": self.updater.can_self_update,
                "endpoint": self.updater.endpoint,
            },
            "config": {
                "path": self.config_path,
                "paired": self.paired,
                "identity": self.identity,
                "device": self.identity_device,
                "error": self.config_error,
            },
            "status": status,
            "fonts": {
                "japanese": self.fonts.japanese,
                "chinese": self.fonts.chinese,
                "note": self.fonts.note,
            },
        }));
    }

    fn ui_header(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Baton");
            ui.label(egui::RichText::new(env!("CARGO_PKG_VERSION")).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(text::t("ui.hide")).clicked() {
                    self.show = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                }
                if ui.button(text::t("ui.quit")).clicked() {
                    self.quit = true;
                }
                let label = LANG_CHOICES
                    .iter()
                    .find(|(code, _)| *code == self.language)
                    .map(|(_, name)| *name)
                    .unwrap_or("日本語");
                egui::ComboBox::from_id_salt("language")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for (code, name) in LANG_CHOICES {
                            if ui
                                .selectable_label(self.language == *code, *name)
                                .clicked()
                            {
                                self.handle_language_change(ctx, code);
                            }
                        }
                    });
            });
        });
        ui.separator();
    }

    fn ui_status(&self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new(text::t("status.title")).strong());
        egui::Grid::new("status-grid")
            .num_columns(3)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for row in &self.statuses {
                    let (color, mark) = match row.ok {
                        Some(true) => (egui::Color32::from_rgb(0x4a, 0xde, 0x80), "●"),
                        Some(false) => (egui::Color32::from_rgb(0xf8, 0x71, 0x71), "●"),
                        None => (egui::Color32::from_rgb(0xf0, 0xb4, 0x3c), "○"),
                    };
                    ui.label(egui::RichText::new(mark).color(color));
                    ui.label(text::t(row.label));
                    ui.add_sized(
                        [360.0, 16.0],
                        egui::Label::new(egui::RichText::new(&row.detail).weak()).truncate(),
                    )
                    .on_hover_text(&row.detail);
                    ui.end_row();
                }
            });
    }

    fn ui_update(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(text::t("ui.update_title")).strong());
            ui.label(
                egui::RichText::new(format!(
                    "{} {}",
                    text::t("ui.version"),
                    env!("CARGO_PKG_VERSION")
                ))
                .weak(),
            );
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.updater.busy(), egui::Button::new(text::t("ui.check_update")))
                .clicked()
            {
                self.updater.check();
            }
            if ui
                .add_enabled(
                    self.updater.phase == Phase::Available && self.updater.can_self_update,
                    egui::Button::new(text::t("ui.install_update")),
                )
                .clicked()
            {
                self.updater.download();
            }
            if ui
                .add_enabled(
                    matches!(self.updater.phase, Phase::Downloading),
                    egui::Button::new(text::t("ui.cancel")),
                )
                .clicked()
            {
                self.updater.cancel();
            }
            if ui
                .add_enabled(self.updater.phase == Phase::Ready, egui::Button::new(text::t("ui.restart")))
                .clicked()
            {
                if let Ok(()) = updater::relaunch() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    self.quit = true;
                }
            }
            if !self.updater.can_self_update {
                if ui.button(text::t("ui.open_page")).clicked() {
                    updater::open_release_page();
                }
            }
        });
        if self.updater.phase == Phase::Downloading {
            let total = self.updater.total.unwrap_or(0);
            let fraction = if total > 0 {
                self.updater.downloaded as f32 / total as f32
            } else {
                0.0
            };
            ui.add(
                egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
                    .show_percentage()
                    .desired_width(320.0),
            );
        }
        if !self.updater.message.is_empty() {
            ui.label(&self.updater.message);
        }
        if !self.updater.notes.is_empty() && self.updater.phase == Phase::Available {
            ui.collapsing(text::t("ui.notes"), |ui| {
                ui.label(&self.updater.notes);
            });
        }
    }

    fn ui_config(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(text::t("ui.config")).strong());
            ui.label(egui::RichText::new(&self.config_path).weak());
        });
        ui.horizontal(|ui| {
            ui.label(match &self.paired {
                Some(name) => {
                    format!("{}: {name}", text::t("ui.paired"))
                }
                None => text::t("ui.unpaired").to_string(),
            });
            ui.label("・");
            ui.label(if self.identity {
                text::t("ui.identity_present")
            } else {
                text::t("ui.identity_missing")
            });
        });
    }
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
            self.show = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if let Some("quit") = platform::poll_tray() {
            self.quit = true;
        }
        self.handle_commands(ctx);

        // フォーカスを失ったら隠す（試験では WIN_DEV_NO_AUTOHIDE=1 で無効）。
        let focused = ctx.input(|input| input.viewport().focused);
        if let (Some(false), Some(true)) = (focused, self.focused) {
            if std::env::var("WIN_DEV_NO_AUTOHIDE").is_err() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.show = false;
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
        let rect = ui.max_rect().shrink(6.0);
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(14),
            egui::Color32::from_rgba_unmultiplied(0x14, 0x18, 0x20, 246),
        );
        let inner = rect.shrink(16.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            self.ui_header(&ctx, ui);
            egui::ScrollArea::vertical().show(ui, |ui| {
                self.ui_status(ui);
                ui.add_space(8.0);
                ui.separator();
                self.ui_update(&ctx, ui);
                ui.add_space(8.0);
                ui.separator();
                self.ui_config(ui);
            });
        });
    }
}

