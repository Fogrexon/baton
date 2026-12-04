//! 入力履歴（↑/↓）。設定ディレクトリに最大 200 件を 0600 で保存する。

use anyhow::Result;
use serde_json::Value;
use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

pub const LIMIT: usize = 200;

pub struct History {
    entries: VecDeque<String>,
    /// `None` = 新規入力中。`Some(i)` = entries[i] を編集中（0 が最新）。
    cursor: Option<usize>,
    path: PathBuf,
}

impl History {
    pub fn load() -> Self {
        let path = path().unwrap_or_else(|_| PathBuf::from("history.json"));
        Self::load_from(&path)
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        let path = path.to_path_buf();
        let entries = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok())
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<VecDeque<String>>()
            })
            .unwrap_or_default();
        Self {
            entries,
            cursor: None,
            path,
        }
    }

    #[allow(dead_code)] // 設定画面・テスト用
    pub fn entries(&self) -> Vec<String> {
        self.entries.iter().cloned().collect()
    }

    /// 送信した入力の先頭に積む（同じ文が連続するときは増やさない）。保存も行う。
    pub fn push(&mut self, line: &str) {
        let text = line.trim();
        if text.is_empty() {
            return;
        }
        if self.entries.front().map(String::as_str) == Some(text) {
            self.cursor = None;
            return;
        }
        self.entries.push_front(text.to_string());
        while self.entries.len() > LIMIT {
            self.entries.pop_back();
        }
        self.cursor = None;
        let _ = self.save();
    }

    /// ↑: 古い方向へ。これ以上古くなければ最新のまま。
    pub fn previous(&mut self) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        let next = match self.cursor {
            None => 0,
            Some(index) => (index + 1).min(self.entries.len() - 1),
        };
        self.cursor = Some(next);
        self.entries.get(next).cloned()
    }

    /// ↓: 新しい方向へ。最新より先は空入力に戻る。
    pub fn next(&mut self) -> Option<String> {
        let index = self.cursor?;
        if index == 0 {
            self.cursor = None;
            return Some(String::new());
        }
        let next = index - 1;
        self.cursor = Some(next);
        self.entries.get(next).cloned()
    }

    /// 履歴を離れて自由入力に戻る（Esc や送信後）。
    pub fn reset_cursor(&mut self) {
        self.cursor = None;
    }

    fn save(&self) -> Result<()> {
        let dir = self.path.parent().map(|path| path.to_path_buf());
        if let Some(dir) = dir {
            fs::create_dir_all(&dir)?;
        }
        let text = serde_json::to_string_pretty(&self.entries)?;
        let temp = self.path.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&temp)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(format!("{text}\n").as_bytes())?;
        }
        fs::rename(temp, &self.path)?;
        Ok(())
    }
}

fn path() -> Result<PathBuf> {
    Ok(crate::config::config_dir()?.join("history.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn scratch() -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "win-dev-history-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn history() -> History {
        History {
            entries: VecDeque::new(),
            cursor: None,
            path: scratch().join("history.json"),
        }
    }

    #[test]
    fn push_and_navigate() {
        let mut history = history();
        history.push("one");
        history.push("two");
        history.push("three");
        // 最新から古い順。
        assert_eq!(history.previous().as_deref(), Some("three"));
        assert_eq!(history.previous().as_deref(), Some("two"));
        assert_eq!(history.previous().as_deref(), Some("one"));
        assert_eq!(history.previous().as_deref(), Some("one")); // 端で止まる
        assert_eq!(history.next().as_deref(), Some("two"));
        assert_eq!(history.next().as_deref(), Some("three"));
        assert_eq!(history.next().as_deref(), Some("")); // 最新の次は空
        assert_eq!(history.next(), None);
    }

    #[test]
    fn consecutive_duplicates_are_dropped() {
        let mut history = history();
        history.push("same");
        history.push("same");
        assert_eq!(history.entries(), vec!["same".to_string()]);
        history.push("other");
        history.push("same");
        // 直前と違う文なら入る（連続重複だけを落とす）。
        assert_eq!(history.entries(), vec!["same", "other", "same"]);
    }

    #[test]
    fn capped_at_limit() {
        let mut history = history();
        for index in 0..(LIMIT + 25) {
            history.push(&format!("line {index}"));
        }
        assert_eq!(history.entries().len(), LIMIT);
        assert_eq!(history.entries()[0], format!("line {}", LIMIT + 24));
    }

    #[test]
    fn saved_file_is_private_and_reloadable() {
        let mut history = history();
        history.push("hello");
        let reloaded = History::load_from(&history.path);
        assert_eq!(reloaded.entries(), vec!["hello".to_string()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&history.path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(history.path.parent().unwrap());
    }
}
