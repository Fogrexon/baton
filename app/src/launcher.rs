//! Raycast 風の入力解釈。
//!
//! - 素の文 → 送信先の指定なし（解釈する側が既定の送信先か案内を決める）
//! - `@Bot名 文` → その Bot へ送信
//! - `status` → Bot 一覧
//! - `pair <dsbot://...>` → ペアリング
//!
//! GUI とテストの両方から使う純粋関数だけを置く。

/// 入力 1 行が意味する操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// 何も入力されていない。
    Empty,
    /// 送信。`target` が `None` なら送信先の指定なし（既定は設定 `default_bot`）。
    Send { target: Option<String>, text: String },
    /// Bot 一覧と状態を出す。
    Status,
    /// ペアリング。`uri` が `None` ならクリップボードの QR から読む。
    Pair { uri: Option<String> },
}

pub fn parse_action(input: &str) -> Action {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Action::Empty;
    }
    if trimmed == "status" {
        return Action::Status;
    }
    // `pair` 単体、または dsbot:// 以外が続く場合はクリップボードの QR を読む
    // （DS Bot 純正 GUI は phone 用の情報を QR でしか出さない）。
    if trimmed == "pair" {
        return Action::Pair { uri: None };
    }
    if let Some(rest) = trimmed.strip_prefix("pair ") {
        let text = rest.trim();
        if text.starts_with("dsbot:") {
            return Action::Pair {
                uri: Some(text.to_string()),
            };
        }
        return Action::Pair { uri: None };
    }
    if let Some(rest) = trimmed.strip_prefix('@') {
        let mut parts = rest.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").trim();
        let text = parts.next().unwrap_or("").trim();
        if name.is_empty() {
            return Action::Empty;
        }
        return Action::Send {
            target: Some(name.to_string()),
            text: text.to_string(),
        };
    }
    Action::Send {
        target: None,
        text: trimmed.to_string(),
    }
}

/// `@` の直後でまだ空白が無いとき、その補完プレフィックスを返す。
pub fn mention_prefix(input: &str) -> Option<&str> {
    let trimmed = input.trim_start();
    let rest = trimmed.strip_prefix('@')?;
    if rest.chars().any(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

/// 補完候補（部分一致・前方一致を優先）。
pub fn mention_candidates<'a>(bots: &'a [String], prefix: &str) -> Vec<&'a String> {
    let mut starts: Vec<&String> = bots.iter().filter(|name| name.starts_with(prefix)).collect();
    let contains: Vec<&String> = bots
        .iter()
        .filter(|name| !name.starts_with(prefix) && name.contains(prefix))
        .collect();
    starts.extend(contains);
    starts
}

/// `Alt+Space` / `Ctrl+Shift+K` のようなホットキー表記を分解する。
pub fn parse_hotkey(spec: &str) -> anyhow::Result<(HotkeyModifiers, String)> {
    let mut modifiers = HotkeyModifiers::default();
    let mut key: Option<String> = None;
    for raw in spec.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "alt" | "option" | "opt" => modifiers.alt = true,
            "ctrl" | "control" => modifiers.ctrl = true,
            "shift" => modifiers.shift = true,
            "super" | "meta" | "cmd" | "command" | "win" | "windows" => modifiers.super_key = true,
            _ => {
                if key.is_some() {
                    anyhow::bail!("hotkey has more than one key: {spec}");
                }
                key = Some(token.to_string());
            }
        }
    }
    let key = key.ok_or_else(|| anyhow::anyhow!("hotkey has no key: {spec}"))?;
    if modifiers.is_empty() {
        anyhow::bail!("hotkey needs at least one modifier: {spec}");
    }
    Ok((modifiers, key))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HotkeyModifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub super_key: bool,
}

impl HotkeyModifiers {
    pub fn is_empty(&self) -> bool {
        !self.alt && !self.ctrl && !self.shift && !self.super_key
    }
}

/// キー名（`Space`, `K`, `F1` …）を global-hotkey の `Code` 名に正規化する。
pub fn key_code_name(key: &str) -> String {
    let lower = key.to_ascii_lowercase();
    let named = match lower.as_str() {
        "space" | " " => "Space",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "escape" | "esc" => "Escape",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_string();
    }
    if lower.len() == 1 {
        return lower.to_ascii_uppercase();
    }
    let upper = lower.to_ascii_uppercase();
    if upper.starts_with('F') && upper[1..].chars().all(|c| c.is_ascii_digit()) {
        return upper;
    }
    key.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_has_no_target() {
        // 既定の Bot はコードに持たない。送信先の決定は設定 `default_bot` を見る側の仕事。
        assert_eq!(
            parse_action("今日の予定を教えて"),
            Action::Send {
                target: None,
                text: "今日の予定を教えて".into()
            }
        );
        // 前後の空白は落とす。
        assert_eq!(
            parse_action("   hello   "),
            Action::Send {
                target: None,
                text: "hello".into()
            }
        );
    }

    #[test]
    fn mention_selects_a_bot() {
        assert_eq!(
            parse_action("@秘書 メールを確認して"),
            Action::Send {
                target: Some("秘書".into()),
                text: "メールを確認して".into()
            }
        );
        // 空白無しなら本文は空（補完待ち）。
        assert_eq!(
            parse_action("@秘書"),
            Action::Send {
                target: Some("秘書".into()),
                text: String::new()
            }
        );
        // 空白が全角でも区切る。
        assert_eq!(
            parse_action("@秘書　全角スペース"),
            Action::Send {
                target: Some("秘書".into()),
                text: "全角スペース".into()
            }
        );
    }

    #[test]
    fn status_and_pair() {
        assert_eq!(parse_action("status"), Action::Status);
        assert_eq!(parse_action("  status "), Action::Status);
        assert_eq!(
            parse_action("pair dsbot://pair?v=1&server=wss%3A%2F%2Frelay%2Fv1%2Flink&host=d-x&key=k&code=c"),
            Action::Pair {
                uri: Some("dsbot://pair?v=1&server=wss%3A%2F%2Frelay%2Fv1%2Flink&host=d-x&key=k&code=c".into())
            }
        );
        // "pair" 単体はクリップボードの QR を読む。
        assert_eq!(parse_action("pair"), Action::Pair { uri: None });
        // dsbot:// 以外が続く場合もクリップボードの QR を読む。
        assert_eq!(
            parse_action("pair クリップボードから"),
            Action::Pair { uri: None }
        );
    }

    #[test]
    fn empty_input() {
        assert_eq!(parse_action(""), Action::Empty);
        assert_eq!(parse_action("   "), Action::Empty);
        assert_eq!(parse_action("@"), Action::Empty);
    }

    #[test]
    fn completion_prefix_detection() {
        assert_eq!(mention_prefix("@秘"), Some("秘"));
        assert_eq!(mention_prefix("@"), Some(""));
        assert_eq!(mention_prefix("@秘書 こんにちは"), None);
        assert_eq!(mention_prefix("普通の文"), None);
    }

    #[test]
    fn completion_candidates_prefer_prefix() {
        let bots = vec![
            "総指揮".to_string(),
            "秘書".to_string(),
            "経理".to_string(),
            "総務".to_string(),
        ];
        let names: Vec<&str> = mention_candidates(&bots, "総")
            .into_iter()
            .map(String::as_str)
            .collect();
        assert_eq!(names, vec!["総指揮", "総務"]);
        assert!(mention_candidates(&bots, "zzz").is_empty());
    }

    #[test]
    fn hotkey_specs() {
        let (mods, key) = parse_hotkey("Alt+Space").unwrap();
        assert_eq!(mods, HotkeyModifiers { alt: true, ..Default::default() });
        assert_eq!(key_code_name(&key), "Space");

        let (mods, key) = parse_hotkey("Ctrl+Shift+k").unwrap();
        assert!(mods.ctrl && mods.shift);
        assert_eq!(key_code_name(&key), "K");

        let (mods, key) = parse_hotkey("cmd+option+f2").unwrap();
        assert!(mods.super_key && mods.alt);
        assert_eq!(key_code_name(&key), "F2");

        assert!(parse_hotkey("Space").is_err());
        assert!(parse_hotkey("Alt").is_err());
        assert!(parse_hotkey("Alt+K+J").is_err());
    }
}
