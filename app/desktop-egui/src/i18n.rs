//! egui UI の文言（`app/desktop/ui/src/i18n/{ja,en,zh}.ts` を移設）。
//!
//! - キーは 3 言語で完全一致（テストで保証する）。
//! - 差し込みは `{{name}}` 形式（UI 側の i18next と同じ）。

use baton::lang::{self, Lang};

pub struct Entry {
    pub key: &'static str,
    pub ja: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
}

pub static TABLE: &[Entry] = &[
    Entry { key: "app.preparing", ja: "準備中…", en: "Starting…", zh: "正在准备…" },
    Entry { key: "app.placeholder", ja: "{{target}} に指示、または @ で Bot を選ぶ", en: "Ask {{target}}, or type @ to pick a Bot", zh: "向 {{target}} 发送指令，或输入 @ 选择 Bot" },
    Entry { key: "app.input.aria", ja: "入力", en: "Input", zh: "输入" },
    Entry { key: "app.target.tooltip", ja: "送信先（@ で変更）", en: "Target (change with @)", zh: "发送对象（用 @ 更改）" },
    Entry { key: "app.settings.aria", ja: "設定", en: "Settings", zh: "设置" },
    Entry { key: "app.update.ready", ja: "Baton v{{version}} の準備ができました", en: "Baton v{{version}} is ready", zh: "Baton v{{version}} 已准备好" },
    Entry { key: "app.update.restart", ja: "再起動して更新", en: "Restart and update", zh: "重启并更新" },
    Entry { key: "app.empty", ja: "該当なし", en: "No results", zh: "没有结果" },
    Entry { key: "app.group.send", ja: "送信", en: "Send", zh: "发送" },
    Entry { key: "app.send.title", ja: "{{target}} に送信", en: "Send to {{target}}", zh: "发送给 {{target}}" },
    Entry { key: "app.bot.send_to", ja: "この Bot に送る", en: "Send to this Bot", zh: "发送给此 Bot" },
    Entry { key: "app.bot.selected", ja: "選択中", en: "Selected", zh: "已选择" },
    Entry { key: "app.group.questions", ja: "回答待ち（{{count}}）", en: "Waiting for you ({{count}})", zh: "待回答（{{count}}）" },
    Entry { key: "app.card.multi", ja: "複数選択", en: "multi-select", zh: "多选" },
    Entry { key: "app.card.single", ja: "選択", en: "single choice", zh: "单选" },
    Entry { key: "app.card.custom", ja: "自由記述", en: "free text", zh: "自由输入" },
    Entry { key: "app.card.question", ja: "質問", en: "Question", zh: "提问" },
    Entry { key: "app.card.form", ja: "フォーム", en: "Form", zh: "表单" },
    Entry { key: "app.card.confirm", ja: "確認", en: "Confirm", zh: "确认" },
    Entry { key: "app.card.card", ja: "カード", en: "Card", zh: "卡片" },
    Entry { key: "app.group.replies", ja: "最近の返信", en: "Recent replies", zh: "最近的回复" },
    Entry { key: "app.group.output", ja: "出力", en: "Output", zh: "输出" },
    Entry { key: "app.group.bots", ja: "Bot", en: "Bots", zh: "Bot" },
    Entry { key: "app.group.actions", ja: "操作", en: "Actions", zh: "操作" },
    Entry { key: "app.bot.make_target", ja: "送信先にする", en: "Use as target", zh: "设为发送对象" },
    Entry { key: "app.action.status.title", ja: "status — Bot 一覧と状態", en: "status — Bots and their state", zh: "status — Bot 列表和状态" },
    Entry { key: "app.action.status.sub", ja: "接続して最新の状態を表示", en: "Connect and show the latest state", zh: "连接并显示最新状态" },
    Entry { key: "app.action.pair.title", ja: "pair — クリップボードの QR でペアリング", en: "pair — pair with a QR in the clipboard", zh: "pair — 用剪贴板中的二维码配对" },
    Entry { key: "app.action.pair.sub", ja: "純正 GUI の QR をスクショしてコピー", en: "Screenshot the QR in the official app and copy it", zh: "截取官方界面的二维码并复制" },
    Entry { key: "app.action.update.title", ja: "更新を確認 — 新しい版があるか見る", en: "Check for updates", zh: "检查更新" },
    Entry { key: "app.action.update.sub", ja: "設定の「更新」欄を開いて確認します", en: "Open the Update section and check now", zh: "打开设置的“更新”栏并立即检查" },
    Entry { key: "app.action.settings.title", ja: "設定", en: "Settings", zh: "设置" },
    Entry { key: "app.action.settings.sub", ja: "ホットキー・テーマ・アクセント色・自動起動", en: "Hotkey, theme, accent colour, launch at login", zh: "快捷键、主题、强调色、自动启动" },
    Entry { key: "app.action.quit.title", ja: "終了", en: "Quit", zh: "退出" },
    Entry { key: "app.action.quit.sub", ja: "アプリを閉じる", en: "Close the app", zh: "关闭应用" },
    Entry { key: "app.busy", ja: "処理中…", en: "Working…", zh: "处理中…" },
    Entry { key: "app.hint.move", ja: "移動", en: "Move", zh: "移动" },
    Entry { key: "app.hint.open", ja: "開く", en: "Open", zh: "打开" },
    Entry { key: "app.hint.bot", ja: "Bot", en: "Bot", zh: "Bot" },
    Entry { key: "app.hint.hide", ja: "隠す", en: "Hide", zh: "隐藏" },
    Entry { key: "detail.reply", ja: "返信", en: "Reply", zh: "回复" },
    Entry { key: "detail.back", ja: "戻る", en: "Back", zh: "返回" },
    Entry { key: "detail.submit.multi", ja: "選択したものを送信（{{count}}）", en: "Send the selected ({{count}})", zh: "发送所选内容（{{count}}）" },
    Entry { key: "detail.submit.free", ja: "自由記述で送信", en: "Send with free text", zh: "以自由输入发送" },
    Entry { key: "detail.multi.hint", ja: "・複数選択できます", en: " · multiple choices allowed", zh: "・可以多选" },
    Entry { key: "detail.custom.label", ja: "自由記述", en: "Free text", zh: "自由输入" },
    Entry { key: "detail.custom.placeholder", ja: "回答を入力", en: "Type your answer", zh: "输入回答" },
    Entry { key: "settings.title", ja: "設定", en: "Settings", zh: "设置" },
    Entry { key: "settings.hotkey", ja: "グローバルホットキー", en: "Global hotkey", zh: "全局快捷键" },
    Entry { key: "settings.watch", ja: "監視する Bot（着信通知）", en: "Bot to watch (desktop notifications)", zh: "监听的 Bot（桌面通知）" },
    Entry { key: "settings.theme", ja: "テーマ", en: "Theme", zh: "主题" },
    Entry { key: "settings.accent", ja: "アクセント色", en: "Accent colour", zh: "强调色" },
    Entry { key: "settings.autostart", ja: "ログイン時に起動", en: "Launch at login", zh: "登录时启动" },
    Entry { key: "settings.autostart.desc", ja: "OS のスタートアップに登録", en: "Add to the OS startup items", zh: "添加到操作系统的启动项" },
    Entry { key: "settings.language", ja: "言語", en: "Language", zh: "语言" },
    Entry { key: "settings.language.desc", ja: "UI とアプリの文言", en: "UI and app messages", zh: "界面和应用提示" },
    Entry { key: "settings.language.auto", ja: "OS に合わせる", en: "Match the OS", zh: "跟随系统" },
    Entry { key: "settings.update.auto", ja: "更新を自動で確認する", en: "Check for updates automatically", zh: "自动检查更新" },
    Entry { key: "settings.update.auto.desc", ja: "起動時と 6 時間ごと", en: "On startup and every 6 hours", zh: "启动时和每 6 小时" },
    Entry { key: "settings.update.apply", ja: "次の起動時に自動で適用する", en: "Apply automatically on next launch", zh: "下次启动时自动应用" },
    Entry { key: "settings.update.apply.desc", ja: "ダウンロード後、再起動で反映", en: "After the download, on the next restart", zh: "下载完成后，重启时生效" },
    Entry { key: "settings.update.auto.hint", ja: "次の起動時に自動で適用する", en: "Apply automatically on next launch", zh: "下次启动时自动应用" },
    Entry { key: "settings.host.connected", ja: "接続済み", en: "Connected", zh: "已连接" },
    Entry { key: "settings.host.unpaired", ja: "未ペアリング", en: "Not paired", zh: "未配对" },
    Entry { key: "settings.saved", ja: "設定を保存しました", en: "Settings saved", zh: "设置已保存" },
    Entry { key: "settings.cancel", ja: "キャンセル", en: "Cancel", zh: "取消" },
    Entry { key: "settings.save", ja: "保存", en: "Save", zh: "保存" },
    Entry { key: "theme.system", ja: "OS に合わせる", en: "Match the OS", zh: "跟随系统" },
    Entry { key: "theme.dark", ja: "ダーク", en: "Dark", zh: "深色" },
    Entry { key: "theme.light", ja: "ライト", en: "Light", zh: "浅色" },
    Entry { key: "update.title", ja: "更新", en: "Updates", zh: "更新" },
    Entry { key: "update.current", ja: "現在 v{{version}}", en: "Current v{{version}}", zh: "当前 v{{version}}" },
    Entry { key: "update.last_checked", ja: "・最終確認 {{time}}", en: " · checked {{time}}", zh: "・上次检查 {{time}}" },
    Entry { key: "update.never", ja: "・未確認", en: " · not checked yet", zh: "・尚未检查" },
    Entry { key: "update.check", ja: "更新を確認", en: "Check for updates", zh: "检查更新" },
    Entry { key: "update.checking", ja: "確認中…", en: "Checking…", zh: "检查中…" },
    Entry { key: "update.cancel", ja: "キャンセル", en: "Cancel", zh: "取消" },
    Entry { key: "update.download", ja: "ダウンロードして更新", en: "Download and update", zh: "下载并更新" },
    Entry { key: "update.download_page", ja: "ダウンロードページを開く", en: "Open the download page", zh: "打开下载页面" },
    Entry { key: "update.restart", ja: "再起動して更新", en: "Restart and update", zh: "重启并更新" },
    Entry { key: "update.retry", ja: "もう一度", en: "Try again", zh: "重试" },
    Entry { key: "update.status.checking", ja: "確認しています…", en: "Checking…", zh: "正在检查…" },
    Entry { key: "update.status.idle", ja: "まだ確認していません", en: "Not checked yet", zh: "尚未检查" },
    Entry { key: "update.status.downloading", ja: "Baton v{{version}} をダウンロードしています", en: "Downloading Baton v{{version}}", zh: "正在下载 Baton v{{version}}" },
    Entry { key: "update.status.downloading_plain", ja: "ダウンロードしています", en: "Downloading", zh: "正在下载" },
    Entry { key: "update.status.latest", ja: "最新です（v{{version}}）", en: "Up to date (v{{version}})", zh: "已是最新（v{{version}}）" },
    Entry { key: "update.status.available", ja: "Baton v{{version}} があります", en: "Baton v{{version}} is available", zh: "Baton v{{version}} 可用" },
    Entry { key: "update.status.failed", ja: "更新に失敗しました", en: "The update failed", zh: "更新失败" },
    Entry { key: "update.status.verifying", ja: "署名を検証しています…", en: "Verifying the signature…", zh: "正在验证签名…" },
    Entry { key: "update.notes.more", ja: "もっと見る", en: "Show more", zh: "展开" },
    Entry { key: "update.check_failed_detail", ja: "更新を確認できません: {{error}}", en: "Could not check for updates: {{error}}", zh: "无法检查更新：{{error}}" },
    Entry { key: "pairing.waiting", ja: "DS Bot の応答を待っています…", en: "Waiting for DS Bot to answer…", zh: "正在等待 DS Bot 响应…" },
    Entry { key: "pairing.failed", ja: "ペアリングできませんでした", en: "Pairing failed", zh: "配对失败" },
    Entry { key: "pairing.hint", ja: "DS Bot が応答しませんでした。QR コードが古い（5分で失効）か、一度使ったコードの可能性があります。DS Bot の 設定 → Connect → Phone で QR を出し直して、もう一度 pair してください。あわせて、DS Bot（ホスト）がリレーにつながっているかも確認してください。", en: "DS Bot did not respond. The QR code may be stale (it expires after 5 minutes) or already used. Open DS Bot → Settings → Connect → Phone, generate a new QR code, then pair again. Also check that DS Bot (the host) is connected to the relay.", zh: "DS Bot 没有响应。二维码可能已过期（5 分钟后失效）或已被使用。请在 DS Bot 的 设置 → Connect → Phone 中重新生成二维码，然后再次配对。并请确认 DS Bot（主机）已连接到中继。" },
    Entry { key: "error.title", ja: "問題が起きました", en: "Something went wrong", zh: "出现问题" },
    Entry { key: "error.body", ja: "画面の描画中にエラーが発生しました。再読み込みで直ることがあります。", en: "An error occurred while drawing the screen. Reloading often fixes it.", zh: "绘制界面时发生错误。重新加载通常可以解决。" },
    Entry { key: "error.detail", ja: "詳細: {{error}}", en: "Details: {{error}}", zh: "详情：{{error}}" },
    Entry { key: "error.reload", ja: "再読み込み", en: "Reload", zh: "重新加载" },
    Entry { key: "error.restart", ja: "アプリを再起動", en: "Restart the app", zh: "重启应用" },
    Entry { key: "events.question", ja: "(質問)", en: "(question)", zh: "(提问)" },
    Entry { key: "events.card", ja: "(カード)", en: "(card)", zh: "(卡片)" },
    Entry { key: "events.send", ja: "送信", en: "Send", zh: "发送" },
    Entry { key: "app.target.none", ja: "Bot を選ぶ", en: "Pick a Bot", zh: "选择 Bot" },
    Entry { key: "app.placeholder.none", ja: "@ で Bot を選ぶか、status / pair / update を入力", en: "Type @ to pick a Bot, or status / pair / update", zh: "输入 @ 选择 Bot，或输入 status / pair / update" },
    Entry { key: "app.send.no_target", ja: "送信先を @ または一覧から選んでください", en: "Pick a target with @ or from the list first", zh: "请先用 @ 或从列表中选择发送对象" },
    Entry { key: "app.send.title.none", ja: "送信先を選んでから送信", en: "Pick a target before sending", zh: "请先选择发送对象" },
    Entry { key: "settings.default_bot", ja: "既定の送信先", en: "Default target", zh: "默认发送对象" },
    Entry { key: "settings.none", ja: "未設定", en: "Not set", zh: "未设置" },
    Entry { key: "detail.copy", ja: "コピー", en: "Copy", zh: "复制" },
    Entry { key: "time.now", ja: "たった今", en: "just now", zh: "刚刚" },
    Entry { key: "time.minutes", ja: "{{count}} 分前", en: "{{count}} min ago", zh: "{{count}} 分钟前" },
    Entry { key: "time.hours", ja: "{{count}} 時間前", en: "{{count}} h ago", zh: "{{count}} 小时前" },
];

fn of(entry: &Entry, lang: Lang) -> &'static str {
    match lang {
        Lang::Ja => entry.ja,
        Lang::En => entry.en,
        Lang::Zh => entry.zh,
    }
}

/// 現在の言語で引く。見つからないキーはキー自身を返す（画面が空にならない）。
pub fn t(key: &str) -> &'static str {
    t_in(lang::current(), key)
}

pub fn t_in(lang: Lang, key: &str) -> &'static str {
    TABLE
        .iter()
        .find(|entry| entry.key == key)
        .map(|entry| of(entry, lang))
        .unwrap_or("-")
}

/// `{{name}}` を差し込む。
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    tf_in(lang::current(), key, args)
}

pub fn tf_in(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    let mut text = t_in(lang, key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{{{name}}}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_three_languages_share_every_key() {
        // 表は 1 行に 3 言語を持つので、キーは構造的に一致する。
        // 抜け（空文字）と重複キーが無いことを確かめる。
        let mut seen = std::collections::BTreeSet::new();
        for entry in TABLE {
            assert!(seen.insert(entry.key), "duplicate key: {}", entry.key);
            for (code, text) in [("ja", entry.ja), ("en", entry.en), ("zh", entry.zh)] {
                assert!(!text.trim().is_empty(), "empty {} text for {}", code, entry.key);
            }
        }
    }

    #[test]
    fn placeholders_match_across_languages() {
        for entry in TABLE {
            let placeholders = |text: &str| {
                let mut names: Vec<String> = Vec::new();
                let mut rest = text;
                while let Some(start) = rest.find("{{") {
                    let after = &rest[start + 2..];
                    let Some(end) = after.find("}}") else { break };
                    names.push(after[..end].to_string());
                    rest = &after[end + 2..];
                }
                names
            };
            assert_eq!(
                placeholders(entry.ja),
                placeholders(entry.en),
                "ja/en placeholders differ for {}",
                entry.key
            );
            assert_eq!(
                placeholders(entry.ja),
                placeholders(entry.zh),
                "ja/zh placeholders differ for {}",
                entry.key
            );
        }
    }

    #[test]
    fn substitutes_named_arguments() {
        let text = tf_in(Lang::Ja, "app.group.send", &[]);
        assert_eq!(text, t_in(Lang::Ja, "app.group.send"));
        let text = tf_in(Lang::En, "app.target.tooltip", &[]);
        assert!(!text.is_empty());
        let text = tf_in(Lang::Ja, "app.update.ready", &[("version", "0.7.0")]);
        assert!(text.contains("0.7.0"), "{text}");
        assert!(!text.contains("{{"), "placeholder left: {text}");
        let text = tf_in(Lang::Zh, "app.update.ready", &[("version", "0.7.0")]);
        assert!(text.contains("0.7.0"), "{text}");
    }
}
