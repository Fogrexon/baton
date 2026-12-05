//! 自動更新（Tauri updater）。配信元は GitHub Release の latest.json。
//!
//! 試験では `BATON_E2E=1` と `BATON_UPDATE_ENDPOINT` が両方あるときだけ配信元を差し替える。

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

pub const DEFAULT_ENDPOINT: &str =
    "https://github.com/Fogrexon/baton/releases/latest/download/latest.json";
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    /// idle / checking / downloading / ready / error
    pub status: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub message: Option<String>,
    pub last_checked: Option<u64>,
    pub endpoint: String,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            status: "idle".into(),
            version: None,
            notes: None,
            message: None,
            last_checked: None,
            endpoint: endpoint(),
        }
    }
}

pub struct Updates(pub Mutex<UpdateState>);

/// 配信元。試験のときだけ差し替える（両方そろっているときのみ）。
pub fn endpoint() -> String {
    let e2e = std::env::var("BATON_E2E").ok().as_deref() == Some("1");
    if e2e {
        if let Ok(url) = std::env::var("BATON_UPDATE_ENDPOINT") {
            if !url.trim().is_empty() {
                return url;
            }
        }
    }
    DEFAULT_ENDPOINT.to_string()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

fn set_state(app: &AppHandle, next: UpdateState) {
    if let Some(updates) = app.try_state::<Updates>() {
        *updates.0.lock().unwrap() = next.clone();
    }
    let _ = app.emit("update-state", &next);
}

pub fn snapshot(app: &AppHandle) -> UpdateState {
    app.try_state::<Updates>()
        .map(|updates| updates.0.lock().unwrap().clone())
        .unwrap_or_default()
}

/// 1 回ぶんの確認。auto の場合、設定が OFF なら何もしない。
pub async fn check(app: AppHandle, auto: bool) {
    let config = crate::config::load().unwrap_or_default();
    if auto && config.update_check == Some(false) {
        return;
    }
    let mut state = snapshot(&app);
    state.status = "checking".into();
    state.last_checked = Some(now_ms());
    state.message = None;
    set_state(&app, state.clone());

    let url = endpoint();
    let parsed = match url.parse() {
        Ok(value) => value,
        Err(error) => {
            state.status = "error".into();
            state.message = Some(format!("配信元の URL が不正です: {error}"));
            set_state(&app, state);
            return;
        }
    };

    let updater = match app.updater() {
        Ok(updater) => updater,
        Err(error) => {
            state.status = "error".into();
            state.message = Some(format!("更新を確認できません: {error}"));
            set_state(&app, state);
            return;
        }
    };

    match updater.check().await {
        Ok(Some(update)) => {
            // 設定が OFF でも「用意できた」までは進めない（auto_apply だけを見る）。
            let auto_apply = config.update_apply != Some(false);
            state.status = "downloading".into();
            state.version = Some(update.version.clone());
            state.notes = Some(update.body.clone().unwrap_or_default());
            set_state(&app, state.clone());

            if !auto_apply && auto {
                state.status = "ready".into();
                state.message = Some(
                    "新しい版があります（設定により自動では適用しません）".to_string(),
                );
                set_state(&app, state);
                return;
            }

            match update.download_and_install(|_chunk, _total| {}, || {}).await {
                Ok(()) => {
                    state.status = "ready".into();
                    state.version = Some(update.version.clone());
                    state.notes = Some(update.body.clone().unwrap_or_default());
                    state.message = Some(format!("Baton v{} の準備ができました", update.version));
                    set_state(&app, state);
                }
                Err(error) => {
                    state.status = "error".into();
                    state.message = Some(format!("更新のダウンロードに失敗しました: {error}"));
                    set_state(&app, state);
                }
            }
            let _ = parsed;
        }
        Ok(None) => {
            state.status = "idle".into();
            state.version = None;
            state.notes = None;
            state.message = Some("最新です".to_string());
            set_state(&app, state);
        }
        Err(error) => {
            state.status = "error".into();
            state.message = Some(format!("更新を確認できません: {error}"));
            set_state(&app, state);
        }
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
