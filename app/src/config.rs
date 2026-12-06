//! 端末鍵とペアリング済みホストの保存。
//!
//! OS 標準の設定ディレクトリ（dirs クレート）配下 `baton/config.json` に置き、
//! Unix では 0600 で作る。`BATON_CONFIG_DIR`（旧 `WIN_DEV_CONFIG_DIR`）があれば
//! そこを使う（試験用）。
//!
//! 旧名 `win-dev` のディレクトリが残っていれば、初回に新しい場所へ移す
//! （CLI / GUI のどちらが先でも同じ関数を通る）。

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
    /// 着信通知を見る Bot 名。未設定なら監視しない（既定なし）。
    #[serde(default)]
    pub watch_bot: Option<String>,
    /// 既定の送信先の Bot 名。未設定なら送信先を選ぶまで送らない（既定なし）。
    #[serde(default)]
    pub default_bot: Option<String>,
    /// OS ログイン時の自動起動。
    #[serde(default)]
    pub autostart: Option<bool>,
    /// アクセント色（shadcn のテーマ名）。
    #[serde(default)]
    pub accent: Option<String>,
    /// 画面テーマ（system / dark / light）。
    #[serde(default)]
    pub theme: Option<String>,
    /// UI とアプリ自身の文言の言語（auto / ja / en / zh）。未設定は auto。
    #[serde(default)]
    pub language: Option<String>,
    /// 更新を自動で確認する（既定 ON）。
    #[serde(default)]
    pub update_check: Option<bool>,
    /// 次の起動時に自動で適用する（既定 ON）。
    #[serde(default)]
    pub update_apply: Option<bool>,
    /// 最後に更新を確認した時刻（ms）。
    #[serde(default)]
    pub last_update_check: Option<u64>,
    /// 準備できた更新の版（あれば）。
    #[serde(default)]
    pub pending_update: Option<String>,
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
            default_bot: None,
            autostart: None,
            accent: None,
            theme: None,
            language: None,
            update_check: None,
            update_apply: None,
            last_update_check: None,
            pending_update: None,
        }
    }
}

pub const APP_DIR_NAME: &str = "baton";
pub const LEGACY_DIR_NAME: &str = "win-dev";

fn env_dir() -> Option<PathBuf> {
    for key in ["BATON_CONFIG_DIR", "WIN_DEV_CONFIG_DIR"] {
        if let Ok(dir) = std::env::var(key) {
            if !dir.trim().is_empty() {
                return Some(PathBuf::from(dir));
            }
        }
    }
    None
}

pub fn config_dir() -> Result<PathBuf> {
    if let Some(dir) = env_dir() {
        return Ok(dir);
    }
    let base = dirs::config_dir().context("this system has no configuration directory")?;
    Ok(base.join(APP_DIR_NAME))
}

/// 旧名のディレクトリ（移行元）。環境変数で差し替えているときは移行しない。
pub fn legacy_config_dir() -> Option<PathBuf> {
    if env_dir().is_some() {
        return None;
    }
    dirs::config_dir().map(|base| base.join(LEGACY_DIR_NAME))
}

/// 旧ディレクトリがあれば新しい場所へ移す（コピーしてから旧を消す）。
/// 移したら `true`。CLI でも GUI でも起動の早い段階で 1 回呼ぶ。
pub fn migrate_legacy() -> Result<bool> {
    let Some(old) = legacy_config_dir() else {
        return Ok(false);
    };
    let new = config_dir()?;
    migrate_from(&old, &new)
}

pub fn migrate_from(old: &std::path::Path, new: &std::path::Path) -> Result<bool> {
    if !old.is_dir() {
        return Ok(false);
    }
    if new.join("config.json").exists() {
        return Ok(false);
    }
    fs::create_dir_all(new).with_context(|| format!("cannot create {}", new.display()))?;
    restrict_dir(new)?;
    for entry in fs::read_dir(old).with_context(|| format!("cannot read {}", old.display()))? {
        let entry = entry?;
        let name = entry.file_name();
        let target = new.join(&name);
        if target.exists() {
            continue;
        }
        fs::copy(entry.path(), &target)
            .with_context(|| format!("cannot copy {}", entry.path().display()))?;
        restrict_file(&target)?;
    }
    let _ = fs::remove_dir_all(old);
    eprintln!(
        "baton: moved the settings from {} to {}",
        old.display(),
        new.display()
    );
    Ok(true)
}

#[cfg(unix)]
fn restrict_file(path: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_file(_path: &std::path::Path) -> Result<()> {
    Ok(())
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
        .unwrap_or_else(|| "baton".to_string());
    let _ = identity;
    host.chars().take(64).collect()
}

pub fn mark_paired(config: &mut Config, host: HostInfo) -> Result<()> {
    config.host = Some(host);
    config.paired_at = Some(now_ms());
    save(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_base(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("baton-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn moves_the_legacy_directory_and_drops_the_old_one() {
        let base = temp_base("migrate");
        let old = base.join(LEGACY_DIR_NAME);
        let new = base.join(APP_DIR_NAME);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("config.json"), "{\"version\":1}").unwrap();
        fs::write(old.join("history.json"), "[]").unwrap();

        assert!(migrate_from(&old, &new).unwrap());
        assert!(new.join("config.json").exists());
        assert!(new.join("history.json").exists());
        assert!(!old.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(new.join("config.json")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn keeps_the_new_directory_when_it_already_has_a_config() {
        let base = temp_base("migrate-keep");
        let old = base.join(LEGACY_DIR_NAME);
        let new = base.join(APP_DIR_NAME);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("config.json"), "{\"version\":1}").unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join("config.json"), "{\"version\":2}").unwrap();

        assert!(!migrate_from(&old, &new).unwrap());
        assert_eq!(fs::read_to_string(new.join("config.json")).unwrap(), "{\"version\":2}");
        assert!(old.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn does_nothing_when_there_is_no_legacy_directory() {
        let base = temp_base("migrate-none");
        assert!(!migrate_from(&base.join(LEGACY_DIR_NAME), &base.join(APP_DIR_NAME)).unwrap());
        let _ = fs::remove_dir_all(&base);
    }
}
