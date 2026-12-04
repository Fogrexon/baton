//! 端末鍵とペアリング済みホストの保存。
//!
//! OS 標準の設定ディレクトリ（dirs クレート）配下 `win-dev/config.json` に置き、
//! Unix では 0600 で作る。`WIN_DEV_CONFIG_DIR` があればそこを使う（試験用）。

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::noise;
use crate::util::{device_id_for, now_ms};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    pub device_id: String,
    pub public_key: String,
    pub private_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInfo {
    pub server: String,
    pub device_id: String,
    pub identity_key: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    pub identity: Option<Identity>,
    pub host: Option<HostInfo>,
    pub paired_at: Option<u64>,
    /// GUI のグローバルホットキー（例 "Alt+Space"）。未設定なら既定値。
    #[serde(default)]
    pub hotkey: Option<String>,
    /// 着信通知を見る Bot 名（未設定なら既定の Bot）。
    #[serde(default)]
    pub watch_bot: Option<String>,
    /// OS ログイン時の自動起動。
    #[serde(default)]
    pub autostart: Option<bool>,
    /// アクセント色（shadcn のテーマ名）。
    #[serde(default)]
    pub accent: Option<String>,
    /// 画面テーマ（system / dark / light）。
    #[serde(default)]
    pub theme: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            identity: None,
            host: None,
            paired_at: None,
            hotkey: None,
            watch_bot: None,
            autostart: None,
            accent: None,
            theme: None,
        }
    }
}

pub fn config_dir() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("WIN_DEV_CONFIG_DIR") {
        if !dir.trim().is_empty() {
            return Ok(PathBuf::from(dir));
        }
    }
    let base = dirs::config_dir().context("this system has no configuration directory")?;
    Ok(base.join("win-dev"))
}

pub fn config_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("config.json"))
}

pub fn load() -> Result<Config> {
    let path = config_path()?;
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(Config::default());
    };
    let config: Config = serde_json::from_str(&text)
        .with_context(|| format!("cannot parse {}", path.display()))?;
    Ok(config)
}

pub fn save(config: &Config) -> Result<()> {
    let dir = config_dir()?;
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    restrict_dir(&dir)?;
    let path = dir.join("config.json");
    let temp = dir.join(format!("config.json.{}.tmp", std::process::id()));
    let text = serde_json::to_string_pretty(config)?;
    {
        let mut file = fs::File::create(&temp)
            .with_context(|| format!("cannot write {}", temp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(format!("{text}\n").as_bytes())?;
        file.sync_all().ok();
    }
    fs::rename(&temp, &path).with_context(|| format!("cannot replace {}", path.display()))?;
    Ok(())
}

#[cfg(unix)]
fn restrict_dir(dir: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_dir(_dir: &std::path::Path) -> Result<()> {
    Ok(())
}

/// 端末鍵を返す（無ければ作り、保存する）。
pub fn ensure_identity(config: &mut Config) -> Result<Identity> {
    if let Some(identity) = &config.identity {
        if device_id_for(&identity.public_key)? == identity.device_id {
            return Ok(identity.clone());
        }
    }
    let (private_key, public_key) = noise::generate_identity()?;
    let identity = Identity {
        device_id: device_id_for(&public_key)?,
        public_key,
        private_key,
    };
    config.identity = Some(identity.clone());
    config.host = None;
    config.paired_at = None;
    save(config)?;
    Ok(identity)
}

pub fn peer_name(identity: &Identity) -> String {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "win-dev".to_string());
    let _ = identity;
    host.chars().take(64).collect()
}

pub fn mark_paired(config: &mut Config, host: HostInfo) -> Result<()> {
    config.host = Some(host);
    config.paired_at = Some(now_ms());
    save(config)
}
