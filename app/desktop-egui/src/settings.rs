//! 設定画面の写し（画面と保存のあいだ）。
//!
//! egui を触らない純粋な部分だけを置く（`config` への読み書きはここで完結）。
//! 画面側（`ui/settings.rs`）はこの型を編集し、「保存」で
//! [`SettingsDraft::apply_to`] → `baton::config::save` の順に流す。
//!
//! 既定の送信先（`default_bot`）と監視する Bot（`watch_bot`）は **未設定あり**。
//! 既定の送信先をコードに持たないので、未設定なら送信先を選ぶまで送らない。

use baton::config::Config;

/// ホットキーの既定値（`config.hotkey` が未設定のとき）。
pub const DEFAULT_HOTKEY: &str = "Alt+Space";

/// 設定画面で選べるホットキー（Tauri 版の `HOTKEYS` と同じ）。
pub const HOTKEYS: &[&str] = &[
    "Alt+Space",
    "Ctrl+Space",
    "Ctrl+Shift+Space",
    "Alt+K",
    "Super+Space",
];

/// アクセント色の名前（Tauri 版の `ACCENTS` と同じ）。
pub const ACCENTS: &[&str] = &["blue", "violet", "green", "orange", "rose"];

/// 選べる言語（`auto` は OS に合わせる）。
pub const LANGUAGES: &[&str] = &["auto", "ja", "en", "zh"];

/// 選べるテーマ。
pub const THEMES: &[&str] = &["system", "dark", "light"];

/// 設定画面で編集する値。保存するまで `config` には書かない。
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsDraft {
    pub hotkey: String,
    pub watch_bot: Option<String>,
    pub default_bot: Option<String>,
    pub theme: String,
    pub accent: String,
    pub language: String,
    pub autostart: bool,
    /// 更新を自動で確認する（既定 ON）。
    pub update_check: bool,
    /// 自動でダウンロードし、再起動で適用する（既定 ON）。
    pub update_apply: bool,
}

impl Default for SettingsDraft {
    fn default() -> Self {
        Self {
            hotkey: DEFAULT_HOTKEY.to_string(),
            watch_bot: None,
            default_bot: None,
            theme: "system".to_string(),
            accent: "blue".to_string(),
            language: "auto".to_string(),
            autostart: false,
            update_check: true,
            update_apply: true,
        }
    }
}

impl SettingsDraft {
    /// 保存済みの設定から写しを作る（未設定は既定値へ）。
    pub fn from_config(config: &Config) -> Self {
        Self {
            hotkey: config
                .hotkey
                .clone()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_HOTKEY.to_string()),
            watch_bot: non_empty(config.watch_bot.clone()),
            default_bot: non_empty(config.default_bot.clone()),
            theme: non_empty(config.theme.clone()).unwrap_or_else(|| "system".to_string()),
            accent: non_empty(config.accent.clone()).unwrap_or_else(|| "blue".to_string()),
            language: non_empty(config.language.clone()).unwrap_or_else(|| "auto".to_string()),
            autostart: config.autostart.unwrap_or(false),
            // 未設定は ON（Tauri 版と同じ）。
            update_check: config.update_check != Some(false),
            update_apply: config.update_apply != Some(false),
        }
    }

    /// 写しを設定へ書く（保存そのものはしない）。
    pub fn apply_to(&self, config: &mut Config) {
        config.hotkey = Some(self.hotkey.trim().to_string());
        config.watch_bot = non_empty(self.watch_bot.clone());
        config.default_bot = non_empty(self.default_bot.clone());
        config.theme = Some(self.theme.clone());
        config.accent = Some(self.accent.clone());
        config.language = Some(self.language.clone());
        config.autostart = Some(self.autostart);
        config.update_check = Some(self.update_check);
        config.update_apply = Some(self.update_apply);
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_have_no_target_and_no_watch_bot() {
        let draft = SettingsDraft::from_config(&Config::default());
        assert_eq!(draft.hotkey, DEFAULT_HOTKEY);
        assert_eq!(draft.watch_bot, None);
        assert_eq!(draft.default_bot, None);
        assert_eq!(draft.theme, "system");
        assert_eq!(draft.accent, "blue");
        assert_eq!(draft.language, "auto");
        assert!(!draft.autostart);
        // 更新は未設定なら ON（Tauri 版と同じ）。
        assert!(draft.update_check);
        assert!(draft.update_apply);
    }

    #[test]
    fn explicit_off_is_kept() {
        let config = Config {
            update_check: Some(false),
            update_apply: Some(false),
            ..Config::default()
        };
        let draft = SettingsDraft::from_config(&config);
        assert!(!draft.update_check);
        assert!(!draft.update_apply);
    }

    #[test]
    fn blank_values_mean_unset() {
        let config = Config {
            hotkey: Some("  ".into()),
            watch_bot: Some("".into()),
            default_bot: Some(" ".into()),
            ..Config::default()
        };
        let draft = SettingsDraft::from_config(&config);
        assert_eq!(draft.hotkey, DEFAULT_HOTKEY);
        assert_eq!(draft.watch_bot, None);
        assert_eq!(draft.default_bot, None);
    }

    #[test]
    fn applying_writes_every_field_and_blanks_become_none() {
        let mut config = Config::default();
        let draft = SettingsDraft {
            hotkey: "Ctrl+Space".into(),
            watch_bot: Some("総指揮".into()),
            default_bot: Some("秘書".into()),
            theme: "dark".into(),
            accent: "violet".into(),
            language: "en".into(),
            autostart: true,
            update_check: false,
            update_apply: false,
        };
        draft.apply_to(&mut config);
        assert_eq!(config.hotkey.as_deref(), Some("Ctrl+Space"));
        assert_eq!(config.watch_bot.as_deref(), Some("総指揮"));
        assert_eq!(config.default_bot.as_deref(), Some("秘書"));
        assert_eq!(config.theme.as_deref(), Some("dark"));
        assert_eq!(config.accent.as_deref(), Some("violet"));
        assert_eq!(config.language.as_deref(), Some("en"));
        assert_eq!(config.autostart, Some(true));
        assert_eq!(config.update_check, Some(false));
        assert_eq!(config.update_apply, Some(false));

        // 未設定へ戻すと None になる（空文字を残さない）。
        let cleared = SettingsDraft {
            watch_bot: None,
            default_bot: None,
            ..draft
        };
        cleared.apply_to(&mut config);
        assert_eq!(config.watch_bot, None);
        assert_eq!(config.default_bot, None);
    }

    #[test]
    fn every_listed_choice_is_reachable() {
        assert!(HOTKEYS.contains(&DEFAULT_HOTKEY));
        assert_eq!(ACCENTS.len(), 5);
        assert_eq!(LANGUAGES, &["auto", "ja", "en", "zh"]);
        assert_eq!(THEMES, &["system", "dark", "light"]);
    }
}
