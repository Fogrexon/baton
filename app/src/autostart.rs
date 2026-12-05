//! OS ログイン時の自動起動（auto-launch）。
//!
//! Linux は `~/.config/autostart/<app>.desktop`、macOS は LaunchAgent、
//! Windows はスタートアップのレジストリに登録する。

use anyhow::{Context, Result};

const APP_NAME: &str = "Baton";
/// 旧版（win-dev）の登録名。初回起動時に消す。
const LEGACY_APP_NAME: &str = "win-dev";

fn launcher() -> Result<auto_launch::AutoLaunch> {
    launcher_for(APP_NAME)
}

fn launcher_for(name: &str) -> Result<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe().context("cannot find the executable path")?;
    auto_launch::AutoLaunchBuilder::new()
        .set_app_name(name)
        .set_app_path(&exe.to_string_lossy())
        .build()
        .map_err(|error| anyhow::anyhow!("{error}"))
}

/// 現在の登録状態。
pub fn is_enabled() -> Result<bool> {
    launcher()?
        .is_enabled()
        .map_err(|error| anyhow::anyhow!("{error}"))
}

/// ON/OFF を切り替える。
pub fn apply(enabled: bool) -> Result<()> {
    let launcher = launcher()?;
    if enabled {
        launcher
            .enable()
            .map_err(|error| anyhow::anyhow!("{error}"))?;
    } else {
        launcher
            .disable()
            .map_err(|error| anyhow::anyhow!("{error}"))?;
    }
    Ok(())
}

/// 旧版の自動起動登録が残っていれば消す（3 OS 共通）。
/// 起動時に 1 回呼ぶ。失敗しても起動は止めない。
pub fn cleanup_legacy() {
    if let Ok(launcher) = launcher_for(LEGACY_APP_NAME) {
        if launcher.is_enabled().unwrap_or(false) {
            match launcher.disable() {
                Ok(()) => eprintln!("baton: removed the legacy {LEGACY_APP_NAME} autostart entry"),
                Err(error) => eprintln!("baton: cannot remove the legacy autostart entry: {error}"),
            }
        }
    }
}

pub fn app_name() -> &'static str {
    APP_NAME
}

pub fn legacy_app_name() -> &'static str {
    LEGACY_APP_NAME
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_name_differs_from_the_legacy_one() {
        assert_eq!(app_name(), "Baton");
        assert_eq!(legacy_app_name(), "win-dev");
        assert_ne!(app_name(), legacy_app_name());
    }
}
