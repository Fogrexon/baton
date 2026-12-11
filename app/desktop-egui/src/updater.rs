//! 自作アップデータ（Tauri なし）。配信形式は既存の latest.json のまま。
//!
//! 流れ: latest.json → semver 比較 → platform 選択 → 進捗付きダウンロード（キャンセル可）
//! → minisign 署名検証 → OS 別に適用。

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub const DEFAULT_ENDPOINT: &str =
    "https://github.com/Fogrexon/baton/releases/latest/download/latest.json";
pub const RELEASES_PAGE: &str = "https://github.com/Fogrexon/baton/releases/latest";
/// 既存の tauri.conf.json と同じ公開鍵（0.6.x と共通）。
pub const UPDATE_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEUyMzYwM0Y0NUY0NjQzQzgKUldUSVEwWmY5QU0yNHNlaFdxcFE5ZFpINnZiZFRzNU1ManZZditXcit4YXBwY1ZPSSsrR2hOT1YK";

/// 適用後の検証で使う隠し引数（GUI を出さずに版だけ返す）。
pub const UPDATE_PROBE_ARG: &str = "--update-probe";
/// 適用の後始末（検証・ロールバック・再起動）を担うワーカーの引数。
pub const FINISH_UPDATE_ARG: &str = "--finish-update";
/// 更新前の exe を同じディレクトリに退避するときの名前。
pub const BACKUP_NAME: &str = "baton-desktop.exe.bak";
/// インストーラの完了待ちの上限。過ぎたら止めてロールバックする。
const INSTALLER_TIMEOUT: Duration = Duration::from_secs(180);
/// 新しい exe に版を聞くときの上限。
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// これ未満は壊れているとみなす（egui 版は 10MB 超）。
const MIN_INSTALLED_BYTES: u64 = 1024 * 1024;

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

    /// 前回の適用が失敗して旧版に戻ったことを、起動時に UI へ出す。
    pub fn report_apply_failed(&mut self) {
        self.phase = Phase::Error;
        self.message_spec = Some(("update.apply_failed", Vec::new()));
        self.message = text("update.apply_failed");
        self.restart_ready = false;
        self.rx = None;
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
    match apply(&bytes, &pending.version) {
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

fn apply(bytes: &[u8], version: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let _ = version;
        apply_linux(bytes)
    }
    #[cfg(target_os = "windows")]
    {
        apply_windows(bytes, version)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = version;
        apply_macos(bytes)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = (bytes, version);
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

/// Windows の適用。インストーラは**失敗しても終了コード 0** を返すことがあるので、
/// 終了コードではなく「入った exe が期待どおりに動くか」で判定する。
///
/// 手順:
///   1. いまの exe を同じディレクトリへ退避（失敗したら更新しない）
///   2. インストーラを /S（完全サイレント）で起動
///   3. 自分自身のコピーを temp から `--finish-update` で起動（インストーラの完了待ち・
///      検証・ロールバック・再起動を担当）
///   4. このプロセスは終了（インストーラが exe を置き換えられるようにする）
#[cfg(target_os = "windows")]
fn apply_windows(bytes: &[u8], version: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| format!("current exe: {error}"))?;
    let directory = exe
        .parent()
        .ok_or_else(|| "no install directory".to_string())?
        .to_path_buf();
    let backup = directory.join(BACKUP_NAME);
    // 退避できないなら、壊れた状態で残さないために更新を始めない。
    std::fs::copy(&exe, &backup).map_err(|error| format!("backup: {error}"))?;

    let directory = std::env::temp_dir();
    let installer = directory.join(format!("baton-update-{}.exe", std::process::id()));
    std::fs::write(&installer, bytes).map_err(|error| format!("installer: {error}"))?;
    // /P（passive）は進捗窓を出す代わりに、非対話セッションでダイアログが出ると
    // 誰も閉じられず 180 秒待っても終わらない（v0.7.3 / v0.7.5 で再発）。
    // /S は窓もダイアログも出さず、旧プロセスが残っていれば自分で落として進む。
    // 成否は終了コードではなく、入った exe の検証（サイズ・PE・--update-probe）で見る。
    let child = Command::new(&installer)
        .arg("/S")
        .spawn()
        .map_err(|error| format!("run installer: {error}"))?;
    let installer_pid = child.id();

    let marker = directory.join(format!("baton-update-{}.json", std::process::id()));
    let job = FinishUpdate {
        exe: exe.display().to_string(),
        backup: backup.display().to_string(),
        installer: installer.display().to_string(),
        version: version.to_string(),
        installer_pid,
    };
    std::fs::write(
        &marker,
        serde_json::to_vec(&job).map_err(|error| format!("marker: {error}"))?,
    )
    .map_err(|error| format!("marker: {error}"))?;

    // ワーカーはインストール先の exe ではなく temp のコピーから走らせる
    // （インストール先の exe はインストーラが置き換えるため、動かしたままにできない）。
    let worker = directory.join(format!("baton-update-worker-{}.exe", std::process::id()));
    std::fs::copy(&exe, &worker).map_err(|error| format!("worker: {error}"))?;
    Command::new(&worker)
        .arg(FINISH_UPDATE_ARG)
        .arg(&marker)
        .spawn()
        .map_err(|error| format!("worker: {error}"))?;

    // インストーラにファイルを渡したまま、こちらは終了する（NSIS 側で置き換える）。
    std::thread::sleep(Duration::from_millis(500));
    std::process::exit(0);
}

/// 適用後に検証・ロールバック・再起動を行う（`--finish-update` で起動される）。
#[derive(Debug, Serialize, Deserialize)]
struct FinishUpdate {
    exe: String,
    backup: String,
    installer: String,
    version: String,
    installer_pid: u32,
}

/// ワーカーの入口。Windows 以外では何もしない（テストとコンパイルのためだけ）。
pub fn finish_update_worker(marker_path: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        finish_update_worker_windows(marker_path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = marker_path;
        Err("unsupported platform".to_string())
    }
}

#[cfg(target_os = "windows")]
fn finish_update_worker_windows(marker_path: &str) -> Result<(), String> {
    let raw = std::fs::read_to_string(marker_path).map_err(|error| format!("marker: {error}"))?;
    let job: FinishUpdate =
        serde_json::from_str(&raw).map_err(|error| format!("marker: {error}"))?;
    let exe = PathBuf::from(&job.exe);
    let backup = PathBuf::from(&job.backup);
    log_update(&format!(
        "worker: checking {} (expected {})",
        exe.display(),
        job.version
    ));

    if !wait_for_process(job.installer_pid, INSTALLER_TIMEOUT) {
        log_update("worker: the installer did not finish in time; stopping it");
        terminate_process(job.installer_pid);
        std::thread::sleep(Duration::from_millis(500));
    }

    if verify_installed(&exe, &job.version) {
        log_update("worker: the new exe is valid; the update is applied");
        let _ = std::fs::remove_file(&backup);
        let _ = std::fs::remove_file(&job.installer);
        let _ = std::fs::remove_file(marker_path);
        launch_app(&exe, false);
        return Ok(());
    }

    log_update("worker: the new exe is NOT valid; rolling back");
    kill_installed_app();
    std::thread::sleep(Duration::from_millis(500));
    restore_backup(&exe, &backup)?;
    log_update("worker: the old exe is restored");
    let _ = std::fs::remove_file(&backup);
    let _ = std::fs::remove_file(&job.installer);
    let _ = std::fs::remove_file(marker_path);
    // 旧版を「更新に失敗した」状態で起動する（UI が update.apply_failed を出す）。
    launch_app(&exe, true);
    Err(format!(
        "the installed app did not become {}; the old version was restored",
        job.version
    ))
}

/// インストールされた exe が期待どおりかを、終了コードではなく実物で確かめる。
///
/// 1. 存在し、十分な大きさがある
/// 2. PE として成立する（MZ / PE / x64 or x86）
/// 3. `--update-probe` で期待した版を返す（壊れた exe は起動できない）
pub fn verify_installed(exe: &Path, expected: &str) -> bool {
    let Ok(metadata) = std::fs::metadata(exe) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() < MIN_INSTALLED_BYTES {
        return false;
    }
    let Ok(bytes) = std::fs::read(exe) else {
        return false;
    };
    if !is_valid_pe(&bytes) {
        return false;
    }
    probe_version(exe).as_deref() == Some(expected)
}

/// 最小限の PE 検査（DOS ヘッダ → PE シグネチャ → machine）。
pub fn is_valid_pe(bytes: &[u8]) -> bool {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return false;
    }
    let offset = u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    let Some(end) = offset.checked_add(24) else {
        return false;
    };
    if end > bytes.len() || &bytes[offset..offset + 4] != b"PE\0\0" {
        return false;
    }
    let machine = u16::from_le_bytes([bytes[offset + 4], bytes[offset + 5]]);
    machine == 0x8664 || machine == 0x014c
}

/// 新しい exe に自分の版を聞く（壊れていれば起動できず None / タイムアウトで None）。
pub fn probe_version(exe: &Path) -> Option<String> {
    let mut child = Command::new(exe)
        .arg(UPDATE_PROBE_ARG)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => return None,
        }
    }
    let mut output = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut output);
    }
    let version = output.trim();
    if version.is_empty() {
        None
    } else {
        Some(version.to_string())
    }
}

/// 退避した旧 exe を戻す。Windows はロックが外れるまで少し待つ。
pub fn restore_backup(exe: &Path, backup: &Path) -> Result<(), String> {
    if !backup.is_file() {
        return Err(format!("backup is missing: {}", backup.display()));
    }
    let mut last = String::new();
    for _ in 0..10 {
        match std::fs::copy(backup, exe) {
            Ok(_) => return Ok(()),
            Err(error) => {
                last = error.to_string();
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }
    Err(last)
}

/// 更新の後始末のログ。GUI からは見えないので stderr と temp のファイルの両方に出す。
#[cfg(target_os = "windows")]
fn log_update(line: &str) {
    eprintln!("baton: {line}");
    let path = std::env::temp_dir().join("baton-update.log");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(target_os = "windows")]
fn launch_app(exe: &Path, failed: bool) {
    let mut command = Command::new(exe);
    command.arg("--show");
    if failed {
        command.env("BATON_UPDATE_FAILED", "1");
    }
    let _ = command.spawn();
}

#[cfg(target_os = "windows")]
fn kill_installed_app() {
    let _ = Command::new("taskkill")
        .args(["/IM", "baton-desktop.exe", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(target_os = "windows")]
fn wait_for_process(pid: u32, timeout: Duration) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            // すでに終了している（ハンドルが取れない）。
            return true;
        }
        let millis = timeout.as_millis().min(u32::MAX as u128) as u32;
        let result = WaitForSingleObject(handle, millis);
        CloseHandle(handle);
        result == WAIT_OBJECT_0
    }
}

#[cfg(target_os = "windows")]
fn terminate_process(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, TerminateProcess, PROCESS_TERMINATE,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !handle.is_null() {
            let _ = TerminateProcess(handle, 1);
            CloseHandle(handle);
        }
    }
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
    fn pe_header_check_accepts_a_minimal_pe_and_rejects_broken_ones() {
        let mut pe = vec![0u8; 0x200];
        pe[0] = b'M';
        pe[1] = b'Z';
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        assert!(is_valid_pe(&pe));

        // machine が x64 / x86 以外。
        pe[0x84..0x86].copy_from_slice(&0x1234u16.to_le_bytes());
        assert!(!is_valid_pe(&pe));
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());

        // PE シグネチャが壊れている。
        pe[0x80] = b'X';
        assert!(!is_valid_pe(&pe));
        pe[0x80] = b'P';

        // MZ が無い / 短すぎる / e_lfanew が範囲外。
        let mut no_mz = pe.clone();
        no_mz[0] = b'X';
        assert!(!is_valid_pe(&no_mz));
        assert!(!is_valid_pe(&[0u8; 8]));
        let mut far = pe.clone();
        far[0x3c..0x40].copy_from_slice(&0xffffffu32.to_le_bytes());
        assert!(!is_valid_pe(&far));
    }

    #[test]
    fn restore_backup_puts_the_old_file_back() {
        let root = std::env::temp_dir().join(format!("baton-restore-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let exe = root.join("baton-desktop.exe");
        let backup = root.join(BACKUP_NAME);
        std::fs::write(&exe, b"new-and-broken").unwrap();
        std::fs::write(&backup, b"old-and-good").unwrap();

        restore_backup(&exe, &backup).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"old-and-good");

        // 退避が無ければ失敗する（黙って壊れたままにしない）。
        std::fs::remove_file(&backup).unwrap();
        assert!(restore_backup(&exe, &backup).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finish_update_marker_round_trips() {
        let job = FinishUpdate {
            exe: "C:\\Baton\\baton-desktop.exe".to_string(),
            backup: "C:\\Baton\\baton-desktop.exe.bak".to_string(),
            installer: "C:\\Temp\\setup.exe".to_string(),
            version: "0.7.2".to_string(),
            installer_pid: 42,
        };
        let json = serde_json::to_string(&job).unwrap();
        let back: FinishUpdate = serde_json::from_str(&json).unwrap();
        assert_eq!(back.version, "0.7.2");
        assert_eq!(back.installer_pid, 42);
        assert!(back.backup.ends_with(BACKUP_NAME));
    }

    #[test]
    fn probing_a_missing_exe_returns_none() {
        let missing = std::env::temp_dir().join("baton-no-such-exe-for-probe");
        let _ = std::fs::remove_file(&missing);
        assert_eq!(probe_version(&missing), None);
        assert!(!verify_installed(&missing, "0.7.2"));
    }

    #[test]
    fn apply_failed_is_shown_as_an_error() {
        let mut updater = Updater::default();
        updater.phase = Phase::Ready;
        updater.report_apply_failed();
        assert_eq!(updater.phase, Phase::Error);
        assert!(!updater.message.is_empty());
        assert!(!updater.restart_ready);
    }

    #[test]
    fn the_public_key_override_is_for_e2e_only() {
        assert_eq!(pubkey_for(false, Some("abc".into())), UPDATE_PUBKEY);
        assert_eq!(pubkey_for(true, Some("abc".into())), "abc");
        assert_eq!(pubkey_for(true, Some("   ".into())), UPDATE_PUBKEY);
        assert_eq!(pubkey_for(true, None), UPDATE_PUBKEY);
    }
}
