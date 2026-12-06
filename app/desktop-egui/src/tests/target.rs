//! 送信先の仕様（`@` / Tab は保存しない、成功で既定へ戻る、失敗では戻らない）。

use std::time::SystemTime;

use baton::worker::Event;

use crate::ui::UiAction;

use super::support::{config, Fixture};

#[test]
fn tab_target_returns_to_the_default_after_a_successful_send() {
    // 既定の送信先が無い状態で、Tab 補完した宛先に送る。
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);
    fixture.type_input("@bob");
    fixture.press(egui::Key::Tab);
    assert_eq!(fixture.input(), "@bob ", "1 件に確定する");
    assert_eq!(fixture.default_bot(), None, "Tab は既定に保存しない");

    // Tab の後はカーソル位置が定まらないので、本文は直接足す（入力そのものは上の段で見た）。
    fixture.model_mut().input.push_str("hello");
    fixture.press(egui::Key::Enter);
    assert!(
        matches!(fixture.take_actions().as_slice(), [UiAction::Send(text)] if text == "@bob hello"),
        "Tab で選んだ宛先に送る"
    );
    assert!(fixture.model().pending_send, "返信待ちになる");

    fixture.event(Event::Reply {
        bot: "bob".to_string(),
        text: "了解".to_string(),
    });
    fixture.refresh();

    assert_eq!(fixture.default_bot(), None, "成功しても既定は変わらない");
    assert_eq!(fixture.target(), None);
    assert!(!fixture.model().pending_send);
}

#[test]
fn a_failed_send_keeps_the_temporary_target() {
    let mut fixture = Fixture::with_bots_and_default(&["alice", "bob"], "alice");
    // `@` の候補から「今回だけ」の宛先にする。
    fixture.type_input("@bob");
    fixture.click_row("cmd-row:Bot:bob");
    assert_eq!(fixture.target().as_deref(), Some("bob"));
    assert_eq!(fixture.default_bot().as_deref(), Some("alice"));
    fixture.take_actions();
    fixture.type_input("hello");
    fixture.press(egui::Key::Enter);

    fixture.event(Event::Error("接続できません".to_string()));
    fixture.refresh();

    assert_eq!(
        fixture.target().as_deref(),
        Some("bob"),
        "失敗したら同じ宛先に送り直せるよう残す"
    );
    assert_eq!(fixture.default_bot().as_deref(), Some("alice"));
    assert!(!fixture.model().pending_send);
}

#[test]
fn a_bare_done_does_not_restore_the_target() {
    let mut fixture = Fixture::with_bots_and_default(&["alice", "bob"], "alice");
    fixture.type_input("@bob");
    fixture.click_row("cmd-row:Bot:bob");
    fixture.take_actions();
    fixture.type_input("status");
    fixture.press(egui::Key::Enter);
    fixture.event(Event::Done);
    fixture.refresh();

    assert_eq!(
        fixture.target().as_deref(),
        Some("bob"),
        "返信を伴わない完了では戻さない"
    );
}

#[test]
fn make_target_saves_the_setting_and_the_target() {
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);
    // 一覧の Bot 行（= 「送信先にする」）を押す。
    fixture.click_row("cmd-row:Bot:bob");

    assert_eq!(fixture.target().as_deref(), Some("bob"));
    assert_eq!(fixture.default_bot().as_deref(), Some("bob"));
    let actions = fixture.take_actions();
    assert!(
        matches!(actions.as_slice(), [UiAction::SelectDefaultBot(name)] if name == "bob"),
        "設定の保存が出ない: {actions:?}"
    );

}

#[test]
fn the_mention_row_and_the_list_row_both_say_what_they_do() {
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);

    // `@` の候補は「今回だけ」。
    fixture.type_input("@b");
    let mention = fixture.row_keys();
    assert_eq!(mention, vec!["cmd-row:Bot:bob".to_string()]);
    fixture.press(egui::Key::Escape);

    // 一覧の Bot 行は既定を書き換える。AccessKit のラベルに説明が入っている。
    fixture.model_mut().input.clear();
    fixture.refresh();
    let labels = fixture.labels();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("alice") && label.contains("送信先にする")),
        "「送信先にする」の説明が出ていない: {labels:?}"
    );
}

#[test]
fn sending_from_the_settings_default_does_not_create_a_pending_restore() {
    let mut fixture = Fixture::with_bots_and_default(&["alice"], "alice");
    assert_eq!(fixture.target().as_deref(), Some("alice"));

    fixture.type_input("hello");
    fixture.press(egui::Key::Enter);
    fixture.event(Event::Reply {
        bot: "alice".to_string(),
        text: "了解".to_string(),
    });
    fixture.refresh();

    assert_eq!(fixture.target().as_deref(), Some("alice"));
    assert_eq!(fixture.default_bot().as_deref(), Some("alice"));
    let _ = SystemTime::now();
}
