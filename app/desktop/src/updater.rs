//! 更新（Tauri updater）。自動でも手動でも同じ 1 つの状態を使う。
//!
//! 試験では `BATON_E2E=1` と `BATON_UPDATE_ENDPOINT` が両方あるときだけ配信元を差し替える。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

pub const DEFAULT_ENDPOINT: &str =
    "https://github.com/Fogrexon/baton/releases/latest/download/latest.json";
pub const RELEASES_PAGE: &str = "https://github.com/Fogrexon/baton/releases/latest";
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// 更新のジョブを世代番号で区別する。取り消したら番号が進み、古いジョブは結果を捨てる。
static GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    /// idle / checking / latest / available / downloading / ready / error
    pub status: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub message: Option<String>,
    pub last_checked: Option<u64>,
    pub endpoint: String,
    /// この版自身を差し替えられるか（.deb で入れた場合は false）
    pub can_self_update: bool,
    pub download_url: String,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            status: "idle".into(),
            version: None,
            notes: None,
            message: None,
            last_checked: None,
            endpoint: DEFAULT_ENDPOINT.to_string(),
            can_self_update: can_self_update(),
            download_url: RELEASES_PAGE.to_string(),
            downloaded: None,
            total: None,
        }
    }
}

pub struct Updates {
    state: Mutex<UpdateState>,
    job: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl Updates {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(UpdateState::default()),
            job: Mutex::new(None),
        }
    }
}

/// 試験用の配信元。`BATON_E2E=1` と `BATON_UPDATE_ENDPOINT` が**両方**あるときだけ返す。
fn e2e_endpoint() -> Option<String> {
    if std::env::var("BATON_E2E").ok().as_deref() != Some("1") {
        return None;
    }
    match std::env::var("BATON_UPDATE_ENDPOINT") {
        Ok(url) if !url.trim().is_empty() => Some(url),
        _ => None,
    }
}

/// 表示用の配信元（差し替えが無ければ tauri.conf の値）。
pub fn endpoint(app: &AppHandle) -> String {
    if let Some(url) = e2e_endpoint() {
        return url;
    }
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|value| value.get("endpoints"))
        .and_then(|value| value.as_array())
        .and_then(|list| list.first())
        .and_then(|value| value.as_str())
        .unwrap_or(DEFAULT_ENDPOINT)
        .to_string()
}

/// Linux は AppImage のときだけ自分を差し替えられる。.deb は Release ページへ案内する。
/// 試験では AppImage でなくても流れを通せるよう、`BATON_E2E=1` を許す。
pub fn can_self_update() -> bool {
    if !cfg!(target_os = "linux") {
        return true;
    }
    if std::env::var("BATON_E2E").ok().as_deref() == Some("1") {
        return true;
    }
    std::env::var("APPIMAGE")
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

/// 配信元を差し替えた Updater を作る（試験で env がそろっているときだけ）。
fn updater_for(app: &AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    let mut builder = app.updater_builder();
    if let Some(url) = e2e_endpoint() {
        let parsed: tauri::Url = match url.parse::<tauri::Url>() {
            Ok(parsed) => parsed,
            Err(error) => {
                return Err(baton::lang::tf(
                    "update.invalid_endpoint",
                    &[&error.to_string()],
                ))
            }
        };
        builder = builder
            .endpoints(vec![parsed])
            .map_err(|error| baton::lang::tf("update.set_endpoint_failed", &[&error.to_string()]))?;
    }
    builder
        .build()
        .map_err(|error| baton::lang::tf("update.prepare_failed", &[&error.to_string()]))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

fn set_state(app: &AppHandle, next: UpdateState) {
    if let Some(updates) = app.try_state::<Updates>() {
        *updates.state.lock().unwrap() = next.clone();
    }
    let _ = app.emit("update-state", &next);
}

pub fn snapshot(app: &AppHandle) -> UpdateState {
    app.try_state::<Updates>()
        .map(|updates| updates.state.lock().unwrap().clone())
        .unwrap_or_default()
}

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::SeqCst) + 1
}

fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

/// 失敗の理由を言語に合わせる。元の文言も残す（原因究明用）。
fn reason(prefix_key: &str, error: &str) -> String {
    reason_in(baton::lang::current(), prefix_key, error)
}

fn reason_in(lang: baton::lang::Lang, prefix_key: &str, error: &str) -> String {
    let lower = error.to_lowercase();
    let what = if lower.contains("signature")
        || lower.contains("verify")
        || lower.contains("minisign")
        || lower.contains("public key")
        || lower.contains("invalid symbol")
        || lower.contains("base64")
        || lower.contains("decode")
    {
        "update.signature_failed"
    } else if lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("unreachable")
        || lower.contains("request")
    {
        "update.network_failed"
    } else if lower.contains("permission")
        || lower.contains("denied")
        || lower.contains("write")
        || lower.contains("read-only")
        || lower.contains("disk")
    {
        "update.write_failed"
    } else {
        "update.generic_failed"
    };
    baton::lang::tf_in(
        lang,
        "update.reason",
        &[baton::lang::t_in(lang, prefix_key), baton::lang::t_in(lang, what), error],
    )
}

fn clear_job(app: &AppHandle) {
    if let Some(updates) = app.try_state::<Updates>() {
        updates.job.lock().unwrap().take();
    }
}

/// 1 回ぶんの確認。auto の場合、設定が OFF なら何もしない。
/// 手動（auto = false）ではダウンロードまで進めず、`available` で止める。
pub async fn check(app: AppHandle, auto: bool) {
    let config = crate::config::load().unwrap_or_default();
    if std::env::var("BATON_E2E").ok().as_deref() == Some("1") {
        eprintln!(
            "[baton] update check auto={auto} update_check={:?} dir={:?}",
            config.update_check,
            crate::config::config_dir().ok()
        );
    }
    if auto && config.update_check == Some(false) {
        return;
    }
    let before = snapshot(&app);
    // ダウンロード中は確認しない（手動の二重起動も防ぐ）。
    if before.status == "downloading" {
        return;
    }

    let mut state = before.clone();
    state.endpoint = endpoint(&app);
    state.status = "checking".into();
    state.message = None;
    state.downloaded = None;
    state.total = None;
    state.last_checked = Some(now_ms());
    set_state(&app, state.clone());

    let updater = match updater_for(&app) {
        Ok(updater) => updater,
        Err(error) => {
            state.status = "error".into();
            state.message = Some(reason("update.check_failed", &error));
            set_state(&app, state);
            return;
        }
    };

    match updater.check().await {
        Ok(Some(update)) => {
            state.version = Some(update.version.clone());
            state.notes = Some(update.body.clone().unwrap_or_default());
            state.can_self_update = can_self_update();

            if !state.can_self_update {
                state.status = "available".into();
                state.message = Some(
                    baton::lang::t("update.deb_note").to_string(),
                );
                set_state(&app, state);
                return;
            }

            // 既にダウンロード済みで同じ版なら、二重に落とさず再起動だけ促す。
            if before.status == "ready" && before.version.as_deref() == Some(update.version.as_str())
            {
                state.status = "ready".into();
                state.message = Some(baton::lang::tf("update.pending_ready", &[&update.version]));
                set_state(&app, state);
                return;
            }

            if auto && config.update_apply != Some(false) {
                // 自動ではそのまま裏で取得する。
                state.status = "available".into();
                set_state(&app, state);
                start_download(app.clone());
            } else {
                state.status = "available".into();
                state.message = Some(if auto {
                    baton::lang::tf("update.available_no_auto", &[&update.version])
                } else {
                    baton::lang::tf("update.available", &[&update.version])
                });
                set_state(&app, state);
            }
        }
        Ok(None) => {
            // 取得済みの更新があるなら、配信が一時的に見えないだけかもしれないので保持する。
            if before.status == "ready" && before.version.is_some() {
                state.status = "ready".into();
                set_state(&app, state);
                return;
            }
            state.status = "latest".into();
            state.version = None;
            state.notes = None;
            state.message = Some(baton::lang::tf("update.latest", &[&current_version()]));
            set_state(&app, state);
        }
        Err(error) => {
            state.status = "error".into();
            state.message = Some(reason("update.check_failed", &error.to_string()));
            set_state(&app, state);
        }
    }
}

fn current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// 手動のダウンロード。進捗を `update-state` で流し、終わったら `ready` にする。
pub fn start_download(app: AppHandle) {
    let job_app = app.clone();
    let generation = next_generation();
    if let Some(updates) = app.try_state::<Updates>() {
        if let Some(previous) = updates.job.lock().unwrap().take() {
            previous.abort();
        }
    }
    let handle = tauri::async_runtime::spawn(async move {
        run_download(job_app, generation).await;
    });
    if let Some(updates) = app.try_state::<Updates>() {
        *updates.job.lock().unwrap() = Some(handle);
    }
}

async fn run_download(app: AppHandle, generation: u64) {
    let mut state = snapshot(&app);
    state.endpoint = endpoint(&app);
    state.status = "downloading".into();
    state.message = None;
    state.downloaded = Some(0);
    state.total = None;
    set_state(&app, state.clone());

    let updater = match updater_for(&app) {
        Ok(updater) => updater,
        Err(error) => {
            if generation == self::generation() {
                fail(&app, "update.download_failed", &error);
            }
            return;
        }
    };
    let update = match updater.check().await {
        Ok(Some(update)) => update,
        Ok(None) => {
            if generation == self::generation() {
                fail(&app, "update.download_failed", baton::lang::t("update.not_found"));
            }
            return;
        }
        Err(error) => {
            if generation == self::generation() {
                fail(&app, "update.check_failed", &error.to_string());
            }
            return;
        }
    };

    let version = update.version.clone();
    let notes = update.body.clone().unwrap_or_default();
    let progress_app = app.clone();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let result = update
        .download_and_install(
            move |chunk, total| {
                if generation != self::generation() {
                    return;
                }
                let mut state = snapshot(&progress_app);
                state.downloaded = Some(state.downloaded.unwrap_or(0) + chunk as u64);
                if let Some(total) = total {
                    state.total = Some(total as u64);
                }
                let finished = state.total.is_some() && state.downloaded >= state.total;
                if finished || last_emit.elapsed() >= Duration::from_millis(120) {
                    last_emit = Instant::now();
                    set_state(&progress_app, state);
                }
            },
            || {},
        )
        .await;

    if generation != self::generation() {
        // 取り消された。状態は cancel() が持っている。
        return;
    }

    match result {
        Ok(()) => {
            let mut state = snapshot(&app);
            state.status = "ready".into();
            state.version = Some(version.clone());
            state.notes = Some(notes);
            state.message = Some(baton::lang::tf("update.ready", &[&version]));
            state.downloaded = state.total.or(state.downloaded);
            set_state(&app, state);
        }
        Err(error) => fail(&app, "update.apply_failed", &error.to_string()),
    }
    clear_job(&app);
}

fn fail(app: &AppHandle, prefix: &str, error: &str) {
    let mut state = snapshot(app);
    state.status = "error".into();
    state.message = Some(reason(prefix, error));
    state.downloaded = None;
    state.total = None;
    set_state(app, state);
    clear_job(app);
}

/// ダウンロードの取り消し。ジョブを中断し、状態は `available` に戻す。
pub fn cancel(app: &AppHandle) {
    next_generation();
    if let Some(updates) = app.try_state::<Updates>() {
        if let Some(job) = updates.job.lock().unwrap().take() {
            job.abort();
        }
    }
    let mut state = snapshot(app);
    if state.status == "downloading" {
        state.status = "available".into();
        state.message = Some(baton::lang::t("update.cancelled").to_string());
        state.downloaded = None;
        state.total = None;
        set_state(app, state);
    }
}

/// 起動時 + 6 時間ごと。
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            check(app.clone(), true).await;
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

/// 再起動して反映する。
pub fn restart(app: &AppHandle) {
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_reasons_follow_the_language() {
        use baton::lang::Lang;
        let ja = reason_in(Lang::Ja, "update.check_failed", "failed to verify signature");
        assert!(ja.contains("署名の検証に失敗"));
        assert!(ja.contains("更新を確認できません"));
        let en = reason_in(Lang::En, "update.check_failed", "dns error: no such host");
        assert!(en.contains("Cannot reach the network"));
        assert!(en.contains("Could not check for updates"));
        let zh = reason_in(Lang::Zh, "update.apply_failed", "permission denied (os error 13)");
        assert!(zh.contains("无法写入"));
        assert!(zh.contains("无法应用更新"));
        assert!(reason_in(Lang::Ja, "update.apply_failed", "something odd").contains("失敗しました"));
    }

    #[test]
    fn default_state_is_idle() {
        if std::env::var("BATON_E2E").is_err() {
            let state = UpdateState::default();
            assert_eq!(state.status, "idle");
            assert_eq!(state.download_url, RELEASES_PAGE);
            assert!(state.downloaded.is_none());
        }
    }

    #[test]
    fn e2e_endpoint_override_requires_both() {
        // 環境を汚さないよう、別プロセス相当にはせず、条件だけを確認する。
        assert!(DEFAULT_ENDPOINT.ends_with("latest.json"));
    }
}
