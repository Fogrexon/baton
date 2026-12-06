//! baton デスクトップ（Tauri v2）。Rust 側は `baton` ライブラリの worker を使う。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod updater;

use std::sync::mpsc::Sender;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_notification::NotificationExt;

use baton::cards::Cards;
use baton::config;
use baton::launcher::{self, Action};
use baton::worker::{self, Event, Request};

const DEFAULT_HOTKEY: &str = "Alt+Space";


/// Windows の WebDriver 試験用: `--remote-debugging-port=<port>` を WebView2 に渡す。
/// WIN_DEV_E2E=1 のときだけ有効。それ以外は無視して 1 行警告する。
#[cfg(target_os = "windows")]
fn e2e_remote_debugging_arg() -> Option<String> {
    let requested = std::env::args().find_map(|arg| {
        arg.strip_prefix("--remote-debugging-port=")
            .filter(|port| !port.is_empty())
            .map(str::to_string)
    });
    let port = requested?;
    if std::env::var("WIN_DEV_E2E").ok().as_deref() != Some("1") {
        eprintln!(
            "baton: --remote-debugging-port={port} ignored (set WIN_DEV_E2E=1 to enable WebDriver testing)"
        );
        return None;
    }
    Some(format!("--remote-debugging-port={port}"))
}

struct AppState {
    tx: Sender<Request>,
    hotkey: Mutex<String>,
    cards: Mutex<Cards>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    hotkey: String,
    watch_bot: String,
    default_bot: String,
    accent: String,
    theme: String,
    autostart: bool,
    paired: bool,
    host_name: String,
    device_id: String,
    version: String,
    language: String,
    update_check: bool,
    update_apply: bool,
}

fn settings_now() -> Settings {
    let config = config::load().unwrap_or_default();
    Settings {
        hotkey: config.hotkey.clone().unwrap_or_else(|| DEFAULT_HOTKEY.to_string()),
        // 既定なし。空文字は「未設定」を表す。
        watch_bot: config.watch_bot.clone().unwrap_or_default(),
        default_bot: config.default_bot.clone().unwrap_or_default(),
        accent: config.accent.clone().unwrap_or_else(|| "blue".to_string()),
        theme: config.theme.clone().unwrap_or_else(|| "system".to_string()),
        autostart: config.autostart.unwrap_or(false),
        paired: config.host.is_some(),
        host_name: config.host.as_ref().map(|host| host.name.clone()).unwrap_or_default(),
        device_id: config
            .identity
            .as_ref()
            .map(|identity| identity.device_id.clone())
            .unwrap_or_default(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        language: config.language.clone().unwrap_or_else(|| "auto".to_string()),
        update_check: config.update_check != Some(false),
        update_apply: config.update_apply != Some(false),
    }
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.center();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn hide_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

fn toggle_main(app: &AppHandle) {
    let visible = app
        .get_webview_window("main")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false);
    if visible {
        hide_main(app);
    } else {
        show_main(app);
    }
}

fn register_hotkey(app: &AppHandle, spec: &str) -> Result<(), String> {
    let manager = app.global_shortcut();
    manager.unregister_all().map_err(|error| error.to_string())?;
    manager
        .on_shortcut(spec, |app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                toggle_main(app);
            }
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn submit(state: State<AppState>, input: String) -> Result<(), String> {
    let action = launcher::parse_action(&input);
    if matches!(action, Action::Empty) {
        return Ok(());
    }
    state
        .tx
        .send(Request::Action(action))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn answer_question(
    state: State<AppState>,
    session_id: String,
    question_id: String,
    selected: Vec<String>,
    custom: String,
) -> Result<(), String> {
    state
        .tx
        .send(Request::AnswerQuestion {
            session_id,
            question_id,
            selected,
            custom,
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn answer_view(
    state: State<AppState>,
    session_id: String,
    view_id: String,
    action: String,
    values: serde_json::Value,
) -> Result<(), String> {
    state
        .tx
        .send(Request::AnswerView {
            session_id,
            view_id,
            action,
            values,
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn refresh(state: State<AppState>) -> Result<(), String> {
    state
        .tx
        .send(Request::Refresh)
        .map_err(|error| error.to_string())
}

/// 中身の高さに窓を合わせる（幅は固定）。
#[tauri::command]
fn resize_window(window: tauri::WebviewWindow, height: f64) {
    let target = height.clamp(320.0, 560.0);
    if let Ok(size) = window.inner_size() {
        let scale = window.scale_factor().unwrap_or(1.0);
        if (size.height as f64 / scale - target).abs() < 2.0 {
            return;
        }
    }
    let _ = window.set_size(tauri::LogicalSize::new(800.0, target));
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    hide_main(&app);
}

#[tauri::command]
fn show_window(app: AppHandle) {
    show_main(&app);
}

#[tauri::command]
fn get_settings() -> Settings {
    settings_now()
}

/// 送信先を選んだときに既定の送信先だけを更新する（他の設定を触らない）。
#[tauri::command]
fn set_default_bot(bot: String) -> Result<(), String> {
    let mut config = config::load().map_err(|error| error.to_string())?;
    config.default_bot = if bot.trim().is_empty() {
        None
    } else {
        Some(bot)
    };
    config::save(&config).map_err(|error| error.to_string())
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Result<Settings, String> {
    let mut config = config::load().map_err(|error| error.to_string())?;
    config.hotkey = Some(settings.hotkey.clone());
    config.watch_bot = if settings.watch_bot.trim().is_empty() {
        None
    } else {
        Some(settings.watch_bot.clone())
    };
    config.default_bot = if settings.default_bot.trim().is_empty() {
        None
    } else {
        Some(settings.default_bot.clone())
    };
    config.accent = Some(settings.accent.clone());
    config.theme = Some(settings.theme.clone());
    config.autostart = Some(settings.autostart);
    config.update_check = Some(settings.update_check);
    config.update_apply = Some(settings.update_apply);
    config.language = Some(settings.language.clone());
    config::save(&config).map_err(|error| error.to_string())?;

    apply_language(&app, &settings.language);
    register_hotkey(&app, &settings.hotkey)?;
    *state.hotkey.lock().unwrap() = settings.hotkey.clone();

    apply_autostart(&app, settings.autostart)?;
    Ok(settings_now())
}

fn apply_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|error| error.to_string())
}

/// クリップボードの画像を QR として読み、ペアリングを開始する。
#[tauri::command]
fn pair_from_clipboard(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let image = match app.clipboard().read_image() {
        Ok(image) => image,
        Err(_) => {
            return Err(
                baton::lang::t("gui.clipboard_no_image").to_string(),
            )
        }
    };
    let width = image.width() as usize;
    let height = image.height() as usize;
    let rgba = image.rgba();
    let mut luma = Vec::with_capacity(width * height);
    for pixel in rgba.chunks_exact(4) {
        let alpha = pixel[3] as f32 / 255.0;
        let value = (0.2126 * pixel[0] as f32 + 0.7152 * pixel[1] as f32 + 0.0722 * pixel[2] as f32)
            * alpha
            + 255.0 * (1.0 - alpha);
        luma.push(value.clamp(0.0, 255.0) as u8);
    }
    let uri = baton::qr::uri_from_luma(width, height, &luma).map_err(|error| error.to_string())?;
    state
        .tx
        .send(Request::Action(Action::Pair { uri: Some(uri) }))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn pair_uri(state: State<AppState>, uri: String) -> Result<(), String> {
    state
        .tx
        .send(Request::Action(Action::Pair { uri: Some(uri) }))
        .map_err(|error| error.to_string())
}

/// トレイのメニュー（言語に合わせる）。id は show / quit のまま。
fn tray_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem};
    let show = MenuItem::with_id(app, "show", baton::lang::t("tray.show"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", baton::lang::t("tray.quit"), true, None::<&str>)?;
    Menu::with_items(app, &[&show, &quit])
}

fn refresh_tray(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        if let Ok(menu) = tray_menu(app) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

/// 言語を決めてバックエンド（トレイ・通知・更新の文言）へ反映する。
fn apply_language(app: &AppHandle, value: &str) {
    let lang = if value == "auto" {
        // auto のときは UI が解決した値を待つ。ここでは環境変数から。
        baton::lang::current()
    } else {
        baton::lang::Lang::parse(value).unwrap_or(baton::lang::Lang::Ja)
    };
    baton::lang::set_override(Some(lang));
    refresh_tray(app);
}

/// UI が解決した言語を伝える（auto のときの OS 判定は WebView 側が正確）。
#[tauri::command]
fn set_language(app: AppHandle, lang: String) -> Result<(), String> {
    let resolved = baton::lang::Lang::parse(&lang).unwrap_or(baton::lang::Lang::Ja);
    baton::lang::set_override(Some(resolved));
    refresh_tray(&app);
    Ok(())
}

#[tauri::command]
fn update_status(app: AppHandle) -> updater::UpdateState {
    updater::snapshot(&app)
}

#[tauri::command]
async fn update_check(app: AppHandle) -> Result<updater::UpdateState, String> {
    updater::check(app.clone(), false).await;
    Ok(updater::snapshot(&app))
}

#[tauri::command]
fn update_download(app: AppHandle) {
    updater::start_download(app);
}

#[tauri::command]
fn update_cancel(app: AppHandle) -> updater::UpdateState {
    updater::cancel(&app);
    updater::snapshot(&app)
}

#[tauri::command]
fn update_restart(app: AppHandle) {
    updater::restart(&app);
}

/// 外部ブラウザで URL を開く（.deb のときに Release ページを出す）。
#[tauri::command]
fn open_release_page(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err(baton::lang::t("gui.only_https").to_string());
    }
    #[cfg(target_os = "windows")]
    let spawned = std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(&url)
        .spawn();
    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let spawned = std::process::Command::new("xdg-open").arg(&url).spawn();
    spawned.map(|_| ()).map_err(|error| error.to_string())
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn main() {
    baton::install_crypto_provider();
    if let Err(error) = baton::config::migrate_legacy() {
        eprintln!("baton: cannot migrate the old settings: {error}");
    }
    baton::autostart::cleanup_legacy();
    let worker = worker::spawn();
    let tx = worker.tx.clone();
    let events = worker.rx;

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // 2 回目の起動（ホットキーが使えない環境の代替）。--show でも素の起動でも表示する。
            let _ = argv;
            show_main(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(updater::Updates::new())
        .manage(AppState {
            tx,
            hotkey: Mutex::new(
                config::load()
                    .ok()
                    .and_then(|config| config.hotkey)
                    .unwrap_or_else(|| DEFAULT_HOTKEY.to_string()),
            ),
            cards: Mutex::new(Cards::default()),
        })
        .invoke_handler(tauri::generate_handler![
            submit,
            answer_question,
            answer_view,
            refresh,
            hide_window,
            show_window,
            resize_window,
            get_settings,
            save_settings,
            set_default_bot,
            pair_from_clipboard,
            pair_uri,
            quit_app,
            set_language,
            update_status,
            update_check,
            update_download,
            update_cancel,
            update_restart,
            open_release_page
        ])
        .setup(move |app| {
            // macOS: Dock に出さない（常駐ランチャー）。
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();

            // 窓は tauri.conf.json ではなくここで作る（Windows の WebDriver 試験で
            // WebView2 の引数を足すため）。既定の引数は消さず追記する。
            {
                use tauri::{WebviewUrl, WebviewWindowBuilder};
                let mut builder = WebviewWindowBuilder::new(
                    &handle,
                    "main",
                    WebviewUrl::App("index.html".into()),
                )
                .title("Baton")
                .inner_size(800.0, 420.0)
                .min_inner_size(620.0, 320.0)
                .decorations(false)
                .transparent(true)
                .always_on_top(true)
                .resizable(true)
                .visible(false);
                #[cfg(target_os = "windows")]
                {
                    if let Some(debug_arg) = e2e_remote_debugging_arg() {
                        builder = builder.additional_browser_args(&debug_arg);
                    }
                }
                let window = builder.build()?;
                let _ = window.center();
            }

            updater::start(handle.clone());

            // 起動引数 --show: 常駐を待たずに窓を出す（試験・ホットキーなし環境用）。
            if std::env::args().any(|arg| arg == "--show") {
                show_main(&handle);
            }

            // トレイ（表示 / 終了）。
            {
                use tauri::tray::{TrayIconBuilder, TrayIconEvent};
                let menu = tray_menu(&handle)?;
                let mut tray = TrayIconBuilder::with_id("main-tray")
                    .tooltip("Baton")
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "show" => show_main(app),
                        "quit" => app.exit(0),
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::DoubleClick { .. } = event {
                            show_main(tray.app_handle());
                        }
                    });
                if let Some(icon) = handle.default_window_icon() {
                    tray = tray.icon(icon.clone());
                }
                tray.build(&handle)?;
            }

            // ホットキー。
            let hotkey = app
                .state::<AppState>()
                .hotkey
                .lock()
                .unwrap()
                .clone();
            if let Err(error) = register_hotkey(&handle, &hotkey) {
                eprintln!("baton: cannot register the global shortcut {hotkey}: {error}");
            }

            // フォーカスを失ったら隠す（トレイや他アプリへ移ったとき）。
            // 試験では WIN_DEV_NO_AUTOHIDE=1 で無効化する（xdotool で操作する間、窓を保つ）。
            let autohide = std::env::var("WIN_DEV_NO_AUTOHIDE").is_err();
            if autohide {
            if let Some(window) = app.get_webview_window("main") {
                let window_for_event = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        let _ = window_for_event.hide();
                    }
                });
            }
            }

            // worker のイベントをフロントへ流し、着信は通知にも回す。
            let emit_handle = handle.clone();
            std::thread::spawn(move || {
                let mut last_watch = String::new();
                while let Ok(event) = events.recv() {
                    if let Event::WatchStatus(text) = &event {
                        last_watch = text.clone();
                    }
                    let _ = emit_handle.emit("worker-event", &event);
                    if let Event::Incoming { bot, text } = &event {
                        let visible = emit_handle
                            .get_webview_window("main")
                            .and_then(|window| window.is_visible().ok())
                            .unwrap_or(false);
                        if !visible {
                            let _ = emit_handle
                                .notification()
                                .builder()
                                .title(baton::lang::tf("notify.new_from", &[bot]))
                                .body(text.chars().take(180).collect::<String>())
                                .show();
                        }
                    }
                    let _ = &last_watch;
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running baton");
}
