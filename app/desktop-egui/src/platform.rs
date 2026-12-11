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
use crate::theme;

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

/// 自動起動の登録状態。
///
/// macOS は LaunchAgent の plist を直接見る。`baton::autostart`（auto-launch）は
/// AppleScript で System Events を叩く設定になっており、起動のたびに
/// 「"Baton" wants access to control "System Events"」の許可ダイアログが出て
/// メインスレッドが止まる。Tauri 版（`MacosLauncher::LaunchAgent`）と同じ
/// LaunchAgent を使えば、そのダイアログは出ない。
#[cfg(target_os = "macos")]
pub fn autostart_enabled() -> Result<bool, String> {
    Ok(launch_agent_path()?.exists())
}

#[cfg(target_os = "macos")]
pub fn autostart_set(enabled: bool) -> Result<(), String> {
    let path = launch_agent_path()?;
    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        std::fs::write(
            &path,
            launch_agent_plist(baton::autostart::app_name(), &exe.display().to_string()),
        )
        .map_err(|error| error.to_string())?;
    } else if path.exists() {
        std::fs::remove_file(&path).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn launch_agent_dir() -> Result<std::path::PathBuf, String> {
    dirs::home_dir()
        .map(|home| home.join("Library").join("LaunchAgents"))
        .ok_or_else(|| "this system has no home directory".to_string())
}

#[cfg(target_os = "macos")]
fn launch_agent_path() -> Result<std::path::PathBuf, String> {
    Ok(launch_agent_path_in(
        &launch_agent_dir()?,
        baton::autostart::app_name(),
    ))
}

/// `~/Library/LaunchAgents/<label>.plist`。macOS 以外でもテストできる。
pub fn launch_agent_path_in(dir: &std::path::Path, label: &str) -> std::path::PathBuf {
    dir.join(format!("{label}.plist"))
}

#[cfg(not(target_os = "macos"))]
pub fn autostart_enabled() -> Result<bool, String> {
    baton::autostart::is_enabled().map_err(|error| error.to_string())
}

#[cfg(not(target_os = "macos"))]
pub fn autostart_set(enabled: bool) -> Result<(), String> {
    baton::autostart::apply(enabled).map_err(|error| error.to_string())
}

/// 旧名（win-dev）の自動起動登録を消す。起動時に 1 回だけ呼ぶ。
///
/// macOS は AppleScript を使わず plist を直接消す（許可ダイアログを出さない）。
/// いまの名前（Baton）の plist は消さない（0.6.x と共通の登録）。
pub fn cleanup_autostart_legacy() {
    #[cfg(target_os = "macos")]
    {
        let Ok(dir) = launch_agent_dir() else {
            return;
        };
        let path = dir.join(format!("{}.plist", baton::autostart::legacy_app_name()));
        if path.exists() {
            match std::fs::remove_file(&path) {
                Ok(()) => eprintln!("baton: removed the legacy LaunchAgent {}", path.display()),
                Err(error) => eprintln!("baton: cannot remove {}: {error}", path.display()),
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        baton::autostart::cleanup_legacy();
    }
}

/// LaunchAgent の plist（auto-launch の LaunchAgent 出力と同じ形）。
/// macOS 以外でもテストできるよう cfg を付けない。
pub fn launch_agent_plist(label: &str, program: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
           <key>Label</key>\n  <string>{label}</string>\n\
           <key>ProgramArguments</key>\n  <array><string>{program}</string></array>\n\
           <key>RunAtLoad</key>\n  <true/>\n\
         </dict>\n\
         </plist>\n"
    )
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

    // 透明なウインドウの外周に残る 1px の DWM 枠を消す（Windows 11）。
    // Windows 10 では属性が無いので失敗するだけで、他に影響しない。
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
    let border = DWMWA_COLOR_NONE;
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&border) as u32,
        )
    };
    if result != 0 {
        eprintln!("baton: cannot remove the DWM border colour: HRESULT {result}");
    }
}

#[cfg(not(windows))]
pub fn unify_window_corners(_frame: &eframe::Frame) {}

/* ---------------- 窓の実形状（角丸 region） ---------------- */

/// 描画の角丸（`theme::RADIUS_PANEL`）を物理ピクセルの半径へ換算する。
///
/// egui の角丸は**論理座標**なので、OS の窓の形（物理ピクセル）に合わせるときは
/// DPI を掛ける。半径の定義は `theme::RADIUS_PANEL` の 1 か所だけ。
pub fn corner_radius_px(pixels_per_point: f32) -> i32 {
    (theme::RADIUS_PANEL as f32 * pixels_per_point)
        .round()
        .max(1.0) as i32
}

/// 窓の実形状（角丸 region）の寸法。最大化のときは `None`（領域を外す）。
///
/// 描画の弧と OS の窓の形を同じ半径・同じ位置にするため、寸法はここで決める。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionPlan {
    pub width: i32,
    pub height: i32,
    pub radius: i32,
}

pub fn region_plan(
    width: i32,
    height: i32,
    pixels_per_point: f32,
    maximized: bool,
) -> Option<RegionPlan> {
    if maximized || width <= 0 || height <= 0 {
        return None;
    }
    Some(RegionPlan {
        width,
        height,
        radius: corner_radius_px(pixels_per_point),
    })
}

/// 窓の実形状を、描画の弧と同じ半径の角丸矩形にする。
///
/// v0.7.4 はパネルをクライアント全面に描いたが、窓の実形状は矩形のままだった
/// （角丸の外側は透明なだけで、窓としては四角）。`SetWindowRgn` で
/// `theme::RADIUS_PANEL` × DPI の角丸に切って、見えている形と実形状を一致させる。
/// 最大化のときは領域を外す（画面の端で欠けないように）。
/// サイズ・DPI・最大化が変わったときだけ設定し直す。
#[cfg(windows)]
pub fn apply_window_region(frame: &eframe::Frame, ctx: &egui::Context) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsZoomed};

    /// 最後に設定した (幅, 高さ, 半径, 最大化)。
    static LAST: std::sync::Mutex<Option<(i32, i32, i32, bool)>> = std::sync::Mutex::new(None);

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as HWND;

    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
        return;
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let maximized = unsafe { IsZoomed(hwnd) } != 0;
    let plan = region_plan(width, height, ctx.pixels_per_point(), maximized);

    let state = (width, height, plan.map_or(-1, |plan| plan.radius), maximized);
    {
        let mut last = LAST.lock().unwrap_or_else(|error| error.into_inner());
        if *last == Some(state) {
            return;
        }
        *last = Some(state);
    }

    let Some(plan) = plan else {
        // 最大化: 領域を外す（画面の端で角が欠けないように）。
        unsafe { SetWindowRgn(hwnd, std::ptr::null_mut(), 1) };
        return;
    };

    let region = unsafe {
        CreateRoundRectRgn(
            0,
            0,
            plan.width + 1,
            plan.height + 1,
            plan.radius * 2,
            plan.radius * 2,
        )
    };
    if region.is_null() {
        eprintln!("baton: cannot create the rounded window region");
        return;
    }
    // 成功すると region は OS の所有になる（消してはいけない）。
    if unsafe { SetWindowRgn(hwnd, region, 1) } == 0 {
        eprintln!("baton: cannot apply the rounded window region");
        unsafe { DeleteObject(region) };
        // 次のフレームでやり直せるように記録を消す。
        *LAST.lock().unwrap_or_else(|error| error.into_inner()) = None;
    }
}

#[cfg(not(windows))]
pub fn apply_window_region(_frame: &eframe::Frame, _ctx: &egui::Context) {}

/// GUI subsystem でも `println!` / `eprintln!` が失敗しないようにする。
///
/// インストーラ・スタートメニュー・自動更新からの起動ではコンソールが無い。
/// そのまま `println!` すると書き込み先が無いので、
/// - 端末（cmd / PowerShell）から起動されたときだけ親のコンソールへ繋ぎ、
/// - コンソールが無いときは NUL に逃がす。
/// **新しいコンソールは作らない**（`AllocConsole` は呼ばない）。
#[cfg(windows)]
pub fn prepare_stdio() {
    use std::io::Write as _;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
        STD_OUTPUT_HANDLE,
    };

    /// 開いたハンドルはプロセスが終わるまで閉じない（閉じると出力先が消える）。
    static OPEN: std::sync::OnceLock<std::sync::Mutex<Vec<std::fs::File>>> =
        std::sync::OnceLock::new();

    fn valid(handle: HANDLE) -> bool {
        !handle.is_null() && handle != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE
    }

    fn open(name: &str) -> Option<std::fs::File> {
        // 書き込み専用で開ければ十分（CONOUT$ は読み書き両方で開く）。
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(name)
            .ok()
            .or_else(|| std::fs::OpenOptions::new().write(true).open(name).ok())
    }

    fn install(id: u32, file: std::fs::File) {
        use std::os::windows::io::AsRawHandle;
        let handle = file.as_raw_handle() as HANDLE;
        unsafe { SetStdHandle(id, handle) };
        let keep = OPEN.get_or_init(|| std::sync::Mutex::new(Vec::new()));
        if let Ok(mut open) = keep.lock() {
            open.push(file);
        }
        // 念のため、Rust 側のバッファを捨てて新しいハンドルを使わせる。
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
    }

    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let err = GetStdHandle(STD_ERROR_HANDLE);
        if !valid(out) && !valid(err) {
            // 端末（cmd / PowerShell）から起動されたときだけ、その親のコンソールを借りる。
            // 新しいコンソールは作らない（AllocConsole は呼ばない）。
            if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
                for id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
                    if let Some(file) = open("CONOUT$") {
                        install(id, file);
                    }
                }
            }
        }
        // それでも無いときは NUL に逃がす（`println!` が失敗して panic しないように）。
        for id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            if !valid(GetStdHandle(id)) {
                if let Some(file) = open("NUL") {
                    install(id, file);
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn prepare_stdio() {}

/// Windows の OS テーマ（ライト/ダーク）。レジストリの AppsUseLightTheme を読む。
/// 1 = ライト、0 = ダーク。読めなければ None（egui の値に任せる）。
#[cfg(windows)]
pub fn system_dark() -> Option<bool> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
            KEY_READ,
        )
        .ok()?;
    let value: u32 = key.get_value("AppsUseLightTheme").ok()?;
    Some(value == 0)
}

#[cfg(not(windows))]
pub fn system_dark() -> Option<bool> {
    None
}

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
    fn the_launch_agent_plist_names_the_program() {
        let xml = launch_agent_plist("Baton", "/Applications/Baton.app/Contents/MacOS/baton-desktop");
        assert!(xml.contains("<string>Baton</string>"));
        assert!(xml.contains("/Applications/Baton.app/Contents/MacOS/baton-desktop"));
        assert!(xml.contains("<key>RunAtLoad</key>"));
        assert!(xml.contains("<true/>"));
        assert!(xml.starts_with("<?xml version=\"1.0\""));
    }

    #[test]
    fn the_launch_agent_path_is_in_the_library_dir() {
        let path = launch_agent_path_in(std::path::Path::new("/Users/x/Library/LaunchAgents"), "Baton");
        assert_eq!(
            path,
            std::path::Path::new("/Users/x/Library/LaunchAgents/Baton.plist")
        );
    }

    #[test]
    fn tray_icon_has_the_expected_size() {
        assert_eq!(tray_icon_rgba().len(), 32 * 32 * 4);
    }
}
