//! コマンドパレット: 入力・↑↓・Enter・Esc・`@` 補完・Tab 補完。

use crate::ui::{Screen, UiAction};

use super::support::{config, Fixture};

fn bots() -> Vec<&'static str> {
    vec!["alice", "alina", "bob"]
}

#[test]
fn typing_fills_the_input_and_shows_the_send_row() {
    let mut fixture = Fixture::with_bots_and_default(&bots(), "alice");
    fixture.type_input("hello");

    assert_eq!(fixture.input(), "hello");
    assert_eq!(fixture.input_value(), "hello");
    assert!(fixture
        .row_keys()
        .iter()
        .any(|key| key == "cmd-row:Send:send"));
    assert!(fixture.actions().is_empty());
}

#[test]
fn enter_sends_to_the_target_and_clears_the_input() {
    let mut fixture = Fixture::with_bots_and_default(&bots(), "alice");
    fixture.type_input("hello");
    fixture.press(egui::Key::Enter);

    assert_eq!(fixture.input(), "");
    let actions = fixture.take_actions();
    // 送信先は入力の先頭に付く（`@alice hello`）。
    assert!(
        matches!(actions.as_slice(), [UiAction::Send(text)] if text == "@alice hello"),
        "Send が出ない: {actions:?}"
    );
}

#[test]
fn enter_without_a_target_shows_the_reason_instead_of_sending() {
    let mut fixture = Fixture::with_bots(&bots());
    fixture.type_input("hello");
    fixture.press(egui::Key::Enter);

    assert!(fixture.actions().is_empty(), "送信先なしで送ってはいけない");
    assert_eq!(fixture.input(), "");
    assert!(fixture.model().status.contains("送信先"));
}

#[test]
fn arrows_move_the_selection() {
    let mut fixture = Fixture::with_bots(&bots());
    fixture.model_mut().push_reply(
        "alice".to_string(),
        "1 つめ".to_string(),
        std::time::UNIX_EPOCH,
    );
    fixture.model_mut().push_reply(
        "bob".to_string(),
        "2 つめ".to_string(),
        std::time::UNIX_EPOCH,
    );
    fixture.refresh();
    fixture.take_actions();

    let last = fixture.row_keys().len() - 1;
    assert!(last >= 1, "行が足りない: {last}");
    assert_eq!(fixture.model().selected, Some(0));
    for step in 1..=last {
        fixture.press(egui::Key::ArrowDown);
        assert_eq!(fixture.model().selected, Some(step));
    }
    // 端では折り返す（Tauri 版と同じ）。
    fixture.press(egui::Key::ArrowDown);
    assert_eq!(fixture.model().selected, Some(0), "末尾の次は先頭");
    fixture.press(egui::Key::ArrowUp);
    assert_eq!(fixture.model().selected, Some(last), "先頭の前は末尾");
}

#[test]
fn escape_hides_the_palette_and_backs_out_of_a_detail() {
    let mut fixture = Fixture::with_bots(&bots());
    fixture.press(egui::Key::Escape);
    assert!(
        matches!(fixture.take_actions().as_slice(), [UiAction::Hide]),
        "Esc で隠れない"
    );

    fixture
        .model_mut()
        .open_settings_with(&config(Some("alice")));
    fixture.refresh();
    assert_eq!(fixture.screen(), Screen::Settings);
    fixture.press(egui::Key::Escape);
    assert_eq!(fixture.screen(), Screen::Palette);
}

#[test]
fn mention_lists_only_the_bots_and_enter_picks_a_temporary_target() {
    let mut fixture = Fixture::with_bots_and_default(&bots(), "alice");
    fixture.type_input("@bo");

    let keys = fixture.row_keys();
    assert_eq!(keys, vec!["cmd-row:Bot:bob".to_string()], "候補だけ出る");

    fixture.press(egui::Key::Enter);
    assert_eq!(fixture.target().as_deref(), Some("bob"));
    assert_eq!(fixture.input(), "");
    assert_eq!(
        fixture.default_bot().as_deref(),
        Some("alice"),
        "@ で選んだ宛先は既定に保存しない"
    );
}

#[test]
fn tab_completes_a_single_candidate() {
    let mut fixture = Fixture::with_bots(&bots());
    fixture.type_input("@bo");
    fixture.press(egui::Key::Tab);

    assert_eq!(fixture.input(), "@bob ");
    assert_eq!(
        fixture.default_bot(),
        None,
        "Tab で確定した宛先は既定に保存しない"
    );
    assert!(fixture.actions().is_empty(), "Tab は送信しない");
}

#[test]
fn tab_expands_to_the_common_prefix() {
    // alice / alina は "ali" まで共通。
    let mut fixture = Fixture::with_bots(&bots());
    fixture.type_input("@a");
    fixture.press(egui::Key::Tab);

    assert_eq!(fixture.input(), "@ali");
    assert_eq!(fixture.default_bot(), None);
}

#[test]
fn tab_cycles_through_the_candidates() {
    let mut fixture = Fixture::with_bots(&bots());
    fixture.type_input("@ali");
    fixture.press(egui::Key::Tab);
    assert_eq!(fixture.input(), "@alice");

    fixture.press(egui::Key::Tab);
    assert_eq!(fixture.input(), "@alina");

    fixture.press(egui::Key::Tab);
    assert_eq!(fixture.input(), "@alice", "巡回する");
    assert_eq!(fixture.default_bot(), None);
}

#[test]
fn tab_without_candidates_keeps_the_input() {
    let mut fixture = Fixture::with_bots(&bots());
    fixture.type_input("@zzz");
    fixture.press(egui::Key::Tab);

    assert_eq!(fixture.input(), "@zzz");
    assert_eq!(fixture.default_bot(), None);
}

#[test]
fn tab_without_a_mention_is_left_to_the_ui() {
    let mut fixture = Fixture::with_bots(&bots());
    fixture.type_input("hello");
    fixture.press(egui::Key::Tab);

    assert_eq!(fixture.input(), "hello", "候補が無いときは Tab を奪わない");
}

#[test]
fn mention_cycle_is_dropped_when_the_input_changes() {
    let mut fixture = Fixture::with_bots(&bots());
    fixture.type_input("@ali");
    fixture.press(egui::Key::Tab);
    assert_eq!(fixture.input(), "@alice");

    fixture.type_input("x");
    assert!(fixture.model().mention_cycle.is_none(), "巡回の状態は捨てる");
}
