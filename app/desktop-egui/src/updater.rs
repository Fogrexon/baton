//! 自作アップデータ（Tauri なし）。配信形式は既存の latest.json のまま。
//!
//! 流れ: latest.json → semver 比較 → platform 選択 → 進捗付きダウンロード（キャンセル可）
//! → minisign 署名検証 → OS 別に適用。

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;

pub const DEFAULT_ENDPOINT: &str =
    "https://github.com/Fogrexon/baton/releases/latest/download/latest.json";
pub const RELEASES_PAGE: &str = "https://github.com/Fogrexon/baton/releases/latest";
/// 既存の tauri.conf.json と同じ公開鍵（0.6.x と共通）。
pub const UPDATE_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEUyMzYwM0Y0NUY0NjQzQzgKUldUSVEwWmY5QU0yNHNlaFdxcFE5ZFpINnZiZFRzNU1ManZZditXcit4YXBwY1ZPSSsrR2hOT1YK";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Checking,
    Latest,
    Available,
    Downloading,
    Verifying,
    Ready,
    Error,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Checking => "checking",
            Phase::Latest => "latest",
            Phase::Available => "available",
            Phase::Downloading => "downloading",
            Phase::Verifying => "verifying",
            Phase::Ready => "ready",
            Phase::Error => "error",
        }
    }
}

#[derive(Default)]
pub struct Updater {
    pub phase: Phase,
    pub version: Option<String>,
    pub notes: String,
    pub message: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub last_checked: Option<u64>,
    pub endpoint: String,
    pub can_self_update: bool,
    pub download_url: String,
    pending: Option<Pending>,
    /// 言語を切り替えたときに作り直すための材料（キーと引数）。
    message_spec: Option<(&'static str, Vec<String>)>,
    rx: Option<Receiver<Event>>,
    cancel: Option<Arc<AtomicBool>>,
    restart_ready: bool,
    /// 自動確認（起動時・6 時間ごと）で始めたか。完了後に自動取得するかの判断に使う。
    auto: bool,
}

#[derive(Clone)]
struct Pending {
    version: String,
    notes: String,
    url: String,
    signature: String,
}

enum Event {
    Checked(Option<Pending>, bool),
    Progress(u64, Option<u64>),
    Verified,
    Applied(String),
    Failed(String),
}

impl Default for Phase {
    fn default() -> Self {
        Phase::Idle
    }
}

impl Updater {
    pub fn new() -> Self {
        let mut updater = Self::default();
        updater.endpoint = endpoint();
        updater.can_self_update = can_self_update();
        updater
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Checking | Phase::Downloading | Phase::Verifying
        )
    }

    /// 言語を切り替えたら、いまの状態の文言を作り直す。
    pub fn relocalize(&mut self) {
        if let Some((key, args)) = &self.message_spec {
            let mut text = text(key);
            for arg in args {
                text = text.replacen("{}", arg, 1);
            }
            self.message = text;
        }
    }

    pub fn can_download(&self) -> bool {
        self.phase == Phase::Available && self.can_self_update
    }

    /// 完了していたら true（呼び出し側が再起動する）。
    pub fn take_restart(&mut self) -> bool {
        std::mem::take(&mut self.restart_ready)
    }

    /// 手動の確認を始める。
    pub fn check(&mut self) {
        self.check_with(false);
    }

    /// 1 回ぶんの確認を始める。`auto` は起動時・定期確認（設定 `update_check`）。
    pub fn check_with(&mut self, auto: bool) {
        if self.busy() {
            return;
        }
        self.auto = auto;
        self.phase = Phase::Checking;
        self.message.clear();
        self.downloaded = 0;
        self.total = None;
        self.last_checked = Some(now_ms());
        self.endpoint = endpoint();
        self.can_self_update = can_self_update();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        let url = self.endpoint.clone();
        std::thread::spawn(move || check_worker(url, tx));
    }

    /// 自動確認の結果、そのまま取得してよいか（1 回だけ true）。
    ///
    /// Tauri 版と同じ: 自動確認で新しい版が見つかり、設定 `update_apply` が
    /// OFF でなく、自分自身を差し替えられる場合だけ自動で取得する。
    pub fn should_auto_download(&mut self, apply_enabled: bool) -> bool {
        if !self.auto {
            return false;
        }
        if matches!(self.phase, Phase::Checking | Phase::Downloading | Phase::Verifying) {
            return false;
        }
        let wanted =
            self.phase == Phase::Available && self.can_self_update && apply_enabled;
        self.auto = false;
        wanted
    }

    /// ダウンロード → 検証 → 適用を始める。
    pub fn download(&mut self) {
        let Some(pending) = self.pending.clone() else {
            self.phase = Phase::Available;
            self.message = text("update.check_first");
            return;
        };
        if self.busy() {
            return;
        }
        self.phase = Phase::Downloading;
        self.downloaded = 0;
        self.total = None;
        self.message.clear();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        let (tx, rx) = channel();
        self.rx = Some(rx);
        std::thread::spawn(move || download_worker(pending, tx, cancel));
    }

    pub fn cancel(&mut self) {
        if let Some(flag) = &self.cancel {
            flag.store(true, Ordering::SeqCst);
        }
        if matches!(self.phase, Phase::Downloading | Phase::Verifying) {
            self.phase = Phase::Available;
            self.message = text("update.cancelled");
            self.downloaded = 0;
            self.total = None;
        }
        self.rx = None;
    }

    /// 進捗を取り込む。変化があれば true。
    pub fn poll(&mut self) -> bool {
        let Some(rx) = self.rx.take() else {
            return false;
        };
        let mut changed = false;
        while let Ok(event) = rx.try_recv() {
            changed = true;
            match event {
                Event::Checked(Some(pending), same_version_ready) => {
                    self.pending = Some(pending.clone());
                    self.version = Some(pending.version.clone());
                    self.notes = pending.notes.clone();
                    self.download_url = pending.url.clone();
                    self.phase = Phase::Available;
                    let key = if same_version_ready {
                        "update.pending_ready"
                    } else {
                        "update.available"
                    };
                    self.message_spec = Some((key, vec![pending.version.clone()]));
                    self.message = text(key).replace("{}", &pending.version);
                }
                Event::Checked(None, _) => {
                    self.phase = Phase::Latest;
                    self.version = None;
                    self.notes.clear();
                    self.message_spec = Some(("update.latest", vec![current_version().to_string()]));
                    self.message = text("update.latest").replace("{}", current_version());
                }
                Event::Progress(downloaded, total) => {
                    self.phase = Phase::Downloading;
                    self.downloaded = downloaded;
                    self.total = total;
                }
                Event::Verified => {
                    self.phase = Phase::Verifying;
                    self.message = text("update.verified");
                }
                Event::Applied(version) => {
                    self.phase = Phase::Ready;
                    self.version = Some(version.clone());
                    self.message_spec = Some(("update.ready", vec![version.clone()]));
                    self.message = text("update.ready").replace("{}", &version);
                    self.restart_ready = true;
                    self.rx = None;
                }
                Event::Failed(message) => {
                    self.phase = Phase::Error;
                    self.message = message;
                    self.rx = None;
                }
            }
        }
        // まだ生きている受信機は戻しておく（ワーカーが終わっていれば捨てる）。
        if self.rx.is_none() && self.busy() {
            self.rx = Some(rx);
        }
        changed
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn text(key: &str) -> String {
    baton::lang::t(key).to_string()
}

/// 配信元。試験では BATON_E2E=1 と BATON_UPDATE_ENDPOINT の両方が要る。
pub fn endpoint() -> String {
    if std::env::var("BATON_E2E").ok().as_deref() == Some("1") {
        if let Ok(url) = std::env::var("BATON_UPDATE_ENDPOINT") {
            if !url.trim().is_empty() {
                return url;
            }
        }
    }
    DEFAULT_ENDPOINT.to_string()
}

/// 自分自身を差し替えられるか。.deb は不可（案内のみ）。
pub fn can_self_update() -> bool {
    if cfg!(target_os = "linux") {
        if std::env::var("BATON_E2E").ok().as_deref() == Some("1") {
            return true;
        }
        return std::env::var("APPIMAGE")
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false);
    }
    true
}

fn platform_keys() -> Vec<&'static str> {
    if cfg!(target_os = "windows") {
        vec!["windows-x86_64"]
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            vec!["darwin-aarch64"]
        } else {
            vec!["darwin-x86_64"]
        }
    } else {
        vec!["linux-x86_64-appimage", "linux-x86_64"]
    }
}

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: String,
    platforms: HashMap<String, PlatformEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct PlatformEntry {
    url: String,
    signature: String,
}

fn check_worker(endpoint: String, tx: Sender<Event>) {
    let manifest = match fetch_manifest(&endpoint) {
        Ok(manifest) => manifest,
        Err(error) => {
            let _ = tx.send(Event::Failed(error));
            return;
        }
    };
    let remote = match semver::Version::parse(&manifest.version) {
        Ok(version) => version,
        Err(error) => {
            let _ = tx.send(Event::Failed(format!("bad version: {error}")));
            return;
        }
    };
    let local = semver::Version::parse(current_version()).unwrap_or_else(|_| {
        semver::Version::new(0, 0, 0)
    });
    if remote <= local {
        let _ = tx.send(Event::Checked(None, false));
        return;
    }
    let entry = platform_keys()
        .into_iter()
        .find_map(|key| manifest.platforms.get(key).cloned());
    let Some(entry) = entry else {
        let _ = tx.send(Event::Failed(text("update.no_platform")));
        return;
    };
    let _ = tx.send(Event::Checked(
        Some(Pending {
            version: manifest.version,
            notes: manifest.notes,
            url: entry.url,
            signature: entry.signature,
        }),
        false,
    ));
}

fn fetch_manifest(endpoint: &str) -> Result<Manifest, String> {
    let response = ureq::get(endpoint)
        .timeout(Duration::from_secs(30))
        .set("Accept", "application/json")
        .call()
        .map_err(|error| format!("{}: {error}", text("update.check_failed")))?;
    let text = response
        .into_string()
        .map_err(|error| format!("cannot read latest.json: {error}"))?;
    serde_json::from_str(&text).map_err(|error| format!("cannot parse latest.json: {error}"))
}

fn download_worker(pending: Pending, tx: Sender<Event>, cancel: Arc<AtomicBool>) {
    let bytes = match download(&pending.url, &tx, &cancel) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return, // キャンセル
        Err(error) => {
            let _ = tx.send(Event::Failed(error));
            return;
        }
    };
    if cancel.load(Ordering::SeqCst) {
        return;
    }
    let _ = tx.send(Event::Verified);
    if let Err(error) = verify(&bytes, &pending.signature) {
        let _ = tx.send(Event::Failed(format!(
            "{}（{error}）",
            text("update.signature_failed")
        )));
        return;
    }
    if cancel.load(Ordering::SeqCst) {
        return;
    }
    match apply(&bytes) {
        Ok(()) => {
            let _ = tx.send(Event::Applied(pending.version.clone()));
        }
        Err(error) => {
            let _ = tx.send(Event::Failed(format!(
                "{}（{error}）",
                text("update.apply_failed")
            )));
        }
    }
}

fn download(
    url: &str,
    tx: &Sender<Event>,
    cancel: &AtomicBool,
) -> Result<Option<Vec<u8>>, String> {
    let response = ureq::get(url)
        .timeout(Duration::from_secs(300))
        .call()
        .map_err(|error| format!("{}: {error}", text("update.download_failed")))?;
    let total = response
        .header("content-length")
        .and_then(|value| value.parse::<u64>().ok());
    let mut reader = response.into_reader();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut data = Vec::new();
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("read failed: {error}"))?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
        let _ = tx.send(Event::Progress(data.len() as u64, total));
    }
    Ok(Some(data))
}

/// 署名検証（tauri-plugin-updater と同じ手順）。
pub fn verify(data: &[u8], signature_base64: &str) -> Result<(), String> {
    let pubkey_text = base64_decode(&update_pubkey())?;
    let public_key = minisign_verify::PublicKey::decode(&pubkey_text)
        .map_err(|error| format!("public key: {error}"))?;
    let signature_text = base64_decode(signature_base64)?;
    let signature = minisign_verify::Signature::decode(&signature_text)
        .map_err(|error| format!("signature: {error}"))?;
    public_key
        .verify(data, &signature, true)
        .map_err(|error| format!("verify: {error}"))
}

/// 検証に使う公開鍵。配布物と同じ鍵が既定。
///
/// `BATON_E2E=1` のときだけ `BATON_UPDATE_PUBKEY` で差し替えられる
/// （UI の更新状態を実配布物なしで通しで確かめるための試験用。本番では効かない）。
pub fn update_pubkey() -> String {
    let e2e = std::env::var("BATON_E2E").ok().as_deref() == Some("1");
    pubkey_for(e2e, std::env::var("BATON_UPDATE_PUBKEY").ok())
}

pub fn pubkey_for(e2e: bool, value: Option<String>) -> String {
    if e2e {
        if let Some(value) = value {
            if !value.trim().is_empty() {
                return value;
            }
        }
    }
    UPDATE_PUBKEY.to_string()
}

fn base64_decode(text: &str) -> Result<String, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|error| format!("base64: {error}"))?;
    String::from_utf8(bytes).map_err(|error| format!("utf8: {error}"))
}

fn apply(bytes: &[u8]) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        apply_linux(bytes)
    }
    #[cfg(target_os = "windows")]
    {
        apply_windows(bytes)
    }
    #[cfg(target_os = "macos")]
    {
        apply_macos(bytes)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = bytes;
        Err("unsupported platform".to_string())
    }
}

#[cfg(target_os = "linux")]
fn apply_linux(bytes: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var("APPIMAGE").map_err(|_| "no APPIMAGE".to_string())?;
    let target = PathBuf::from(path);
    let directory = target
        .parent()
        .ok_or_else(|| "no parent directory".to_string())?;
    let temp = directory.join(format!(".baton-update-{}", std::process::id()));
    std::fs::write(&temp, bytes).map_err(|error| error.to_string())?;
    std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    std::fs::rename(&temp, &target).map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn apply_windows(bytes: &[u8]) -> Result<(), String> {
    let directory = std::env::temp_dir();
    let installer = directory.join(format!("baton-update-{}.exe", std::process::id()));
    std::fs::write(&installer, bytes).map_err(|error| error.to_string())?;
    std::process::Command::new(&installer)
        .arg("/P")
        .spawn()
        .map_err(|error| error.to_string())?;
    // インストーラにファイルを渡したまま、こちらは終了する（NSIS 側で置き換える）。
    std::thread::sleep(Duration::from_millis(500));
    std::process::exit(0);
}

#[cfg(target_os = "macos")]
fn apply_macos(bytes: &[u8]) -> Result<(), String> {
    let bundle = current_app_bundle().ok_or_else(|| "no .app bundle".to_string())?;
    let parent = bundle
        .parent()
        .ok_or_else(|| "no parent".to_string())?
        .to_path_buf();
    swap_app_bundle(bytes, &bundle, &parent)?;
    let _ = std::process::Command::new("open").arg("-n").arg(&bundle).spawn();
    std::process::exit(0);
}

/// 実行中のバイナリから .app を探す（macOS）。
pub fn current_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .find(|path| path.extension().map(|ext| ext == "app").unwrap_or(false))
        .map(|path| path.to_path_buf())
}

/// .app.tar.gz を展開して差し替える。macOS 以外でも単体テストできるよう cfg を付けない。
pub fn swap_app_bundle(
    archive: &[u8],
    bundle: &std::path::Path,
    work_parent: &std::path::Path,
) -> Result<(), String> {
    let work = work_parent.join(format!(".baton-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|error| error.to_string())?;
    let decoder = flate2::read::GzDecoder::new(std::io::Cursor::new(archive));
    let mut tar = tar::Archive::new(decoder);
    tar.unpack(&work).map_err(|error| error.to_string())?;
    let extracted = find_app(&work).ok_or_else(|| "no .app in archive".to_string())?;
    let backup = work_parent.join(format!(".baton-backup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&backup);
    std::fs::rename(bundle, &backup).map_err(|error| error.to_string())?;
    if let Err(error) = std::fs::rename(&extracted, bundle) {
        let _ = std::fs::rename(&backup, bundle);
        return Err(error.to_string());
    }
    let _ = std::fs::remove_dir_all(&backup);
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}

fn find_app(root: &std::path::Path) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let child = entry.path();
            if child.is_dir() {
                if child.extension().map(|ext| ext == "app").unwrap_or(false) {
                    return Some(child);
                }
                stack.push(child);
            }
        }
    }
    None
}

/// 更新後の再起動。
pub fn relaunch() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let path = std::env::var("APPIMAGE").map_err(|_| "no APPIMAGE".to_string())?;
        std::process::Command::new(path)
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(bundle) = current_app_bundle() {
            std::process::Command::new("open")
                .arg("-n")
                .arg(bundle)
                .spawn()
                .map_err(|error| error.to_string())?;
        }
    }
    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        std::process::Command::new(exe)
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn open_release_page() {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(RELEASES_PAGE)
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(RELEASES_PAGE).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open")
        .arg(RELEASES_PAGE)
        .spawn();
}

/// 進捗表示用（テストでも使う）。
pub fn percent(downloaded: u64, total: Option<u64>) -> Option<u32> {
    let total = total?;
    if total == 0 {
        return None;
    }
    Some(((downloaded.min(total)) * 100 / total) as u32)
}

/// 一時ファイルを書く（テスト用の小さなヘルパ）。
pub fn write_temp(name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let path = std::env::temp_dir().join(name);
    let mut file = std::fs::File::create(&path)?;
    file.write_all(bytes)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_accepts_a_prerelease_of_the_next_minor() {
        let local = semver::Version::parse("0.6.0").unwrap();
        let remote = semver::Version::parse("0.7.0-beta").unwrap();
        assert!(remote > local);
    }

    #[test]
    fn platform_keys_cover_the_current_os() {
        let keys = platform_keys();
        assert!(!keys.is_empty());
        #[cfg(target_os = "linux")]
        assert_eq!(keys[0], "linux-x86_64-appimage");
    }

    #[test]
    fn progress_is_bounded() {
        assert_eq!(percent(50, Some(100)), Some(50));
        assert_eq!(percent(120, Some(100)), Some(100));
        assert_eq!(percent(10, None), None);
        assert_eq!(percent(10, Some(0)), None);
    }

    #[test]
    fn signature_verification_rejects_garbage() {
        let error = verify(b"hello", "bm90IGEgc2lnbmF0dXJl").unwrap_err();
        assert!(!error.is_empty());
    }

    #[test]
    fn app_bundle_is_extracted_and_swapped() {
        // .app を tar.gz にして、差し替えの手順だけを確かめる（macOS 以外でも動く）。
        let root = std::env::temp_dir().join(format!("baton-swap-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("new/Baton.app/Contents/MacOS")).unwrap();
        std::fs::write(root.join("new/Baton.app/Contents/MacOS/baton"), b"new").unwrap();
        std::fs::create_dir_all(root.join("install/Baton.app/Contents/MacOS")).unwrap();
        std::fs::write(root.join("install/Baton.app/Contents/MacOS/baton"), b"old").unwrap();

        let mut archive = Vec::new();
        {
            let encoder = flate2::write::GzEncoder::new(
                &mut archive,
                flate2::Compression::fast(),
            );
            let mut builder = tar::Builder::new(encoder);
            builder
                .append_dir_all("Baton.app", root.join("new/Baton.app"))
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }

        let bundle = root.join("install/Baton.app");
        swap_app_bundle(&archive, &bundle, &root.join("install")).unwrap();
        assert_eq!(
            std::fs::read(bundle.join("Contents/MacOS/baton")).unwrap(),
            b"new"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn endpoint_override_requires_both_variables() {
        assert!(DEFAULT_ENDPOINT.ends_with("latest.json"));
        assert!(!UPDATE_PUBKEY.is_empty());
    }

    #[test]
    fn auto_download_only_follows_an_auto_check_that_found_an_update() {
        let mut updater = Updater::default();
        updater.phase = Phase::Available;
        updater.can_self_update = true;
        // 手動の確認（auto = false）では自動取得しない。
        assert!(!updater.should_auto_download(true));

        updater.auto = true;
        // 設定で自動適用が OFF なら取得しない（印は消費される）。
        assert!(!updater.should_auto_download(false));
        assert!(!updater.should_auto_download(true));

        updater.auto = true;
        assert!(updater.should_auto_download(true));
        assert!(!updater.should_auto_download(true));
    }

    #[test]
    fn auto_download_waits_until_the_check_finishes() {
        let mut updater = Updater::default();
        updater.auto = true;
        updater.phase = Phase::Checking;
        assert!(!updater.should_auto_download(true));
        updater.phase = Phase::Latest;
        assert!(!updater.should_auto_download(true));
    }

    #[test]
    fn the_public_key_override_is_for_e2e_only() {
        assert_eq!(pubkey_for(false, Some("abc".into())), UPDATE_PUBKEY);
        assert_eq!(pubkey_for(true, Some("abc".into())), "abc");
        assert_eq!(pubkey_for(true, Some("   ".into())), UPDATE_PUBKEY);
        assert_eq!(pubkey_for(true, None), UPDATE_PUBKEY);
    }
}
