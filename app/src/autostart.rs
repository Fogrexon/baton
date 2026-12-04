//! OS ログイン時の自動起動（auto-launch）。
//!
//! Linux は `~/.config/autostart/<app>.desktop`、macOS は LaunchAgent、
//! Windows はスタートアップのレジストリに登録する。

use anyhow::{Context, Result};

const APP_NAME: &str = "win-dev";

fn launcher() -> Result<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe().context("cannot find the executable path")?;
    auto_launch::AutoLaunchBuilder::new()
        .set_app_name(APP_NAME)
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
