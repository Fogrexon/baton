//! 回答カード（単一選択 / 複数選択 / 自由記述）と show_view のフォーム。

use baton::cards::{
    CardAction, Cards, ChoiceOption, FormField, FormSpec, InputSpec, OptionItem, QuestionCard,
    ViewCard,
};
use serde_json::json;

use egui_kittest::kittest::Queryable;

use crate::model::Detail;
use crate::ui::{Screen, UiAction};

use super::support::Fixture;

fn question(id: &str, multi: bool, custom: bool) -> QuestionCard {
    QuestionCard {
        session_id: "sess".to_string(),
        id: id.to_string(),
        bot: "秘書".to_string(),
        question: "どちらにしますか".to_string(),
        detail: Some("詳しくはこちら".to_string()),
        options: vec![
            OptionItem {
                label: "はい".to_string(),
                description: None,
            },
            OptionItem {
                label: "いいえ".to_string(),
                description: None,
            },
        ],
        multi_select: multi,
        allow_custom: custom,
    }
}

fn tall_with_bots() -> Fixture {
    let mut fixture = Fixture::new_sized(super::support::config(None), 800.0, 1400.0);
    fixture.set_bots(&["秘書"]);
    fixture.refresh();
    fixture
}

fn open(fixture: &mut Fixture, cards: Cards) {
    fixture.event(baton::worker::Event::Cards(cards));
    fixture.refresh();
}

#[test]
fn a_single_choice_answers_immediately() {
    let mut fixture = Fixture::with_bots(&["秘書"]);
    open(
        &mut fixture,
        Cards {
            questions: vec![question("q-1", false, false)],
            views: Vec::new(),
        },
    );
    fixture.click_row("cmd-row:Card:q-1");
    assert!(matches!(fixture.screen(), Screen::Detail(Detail::Question(_))));

    fixture.click("はい");
    let actions = fixture.take_actions();
    assert!(
        matches!(
            actions.as_slice(),
            [UiAction::AnswerQuestion { selected, custom, .. }]
                if selected == &vec!["はい".to_string()] && custom.is_empty()
        ),
        "単一選択の回答が出ない: {actions:?}"
    );
    assert_eq!(fixture.screen(), Screen::Palette, "答えたら一覧へ戻る");
}

#[test]
fn a_multi_choice_toggles_and_submits() {
    let mut fixture = Fixture::with_bots(&["秘書"]);
    open(
        &mut fixture,
        Cards {
            questions: vec![question("q-2", true, false)],
            views: Vec::new(),
        },
    );
    fixture.click_row("cmd-row:Card:q-2");

    fixture.click("☐ はい");
    fixture.click("☐ いいえ");
    assert_eq!(fixture.model().question.selected.len(), 2);

    // もう一度押すと外れる。
    fixture.click("☑ はい");
    assert_eq!(fixture.model().question.selected, vec!["いいえ".to_string()]);

    fixture.click("選択したものを送信（1）");
    let actions = fixture.take_actions();
    assert!(
        matches!(
            actions.as_slice(),
            [UiAction::AnswerQuestion { selected, .. }] if selected == &vec!["いいえ".to_string()]
        ),
        "複数選択の回答が出ない: {actions:?}"
    );
}

#[test]
fn free_text_is_sent_with_the_question() {
    let mut fixture = Fixture::with_bots(&["秘書"]);
    open(
        &mut fixture,
        Cards {
            questions: vec![question("q-3", false, true)],
            views: Vec::new(),
        },
    );
    fixture.click_row("cmd-row:Card:q-3");

    {
        let label = fixture.harness.get_by_label("自由記述");
        label.focus();
        label.type_text("あとで");
        fixture.refresh();
    }

    fixture.click("自由記述で送信");
    let actions = fixture.take_actions();
    assert!(
        matches!(
            actions.as_slice(),
            [UiAction::AnswerQuestion { custom, selected, .. }]
                if custom == "あとで" && selected.is_empty()
        ),
        "自由記述の回答が出ない: {actions:?}"
    );
}

#[test]
fn enter_on_a_multi_choice_without_a_selection_does_not_send() {
    let mut fixture = Fixture::with_bots(&["秘書"]);
    open(
        &mut fixture,
        Cards {
            questions: vec![question("q-4", true, false)],
            views: Vec::new(),
        },
    );
    fixture.click_row("cmd-row:Card:q-4");
    fixture.press(egui::Key::Enter);

    assert!(fixture.actions().is_empty(), "未選択で送ってはいけない");
    assert!(fixture.screen() != Screen::Palette, "詳細に留まる");
}

fn view_card() -> ViewCard {
    ViewCard {
        session_id: "sess".to_string(),
        id: "v-1".to_string(),
        bot: "秘書".to_string(),
        title: "予定を入れる".to_string(),
        notes: vec!["内容を確認してください".to_string()],
        actions: vec![
            CardAction {
                label: "送信".to_string(),
                action: "submit".to_string(),
                values: json!({}),
            },
            CardAction {
                label: "別の日に".to_string(),
                action: "other-day".to_string(),
                values: json!({ "day": "next" }),
            },
        ],
        inputs: vec![
            InputSpec::Slider {
                id: "level".to_string(),
                label: "レベル".to_string(),
                min: 0.0,
                max: 10.0,
                step: Some(1.0),
                value: 5.0,
                unit: None,
            },
            InputSpec::Number {
                id: "count".to_string(),
                label: "人数".to_string(),
                min: Some(1.0),
                max: Some(20.0),
                step: Some(1.0),
                value: 2.0,
                unit: None,
            },
            InputSpec::Choice {
                id: "color".to_string(),
                label: "色".to_string(),
                options: vec![
                    ChoiceOption {
                        label: "赤".to_string(),
                        value: "red".to_string(),
                    },
                    ChoiceOption {
                        label: "青".to_string(),
                        value: "blue".to_string(),
                    },
                ],
                value: "red".to_string(),
            },
            InputSpec::Toggle {
                id: "all_day".to_string(),
                label: "終日".to_string(),
                value: false,
            },
        ],
        form: Some(FormSpec {
            action: "form-submit".to_string(),
            submit_label: "フォームを送る".to_string(),
            cancel_label: "やめる".to_string(),
            fields: vec![
                FormField {
                    id: "title".to_string(),
                    label: "題名".to_string(),
                    placeholder: Some("会議の名前".to_string()),
                    value: String::new(),
                    multiline: false,
                    read_only: false,
                },
                FormField {
                    id: "notes".to_string(),
                    label: "メモ".to_string(),
                    placeholder: None,
                    value: String::new(),
                    multiline: true,
                    read_only: false,
                },
                FormField {
                    id: "fixed".to_string(),
                    label: "固定".to_string(),
                    placeholder: None,
                    value: "変えられない".to_string(),
                    multiline: false,
                    read_only: true,
                },
            ],
        }),
    }
}

#[test]
fn the_view_form_renders_every_kind_of_input() {
    let mut fixture = tall_with_bots();
    open(
        &mut fixture,
        Cards {
            questions: Vec::new(),
            views: vec![view_card()],
        },
    );
    fixture.click_row("cmd-row:Card:v-1");
    assert!(matches!(fixture.screen(), Screen::Detail(Detail::View(_))));

    // 入力の種類が AccessKit に見えている（slider / number / choice / toggle）。
    for role in [
        egui::accesskit::Role::Slider,
        egui::accesskit::Role::SpinButton,
        egui::accesskit::Role::ComboBox,
        egui::accesskit::Role::CheckBox,
    ] {
        assert!(fixture.has_role(role), "{role:?} が画面に無い");
    }
    // ボタンも出ている。
    fixture.harness.get_by_label("別の日に");
    fixture.harness.get_by_label("フォームを送る");

    // トグルを押すと入力の値が変わる（AccessKit の CheckBox 経由）。
    fixture.click_checkbox("終日");
    assert_eq!(fixture.model().view.inputs["all_day"], json!(true));
}

#[test]
fn the_view_form_submits_what_was_typed() {
    let mut fixture = tall_with_bots();
    open(
        &mut fixture,
        Cards {
            questions: Vec::new(),
            views: vec![view_card()],
        },
    );
    fixture.click_row("cmd-row:Card:v-1");

    // 題名（1 行）とメモ（複数行）に打つ。
    {
        let field = fixture.harness.get_by_label("題名");
        field.focus();
        field.type_text("定例");
        fixture.refresh();
    }
    {
        let field = fixture.harness.get_by_label("メモ");
        field.focus();
        field.type_text("議題あり");
        fixture.refresh();
    }

    fixture.click("フォームを送る");
    let actions = fixture.take_actions();
    match actions.as_slice() {
        [UiAction::AnswerView {
            action, values, ..
        }] => {
            assert_eq!(action, "form-submit");
            assert_eq!(values["title"], json!("定例"));
            assert_eq!(values["notes"], json!("議題あり"));
            assert_eq!(values["fixed"], json!("変えられない"), "readOnly は初期値");
        }
        other => panic!("フォームの送信が出ない: {other:?}"),
    }
    assert_eq!(fixture.screen(), Screen::Palette);
}

#[test]
fn a_secondary_action_sends_with_the_inputs() {
    // 入力もフォームも無い小さなカードなら、2 つ目のボタンまで画面に収まる。
    let mut fixture = tall_with_bots();
    let mut card = view_card();
    card.inputs.clear();
    card.form = None;
    open(
        &mut fixture,
        Cards {
            questions: Vec::new(),
            views: vec![card],
        },
    );
    fixture.click_row("cmd-row:Card:v-1");

    fixture.click("別の日に");
    let actions = fixture.take_actions();
    match actions.as_slice() {
        [UiAction::AnswerView {
            action, values, ..
        }] => {
            assert_eq!(action, "other-day");
            assert_eq!(values["day"], json!("next"));
        }
        other => panic!("ボタンの回答が出ない: {other:?}"),
    }
}
