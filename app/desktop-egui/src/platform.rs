//! OS 依存の部分（トレイ・ホットキー・通知・単一インスタンス・自動起動）を
//! Tauri プラグイン無しで動かす。失敗は握りつぶさず、画面に出すために返す。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};

use crate::text::t as text;

pub const CONTROL_PORT: u16 = 41_789;
pub const SHOW_PORT: u16 = 41_790;

static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);
static MODAL_SHOW: AtomicBool = AtomicBool::new(false);

pub fn take_show_request() -> bool {
    SHOW_REQUESTED.swap(false, Ordering::SeqCst)
}

pub fn modal_show_requested() -> bool {
    MODAL_SHOW.swap(false, Ordering::SeqCst)
}

pub fn request_show() {
    SHOW_REQUESTED.store(true, Ordering::SeqCst);
    crate::control::wake();
}

/// 2 本目の起動。1 本目に「表示」を頼んで終わる。
pub fn notify_existing() -> bool {
    match TcpStream::connect(("127.0.0.1", SHOW_PORT)) {
        Ok(mut stream) => {
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = stream.write_all(b"show\n");
            let mut reply = String::new();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = stream.read_to_string(&mut reply);
            true
        }
        Err(_) => false,
    }
}

/// 1 本目。表示要求を受ける小さなサーバ。
pub fn spawn_show_listener() -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", SHOW_PORT))
        .map_err(|error| format!("show listener: {error}"))?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buffer = [0u8; 32];
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            if let Ok(read) = stream.read(&mut buffer) {
                if buffer[..read].starts_with(b"show") {
                    request_show();
                    let _ = stream.write_all(b"ok\n");
                }
            }
        }
    });
    Ok(())
}

/* ---------------- トレイ ---------------- */

pub struct Tray {
    _icon: tray_icon::TrayIcon,
}

pub fn build_tray() -> Result<Tray, String> {
    let show = MenuItem::with_id(
        "show",
        text("tray.show"),
        true,
        None,
    );
    let quit = MenuItem::with_id(
        "quit",
        text("tray.quit"),
        true,
        None,
    );
    let menu = Menu::with_items(&[&show, &quit]).map_err(|error| error.to_string())?;
    let icon = tray_icon::Icon::from_rgba(tray_icon_rgba(), 32, 32)
        .map_err(|error| error.to_string())?;
    let icon = tray_icon::TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Baton")
        .with_icon(icon)
        .build()
        .map_err(|error| error.to_string())?;
    Ok(Tray { _icon: icon })
}

/// 32x32 の単色アイコン（Phase 0 は仮。0.7.0 で本物のアイコンに差し替える）。
fn tray_icon_rgba() -> Vec<u8> {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let inside = (6..26).contains(&x) && (6..26).contains(&y);
            let edge = inside && (x < 9 || x > 22 || y < 9 || y > 22);
            let (r, g, b, a) = if edge {
                (0x3b, 0x82, 0xf6, 255)
            } else if inside {
                (0x1e, 0x29, 0x3b, 255)
            } else {
                (0, 0, 0, 0)
            };
            data.extend_from_slice(&[r, g, b, a]);
        }
    }
    data
}

/// メニューのクリックを拾う。押されたら "show" / "quit" を返す。
pub fn poll_tray() -> Option<&'static str> {
    while let Ok(event) = MenuEvent::receiver().try_recv() {
        match event.id.0.as_str() {
            "show" => {
                request_show();
            }
            "quit" => return Some("quit"),
            _ => {}
        }
    }
    None
}

/* ---------------- グローバルホットキー ---------------- */

pub struct Hotkey {
    _manager: GlobalHotKeyManager,
    pub label: String,
}

pub fn register_hotkey(label: &str) -> Result<Hotkey, String> {
    let (modifiers, code) = parse_hotkey(label).ok_or_else(|| format!("cannot parse: {label}"))?;
    let manager = GlobalHotKeyManager::new().map_err(|error| error.to_string())?;
    manager
        .register(global_hotkey::hotkey::HotKey::new(Some(modifiers), code))
        .map_err(|error| error.to_string())?;
    Ok(Hotkey {
        _manager: manager,
        label: label.to_string(),
    })
}

fn parse_hotkey(label: &str) -> Option<(global_hotkey::hotkey::Modifiers, global_hotkey::hotkey::Code)> {
    use global_hotkey::hotkey::{Code, Modifiers};
    let mut modifiers = Modifiers::empty();
    let mut code = None;
    for part in label.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "alt" | "option" => modifiers |= Modifiers::ALT,
            "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
            "shift" => modifiers |= Modifiers::SHIFT,
            "super" | "meta" | "cmd" | "command" => modifiers |= Modifiers::SUPER,
            "space" => code = Some(Code::Space),
            "k" => code = Some(Code::KeyK),
            other => {
                if let Some(rest) = other.strip_prefix('f') {
                    if let Ok(number) = rest.parse::<u8>() {
                        code = Some(match number {
                            1 => Code::F1,
                            2 => Code::F2,
                            3 => Code::F3,
                            4 => Code::F4,
                            5 => Code::F5,
                            6 => Code::F6,
                            7 => Code::F7,
                            8 => Code::F8,
                            9 => Code::F9,
                            10 => Code::F10,
                            11 => Code::F11,
                            12 => Code::F12,
                            _ => return None,
                        });
                    }
                }
            }
        }
    }
    code.map(|code| (modifiers, code))
}

/// ホットキーの押下。押されたら true。
pub fn hotkey_pressed() -> bool {
    while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
        if event.state == HotKeyState::Pressed {
            return true;
        }
    }
    false
}

/* ---------------- 通知 ---------------- */

pub fn notify(summary: &str, body: &str) -> Result<(), String> {
    notify_rust::Notification::new()
        .summary(summary)
        .body(body)
        .appname("Baton")
        .timeout(notify_rust::Timeout::Milliseconds(5000))
        .show()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/* ---------------- 自動起動 ---------------- */

pub fn autostart_enabled() -> Result<bool, String> {
    baton::autostart::is_enabled().map_err(|error| error.to_string())
}

pub fn autostart_set(enabled: bool) -> Result<(), String> {
    baton::autostart::apply(enabled).map_err(|error| error.to_string())
}

/* ---------------- 窓の角丸 ---------------- */

/// 自前描画の角丸だけを使う（OS 側の丸めと重ねない）。
///
/// Windows 11 の DWM は装飾なしの窓も丸めるため、そのままにすると
/// `theme::RADIUS_PANEL` の描画と二重になって「角が浮く」。Tauri 版と同じく
/// `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND` を設定して、
/// 角丸の定義を 1 か所（`theme::RADIUS_PANEL`）に寄せる。
/// Windows 10 など属性が無い環境では失敗するだけで、他に影響しない。
#[cfg(windows)]
pub fn unify_window_corners(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    };

    let handle = match frame.window_handle() {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("baton: cannot read the window handle: {error}");
            return;
        }
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as *mut core::ffi::c_void;
    let preference = DWMWCP_DONOTROUND;
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &preference as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&preference) as u32,
        )
    };
    if result != 0 {
        eprintln!("baton: cannot disable the DWM rounded corners: HRESULT {result}");
    }
}

#[cfg(not(windows))]
pub fn unify_window_corners(_frame: &eframe::Frame) {}

/* ---------------- 単一インスタンス ---------------- */

static INSTANCE: OnceLock<single_instance::SingleInstance> = OnceLock::new();

/// 1 本目なら true。2 本目なら 1 本目に表示を頼む。
pub fn claim_single_instance() -> bool {
    let Ok(instance) = single_instance::SingleInstance::new("work.fogrex.baton.egui") else {
        // ロックが作れない環境では二重起動を許す（起動できないよりはまし）。
        return true;
    };
    let single = instance.is_single();
    let _ = INSTANCE.set(instance);
    if !single {
        let _ = notify_existing();
    }
    single
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_default_hotkey() {
        assert!(parse_hotkey("Alt+Space").is_some());
        assert!(parse_hotkey("Ctrl+Shift+Space").is_some());
        assert!(parse_hotkey("Ctrl+Shift+K").is_some());
        assert!(parse_hotkey("nonsense").is_none());
    }

    #[test]
    fn tray_icon_has_the_expected_size() {
        assert_eq!(tray_icon_rgba().len(), 32 * 32 * 4);
    }
}
