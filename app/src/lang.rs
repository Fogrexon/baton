//! アプリ自身が出す文言の 3 言語対応（ja / en / zh）。
//!
//! DS Bot から届く本文（カード・返信・Markdown）は対象外。ここにあるのは
//! 「アプリが自分で出す」案内・エラー・CLI のヘルプ・トレイ・通知だけ。
//!
//! 言語の決め方: UI から渡された上書き → 設定 `language` → 環境変数
//! （LANG / LC_ALL）→ 既定の `ja`。`auto` は「上書きも設定も無い」と同じ。

use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ja,
    En,
    Zh,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ja => "ja",
            Lang::En => "en",
            Lang::Zh => "zh",
        }
    }

    /// "ja" / "ja-JP" / "en_US.UTF-8" のような値を拾う。`auto` は None。
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim().to_lowercase();
        if value.is_empty() || value == "auto" {
            return None;
        }
        if value.starts_with("ja") {
            return Some(Lang::Ja);
        }
        if value.starts_with("zh") {
            return Some(Lang::Zh);
        }
        if value.starts_with("en") {
            return Some(Lang::En);
        }
        None
    }

    fn from_env() -> Option<Self> {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(value) = std::env::var(key) {
                if let Some(lang) = Lang::parse(&value) {
                    return Some(lang);
                }
            }
        }
        None
    }
}

static OVERRIDE: Mutex<Option<Lang>> = Mutex::new(None);

/// UI が解決した言語をバックエンドへ伝える（トレイ・通知・更新の文言に使う）。
pub fn set_override(lang: Option<Lang>) {
    *OVERRIDE.lock().unwrap() = lang;
}

/// いま使う言語。
pub fn current() -> Lang {
    if let Some(lang) = *OVERRIDE.lock().unwrap() {
        return lang;
    }
    if let Ok(config) = crate::config::load() {
        if let Some(lang) = config.language.as_deref().and_then(Lang::parse) {
            return lang;
        }
    }
    Lang::from_env().unwrap_or(Lang::Ja)
}

/// 設定 `language` を解決する（auto は UI 側の navigator.language に任せる）。
pub fn from_setting(value: &str) -> Lang {
    Lang::parse(value).unwrap_or(Lang::Ja)
}

type Table = &'static [(&'static str, &'static str)];

/// 文言を引く。無いキーは ja に落ち、それも無ければ空文字。
pub fn t(key: &str) -> &'static str {
    t_in(current(), key)
}

pub fn t_in(lang: Lang, key: &str) -> &'static str {
    lookup(lang, key).or_else(|| lookup(Lang::Ja, key)).unwrap_or("")
}

/// `{}` を順に置き換える。
pub fn tf(key: &str, args: &[&str]) -> String {
    tf_in(current(), key, args)
}

pub fn tf_in(lang: Lang, key: &str, args: &[&str]) -> String {
    let mut text = t_in(lang, key).to_string();
    for arg in args {
        if let Some(at) = text.find("{}") {
            text.replace_range(at..at + 2, arg);
        }
    }
    text
}

fn lookup(lang: Lang, key: &str) -> Option<&'static str> {
    let table: Table = match lang {
        Lang::Ja => JA,
        Lang::En => EN,
        Lang::Zh => ZH,
    };
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, text)| *text)
}

include!("lang_table.rs");

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(table: Table) -> Vec<&'static str> {
        table.iter().map(|(key, _)| *key).collect()
    }

    #[test]
    fn three_languages_have_the_same_keys() {
        let ja = keys(JA);
        let en = keys(EN);
        let zh = keys(ZH);
        assert_eq!(ja, en, "ja と en のキーが違う");
        assert_eq!(ja, zh, "ja と zh のキーが違う");
    }

    #[test]
    fn no_translation_is_empty() {
        for table in [JA, EN, ZH] {
            for (key, text) in table {
                assert!(!text.trim().is_empty(), "空の文言: {key}");
            }
        }
    }

    #[test]
    fn parses_language_tags() {
        assert_eq!(Lang::parse("ja"), Some(Lang::Ja));
        assert_eq!(Lang::parse("ja-JP"), Some(Lang::Ja));
        assert_eq!(Lang::parse("en_US.UTF-8"), Some(Lang::En));
        assert_eq!(Lang::parse("zh-CN"), Some(Lang::Zh));
        assert_eq!(Lang::parse("auto"), None);
        assert_eq!(Lang::parse("C"), None);
        assert_eq!(Lang::parse(""), None);
    }

    #[test]
    fn formats_placeholders_in_order() {
        assert_eq!(
            tf_in(Lang::En, "update.ready", &["0.6.0"]),
            "Baton v0.6.0 is ready"
        );
        assert_eq!(
            tf_in(Lang::Ja, "update.ready", &["0.6.0"]),
            "Baton v0.6.0 の準備ができました"
        );
        assert_eq!(
            tf_in(Lang::Zh, "update.ready", &["0.6.0"]),
            "Baton v0.6.0 已准备好"
        );
    }

    #[test]
    fn reasons_join_with_the_language_punctuation() {
        let en = tf_in(Lang::En, "update.reason", &["Check", "signature", "boom"]);
        assert_eq!(en, "Check: signature (boom)");
        let zh = tf_in(Lang::Zh, "update.reason", &["检查", "签名", "boom"]);
        assert_eq!(zh, "检查：签名（boom）");
    }
}
