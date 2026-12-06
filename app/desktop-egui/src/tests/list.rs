//! 一覧（回答待ち / 返信 / Bot / 操作）と、選択・Enter・クリックでの遷移。

use baton::cards::{Cards, OptionItem, QuestionCard};

use crate::model::Detail;
use crate::ui::{Screen, UiAction};

use super::support::Fixture;

fn question(id: &str) -> QuestionCard {
    QuestionCard {
        session_id: "sess".to_string(),
        id: id.to_string(),
        bot: "秘書".to_string(),
        question: format!("{id} の質問"),
        detail: None,
        options: vec![OptionItem {
            label: "はい".to_string(),
            description: None,
        }],
        multi_select: false,
        allow_custom: false,
    }
}

#[test]
fn every_group_shows_its_rows() {
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);
    fixture.event(baton::worker::Event::Cards(Cards {
        questions: vec![question("q-1")],
        views: Vec::new(),
    }));
    fixture.model_mut().push_reply(
        "alice".to_string(),
        "返信です".to_string(),
        std::time::UNIX_EPOCH,
    );
    fixture.model_mut().input = "hello".to_string();
    fixture.refresh();

    let keys = fixture.row_keys();
    assert!(keys.contains(&"cmd-row:Send:send".to_string()), "{keys:?}");
    assert!(keys.contains(&"cmd-row:Card:q-1".to_string()), "{keys:?}");
    assert!(keys.contains(&"cmd-row:Reply:1".to_string()), "{keys:?}");
    assert!(
        keys.iter().any(|key| key.starts_with("cmd-row:Action:")),
        "操作の行が無い: {keys:?}"
    );
}

#[test]
fn mention_rows_replace_the_list() {
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);
    fixture.event(baton::worker::Event::Cards(Cards {
        questions: vec![question("q-1")],
        views: Vec::new(),
    }));
    fixture.type_input("@");

    let keys = fixture.row_keys();
    assert!(keys.iter().all(|key| key.starts_with("cmd-row:Bot:")), "{keys:?}");
    assert_eq!(keys.len(), 2);
}

#[test]
fn enter_opens_the_question_card() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    fixture.event(baton::worker::Event::Cards(Cards {
        questions: vec![question("q-1")],
        views: Vec::new(),
    }));
    fixture.refresh();

    // 回答待ちの行は先頭（送信行が無いので selected = 0）。
    assert_eq!(fixture.model().selected, Some(0));
    fixture.press(egui::Key::Enter);

    match fixture.screen() {
        Screen::Detail(Detail::Question(card)) => assert_eq!(card.id, "q-1"),
        other => panic!("質問の詳細に入らない: {other:?}"),
    }
}

#[test]
fn clicking_a_reply_row_opens_the_reply() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    fixture.model_mut().push_reply(
        "alice".to_string(),
        "返信の本文".to_string(),
        std::time::UNIX_EPOCH,
    );
    fixture.refresh();

    fixture.click_row("cmd-row:Reply:1");
    match fixture.screen() {
        Screen::Detail(Detail::Reply(reply)) => assert_eq!(reply.bot, "alice"),
        other => panic!("返信の詳細に入らない: {other:?}"),
    }
}

#[test]
fn clicking_a_bot_row_sets_the_target_for_this_send_only() {
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);
    fixture.type_input("@b");
    fixture.click_row("cmd-row:Bot:bob");

    assert_eq!(fixture.target().as_deref(), Some("bob"));
    assert_eq!(fixture.default_bot(), None, "一覧の @ 候補は保存しない");
}

/// 下の方の行はスクロールで隠れるので、↑↓ で選んで Enter（Tauri 版と同じ操作）。
fn select_and_enter(fixture: &mut Fixture, key: &str) {
    let index = fixture
        .row_keys()
        .iter()
        .position(|item| item == key)
        .unwrap_or_else(|| panic!("{key} が一覧に無い: {:?}", fixture.row_keys()));
    let current = fixture.model().selected.unwrap_or(0);
    let steps = (index + fixture.row_keys().len() - current) % fixture.row_keys().len();
    for _ in 0..steps {
        fixture.press(egui::Key::ArrowDown);
    }
    assert_eq!(fixture.model().selected, Some(index));
    fixture.press(egui::Key::Enter);
}

#[test]
fn the_settings_action_opens_settings() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    select_and_enter(&mut fixture, "cmd-row:Action:settings");

    assert!(
        matches!(fixture.take_actions().as_slice(), [UiAction::OpenSettings]),
        "設定を開かない"
    );
}

#[test]
fn the_status_action_runs_it() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    select_and_enter(&mut fixture, "cmd-row:Action:status");

    assert!(
        matches!(fixture.take_actions().as_slice(), [UiAction::Send(text)] if text == "status"),
        "status を送らない"
    );
}

#[test]
fn the_quit_action_quits() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    select_and_enter(&mut fixture, "cmd-row:Action:quit");
    assert!(matches!(fixture.take_actions().as_slice(), [UiAction::Quit]));
}
