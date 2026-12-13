//! Baton 0.7.0 Phase 1 — Rust only（egui + eframe）のランチャー。
//!
//! WebView を使わない。トレイ・ホットキー・通知・単一インスタンス・自動起動・更新を
//! Tauri プラグイン無しで動かし、失敗は画面に出す。
//!
//! 描画は **wgpu**（D3D12 / Metal / Vulkan / GL）。OpenGL 2.0+ が無い環境でも
//! ソフトウェアアダプタ（Windows の WARP など）に落ちて動く。
//!
//! 窓の扱い（v0.6.2 のバグを繰り返さない）:
//! - 高さの決定は `ui::clamp_height` の 1 か所だけ。描画は `ui.max_rect()`（= 窓の
//!   実サイズ）をそのまま使い、窓へ返す値も同じものを使う。
//! - DPI 換算は egui の論理座標に一本化する（ここでは換算しない）。
//! - 角丸は `theme::RADIUS_PANEL` だけ。OS 側の丸めは `platform::unify_window_corners`
//!   で切る。
//! - 描画中の panic は `error::guard` で受け、フォールバック画面を出す。

// インストーラ・スタートメニュー・自動更新から起動したときに cmd の窓を出さない。
// （debug ビルドは端末から走らせてログを読むのでコンソールのまま）。
// 端末から起動された release は `platform::prepare_stdio` が親コンソールへ繋ぐ。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod control;
mod error;
mod fonts;
mod i18n;
mod model;
mod platform;
mod settings;
mod text;
mod theme;
mod ui;
mod updater;

use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use serde_json::json;

use baton::launcher::Action;
use baton::worker::{Event, Request, Worker};
use settings::SettingsDraft;
use ui::{PairingState, UiAction, UiModel, UpdateView};
use updater::Updater;

/// 自動の更新確認の間隔（Tauri 版と同じ 6 時間）。
const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

fn main() -> eframe::Result<()> {
    // ログより先に標準出力/エラーを用意する（コンソールが無くても panic しない）。
    platform::prepare_stdio();
    let args: Vec<String> = std::env::args().collect();

    // 更新の適用後に、新しい exe が期待どおりかを確かめるための隠しモード。
    // GUI も single-instance も初期化せず、版だけ返して終わる。
    if args.iter().any(|arg| arg == updater::UPDATE_PROBE_ARG) {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    // 適用の後始末（インストーラの完了待ち・検証・ロールバック・再起動）。
    // これも GUI より前に処理する。
    if let Some(index) = args.iter().position(|arg| arg == updater::FINISH_UPDATE_ARG) {
        let Some(marker) = args.get(index + 1) else {
            eprintln!("baton: {} needs the marker path", updater::FINISH_UPDATE_ARG);
            std::process::exit(2);
        };
        match updater::finish_update_worker(marker) {
            Ok(()) => return Ok(()),
            Err(error) => {
                eprintln!("baton: the update did not finish: {error}");
                std::process::exit(1);
            }
        }
    }

    let show = args.iter().any(|arg| arg == "--show");

    baton::install_crypto_provider();
    if let Err(error) = baton::config::migrate_legacy() {
        eprintln!("baton: cannot migrate the old settings: {error}");
    }
    platform::cleanup_autostart_legacy();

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
            .with_min_inner_size([640.0, ui::MIN_HEIGHT])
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

/// 自動更新の予定（起動時と 6 時間ごと）。
struct AutoUpdate {
    next: Option<Instant>,
}

impl AutoUpdate {
    fn from_config(config: &baton::config::Config) -> Self {
        let enabled = config.update_check != Some(false);
        Self {
            next: enabled.then(|| Instant::now() + AUTO_CHECK_INTERVAL),
        }
    }

    fn due(&self) -> bool {
        self.next.is_some_and(|at| Instant::now() >= at)
    }

    fn reschedule(&mut self) {
        self.next = self.next.map(|_| Instant::now() + AUTO_CHECK_INTERVAL);
    }
}

struct BatonApp {
    ui: UiModel,
    worker: Worker,
    updater: Updater,
    auto: AutoUpdate,
    /// 設定 `update_apply`（OFF なら自動取得しない）。
    auto_apply: bool,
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
    /// 自前描画の角丸へ寄せたか（1 回だけ）。
    corners_done: bool,
    /// 最後にログへ出した窓とパネルの実サイズ。
    logged_panel: (f32, f32, f32, f32),
    /// エラーバウンダリが受けた panic（出ていればフォールバック画面）。
    boundary: Option<String>,
    /// 試験用: 次の描画で 1 回だけ panic する（制御チャネル `crash`）。
    crash_once: bool,
    /// 設定のテーマ/アクセント（`system` の追従に使う）。
    theme_choice: Option<String>,
    accent_choice: Option<String>,
    /// いま適用しているシステムのライト/ダーク。
    system_dark: Option<bool>,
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

        let theme_choice = config.theme.clone();
        let accent_choice = config.accent.clone();
        // 実測用: egui が拾った値とレジストリの値を 1 行残す（Windows で確認する）。
        let egui_theme = cc.egui_ctx.input(|input| input.raw.system_theme);
        let registry_dark = platform::system_dark();
        eprintln!(
            "baton: system theme: egui={egui_theme:?} registry_dark={registry_dark:?}"
        );
        let system_dark = Some(theme::system_is_dark(
            registry_dark,
            egui_theme.map(|theme| theme == egui::Theme::Dark),
        ));
        let palette = palette_for(config.theme.as_deref(), config.accent.as_deref(), &cc.egui_ctx);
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

        let auto = AutoUpdate::from_config(&config);
        let auto_apply = config.update_apply != Some(false);
        let update_check = config.update_check != Some(false);

        let mut app = Self {
            ui,
            worker,
            updater: Updater::new(),
            auto,
            auto_apply,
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
            corners_done: false,
            logged_panel: (0.0, 0.0, 0.0, 0.0),
            boundary: None,
            crash_once: false,
            theme_choice,
            accent_choice,
            system_dark,
        };
        // 前回の適用が失敗して旧版に戻った場合、UI に「更新に失敗しました」を出す。
        if std::env::var("BATON_UPDATE_FAILED").ok().as_deref() == Some("1") {
            std::env::remove_var("BATON_UPDATE_FAILED");
            eprintln!("baton: the previous update failed; the old version is running");
            app.updater.report_apply_failed();
        }
        app.register_hotkey();
        Self::detect_autostart(&mut app);
        // 起動時の自動確認（設定が OFF なら何もしない）。
        if update_check {
            app.updater.check_with(true);
        }
        app
    }

    fn register_hotkey(&mut self) {
        let label = baton::config::load()
            .ok()
            .and_then(|config| config.hotkey)
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| settings::DEFAULT_HOTKEY.to_string());
        self.register_hotkey_with(&label);
    }

    fn register_hotkey_with(&mut self, label: &str) {
        // 同じホットキーでも登録し直すため、先に前の管理を落とす。
        self.hotkey = None;
        match platform::register_hotkey(label) {
            Ok(hotkey) => {
                self.set_status("status.hotkey", Some(true), hotkey.label.clone());
                self.hotkey = Some(hotkey);
                self.hotkey_error = None;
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

    /// 設定の保存（ホットキー・通知・送信先・テーマ・アクセント・自動起動・言語・更新）。
    fn save_settings(&mut self, ctx: &egui::Context, draft: SettingsDraft) {
        let mut config = match baton::config::load() {
            Ok(config) => config,
            Err(error) => {
                self.ui.toast(format!("{error:#}"), ui_time(ctx));
                return;
            }
        };
        draft.apply_to(&mut config);
        if let Err(error) = baton::config::save(&config) {
            self.ui.toast(format!("{error:#}"), ui_time(ctx));
            return;
        }

        // 言語・配色は即時に反映する。
        baton::lang::set_override(baton::lang::Lang::parse(&draft.language));
        self.ui.set_language(&draft.language);
        self.updater.relocalize();
        self.theme_choice = Some(draft.theme.clone());
        self.accent_choice = Some(draft.accent.clone());
        self.system_dark = Some(current_system_dark(ctx));
        self.ui.palette = palette_for(Some(&draft.theme), Some(&draft.accent), ctx);

        // 送信先: 既定を保存し、いま未設定ならそれを使う。
        self.ui.default_bot = draft.default_bot.clone();
        if self.ui.target.is_none() {
            self.ui.target = draft.default_bot.clone();
        }

        // ホットキーは登録し直す（変わっていなくても同じ）。
        self.register_hotkey_with(&draft.hotkey);
        let mut warning = self
            .hotkey_error
            .as_ref()
            .map(|error| format!("{}: {error}", i18n::t("settings.hotkey")));

        // 自動起動。
        match platform::autostart_set(draft.autostart) {
            Ok(()) => {
                self.autostart = Some(draft.autostart);
                self.set_status("status.autostart", Some(true), status_bool(draft.autostart));
            }
            Err(error) => {
                warning.get_or_insert(format!("{}: {error}", i18n::t("settings.autostart")));
                self.set_status("status.autostart", Some(false), error);
            }
        }

        // 自動更新の予定と自動取得の可否。
        self.auto = AutoUpdate::from_config(&config);
        self.auto_apply = draft.update_apply;

        self.rebuild_texts();
        self.ui.back();
        // 保存はできている。OS 連携だけ失敗したときは理由を出す（黙って隠さない）。
        let message = warning.unwrap_or_else(|| i18n::t("settings.saved").to_string());
        self.ui.toast(message, ui_time(ctx));
        ctx.request_repaint();
    }

    /// 言語だけを即時に保存・反映する（設定画面の言語欄）。
    fn apply_language(&mut self, ctx: &egui::Context, code: &str) {
        if let Ok(mut config) = baton::config::load() {
            config.language = Some(code.to_string());
            let _ = baton::config::save(&config);
        }
        baton::lang::set_override(baton::lang::Lang::parse(code));
        self.ui.set_language(code);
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
                "target" => {
                    // 試験用: 送信先を直接切り替える（空なら未設定）。
                    let value = request.arg.as_deref().unwrap_or("").trim();
                    self.ui.target = (!value.is_empty()).then(|| value.to_string());
                }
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
                "settings" => actions.push(UiAction::OpenSettings),
                "update" => actions.push(UiAction::OpenUpdate),
                "scrollupdate" => self.ui.scroll_to_update = 4,
                // 試験用: エラー帯を出す（実画面の撮影で、帯の有り無しを撮り分けるため）。
                "toast" => self
                    .ui
                    .toast(request.arg.clone().unwrap_or_default(), now),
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
                        self.apply_language(ctx, &code);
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
                // 試験用: 画面の状態を直接入れる（BATON_E2E=1 のときだけ届く）。
                "bots" => {
                    let bots = request
                        .arg
                        .as_deref()
                        .unwrap_or("")
                        .split(',')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_string)
                        .collect();
                    self.ui.set_bots(bots);
                }
                "pairing" => match request.arg.as_deref().unwrap_or("") {
                    "waiting" => {
                        self.ui.begin_pairing();
                    }
                    "failed" => {
                        self.ui.fail_pairing(baton::lang::t("pairing.timeout_hint"));
                    }
                    _ => self.ui.set_pairing(PairingState::Idle),
                },
                "crash" => {
                    if control::enabled() {
                        self.crash_once = true;
                    }
                }
                _ => {}
            }
        }
        self.apply(ctx, actions);
    }

    /// 画面から出てきた操作を実行する。
    fn apply(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        let now = ui_time(ctx);
        for action in actions {
            match action {
                UiAction::Send(input) => {
                    let parsed = baton::launcher::parse_action(&input);
                    if matches!(parsed, Action::Empty) {
                        continue;
                    }
                    if self.worker.tx.send(Request::Action(parsed)).is_err() {
                        self.ui.toast("worker is gone", now);
                        self.ui.pending_send = false;
                        if self.ui.pairing.is_waiting() {
                            self.ui.set_pairing(PairingState::Idle);
                        }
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
                UiAction::SelectDefaultBot(bot) => {
                    if bot.is_empty() {
                        continue;
                    }
                    if let Ok(mut config) = baton::config::load() {
                        // 既定の送信先だけを保存する（他の設定は触らない）。
                        config.default_bot = Some(bot.clone());
                        let _ = baton::config::save(&config);
                    }
                    self.ui.default_bot = Some(bot);
                }
                UiAction::OpenSettings => {
                    let config = baton::config::load().unwrap_or_default();
                    self.ui.open_settings_with(&config);
                }
                UiAction::OpenUpdate => {
                    let config = baton::config::load().unwrap_or_default();
                    self.ui.open_settings_for_update(&config);
                    // 「更新」欄を開いたら、そのまま確認を始める（Tauri 版と同じ）。
                    self.updater.check();
                }
                UiAction::SaveSettings(draft) => self.save_settings(ctx, draft),
                UiAction::SetLanguage(code) => self.apply_language(ctx, &code),
                UiAction::CheckUpdate => self.updater.check(),
                UiAction::DownloadUpdate => self.updater.download(),
                UiAction::CancelUpdate => self.updater.cancel(),
                UiAction::RestartUpdate => self.restart_to_update(ctx),
                UiAction::OpenDownloadPage => updater::open_release_page(),
                UiAction::RetryUpdate { download } => {
                    if download {
                        self.updater.download();
                    } else {
                        self.updater.check();
                    }
                }
                UiAction::Quit => self.quit = true,
                UiAction::Copy(text) => ctx.copy_text(text),
                UiAction::Hide => self.set_visible(ctx, false),
            }
        }
    }

    /// 「再起動して更新」。適用済みなら新しい実行ファイルを起動して終わる。
    fn restart_to_update(&mut self, ctx: &egui::Context) {
        match updater::relaunch() {
            Ok(()) => self.quit = true,
            Err(error) => self.ui.toast(error, ui_time(ctx)),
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

    /// `system` のとき、OS のライト/ダーク変更に追従する（200ms ごとの logic で見る）。
    fn follow_system_theme(&mut self, ctx: &egui::Context) {
        if !theme::follows_system(self.theme_choice.as_deref()) {
            return;
        }
        let dark = current_system_dark(ctx);
        if self.system_dark == Some(dark) {
            return;
        }
        self.system_dark = Some(dark);
        // 次のフレームで `UiModel::show` が theme::apply する。
        self.ui.palette = theme::palette(Some("system"), Some(dark))
            .with_accent(self.accent_choice.as_deref());
        ctx.request_repaint();
    }

    /// 更新の状態を取り込み、自動の確認・取得を進める。
    fn drive_updater(&mut self, ctx: &egui::Context) {
        if self.auto.due() && !self.updater.busy() {
            let enabled = baton::config::load()
                .map(|config| config.update_check != Some(false))
                .unwrap_or(true);
            if enabled {
                self.updater.check_with(true);
            }
            self.auto.reschedule();
        }
        if self.updater.poll() {
            ctx.request_repaint();
        }
        if self.updater.should_auto_download(self.auto_apply) {
            self.updater.download();
        }
        self.ui
            .sync_update(UpdateView::from_updater(&self.updater));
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
            "boundary": self.boundary,
            "update": {
                "phase": self.updater.phase.as_str(),
                "version": self.updater.version,
                "message": self.updater.message,
                "downloaded": self.updater.downloaded,
                "total": self.updater.total,
                "can_self_update": self.updater.can_self_update,
                "endpoint": self.updater.endpoint,
                "last_checked": self.updater.last_checked,
                "notes": self.updater.notes,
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

    /// エラーバウンダリのフォールバック画面。
    fn ui_boundary(&mut self, ui: &mut egui::Ui) {
        let palette = self.ui.palette;
        let rect = theme::panel_rect(ui.max_rect());
        theme::fill_rounded(ui, rect, theme::RADIUS_PANEL, palette.bg);
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(theme::RADIUS_PANEL),
            egui::Stroke::new(1.0, palette.border),
            egui::StrokeKind::Inside,
        );
        let inner = rect.shrink(theme::PANEL_PADDING + 12.0);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        child.add_space(14.0);
        child.label(
            egui::RichText::new(i18n::t("error.title"))
                .size(17.0)
                .strong()
                .color(palette.danger),
        );
        child.add_space(6.0);
        child.add(
            egui::Label::new(
                egui::RichText::new(i18n::t("error.body"))
                    .size(13.0)
                    .color(palette.text),
            )
            .wrap(),
        );
        if let Some(message) = self.boundary.clone() {
            child.add_space(6.0);
            child.add(
                egui::Label::new(
                    egui::RichText::new(i18n::tf("error.detail", &[("error", &message)]))
                        .size(12.0)
                        .color(palette.muted),
                )
                .wrap(),
            );
        }
        child.add_space(12.0);
        child.horizontal(|ui| {
            if ui
                .button(egui::RichText::new(i18n::t("error.reload")).size(13.5))
                .clicked()
            {
                // 画面を作り直す（次のフレームから通常描画へ戻る）。
                self.boundary = None;
                self.ui.window_height = 0.0;
            }
            if ui
                .button(egui::RichText::new(i18n::t("error.restart")).size(13.5))
                .clicked()
            {
                let _ = updater::relaunch();
                self.quit = true;
            }
        });
    }
}

fn current_system_dark(ctx: &egui::Context) -> bool {
    let egui = ctx.input(|input| input.raw.system_theme.map(|theme| theme == egui::Theme::Dark));
    theme::system_is_dark(platform::system_dark(), egui)
}

fn palette_for(
    theme: Option<&str>,
    accent: Option<&str>,
    ctx: &egui::Context,
) -> theme::Palette {
    theme::palette(theme, Some(current_system_dark(ctx))).with_accent(accent)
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
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // ホットキー・トレイ・制御コマンドはフレームが来ないと拾えない。
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
        if !self.corners_done {
            self.corners_done = true;
            platform::unify_window_corners(frame);
        }
        // 窓の実形状を、描画の角丸（`theme::RADIUS_PANEL`）と同じ半径に切る。
        // サイズ・DPI・最大化が変わったときだけ設定し直す（中で記録している）。
        platform::apply_window_region(frame, ctx);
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
        self.follow_system_theme(ctx);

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

        self.drive_updater(ctx);
        self.publish_state();

        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        {
            // 窓とパネルの実サイズ。変わったときだけ出す（1px のずれを見落とさないため）。
            let content = ctx.content_rect();
            let max = ui.max_rect();
            let size = (content.width(), content.height(), max.width(), max.height());
            if self.logged_panel != size {
                self.logged_panel = size;
                let inner = ctx
                    .input(|input| input.viewport().inner_rect)
                    .map(|rect| format!("{}x{}", rect.width(), rect.height()))
                    .unwrap_or_else(|| "<none>".to_string());
                eprintln!(
                    "baton: window: inner={inner} content={}x{} panel={}x{} at ({}, {}) ppp={}",
                    content.width(),
                    content.height(),
                    max.width(),
                    max.height(),
                    max.left(),
                    max.top(),
                    ctx.pixels_per_point()
                );
            }
        }
        if self.boundary.is_some() {
            self.ui_boundary(ui);
            ctx.request_repaint();
            return;
        }
        let now = ui_time(&ctx);
        // 試験用の panic 注入も **ガードの内側** で起こす（フォールバック画面の証跡）。
        let crash = std::mem::take(&mut self.crash_once);
        // 描画中の panic はここで受け止め、次のフレームでフォールバック画面を出す。
        match error::guard(|| {
            if crash {
                panic!("BATON_E2E: injected panic");
            }
            self.ui.show(ui, now)
        }) {
            Ok(actions) => self.apply(&ctx, actions),
            Err(message) => {
                eprintln!("baton: the frame panicked: {message}");
                self.boundary = Some(message);
                ctx.request_repaint();
            }
        }

        if !self.ui.show {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }
}

/// 画面の自動試験（`egui_kittest` で AccessKit 経由に操作する）。
#[cfg(test)]
mod tests;
