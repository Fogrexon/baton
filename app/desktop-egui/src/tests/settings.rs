//! 設定画面（下書き → 保存、未設定の扱い、言語の即時切替）。
//!
//! 設定は縦に長いので、スクロールせずに全部見える大きさの画面で始める。
//! 文字そのものは AccessKit に載らない（`ui.label` は静的なので）ため、
//! 「何が操作できるか」を役割で、値は `draft` で確かめる。

use egui_kittest::kittest::Queryable;

use crate::ui::UiAction;

use super::support::{config, Fixture};

fn open(fixture: &mut Fixture) {
    let config = config(None);
    fixture.model_mut().open_settings_with(&config);
    fixture.refresh();
}

fn tall() -> Fixture {
    let mut fixture = Fixture::new_sized(config(None), 800.0, 1400.0);
    fixture.set_bots(&["alice", "bob"]);
    fixture.refresh();
    fixture
}

#[test]
fn every_kind_of_control_is_on_screen() {
    let mut fixture = tall();
    open(&mut fixture);

    // ホットキー・監視する Bot・既定の送信先・テーマ・言語 = コンボ 5 つ。
    assert!(
        fixture
            .harness
            .get_all_by_role(egui::accesskit::Role::ComboBox)
            .count()
            >= 5,
        "設定のコンボが足りない"
    );
    // 自動起動・更新の自動確認・更新の自動適用 = スイッチ 3 つ。
    assert!(
        fixture
            .harness
            .get_all_by_role(egui::accesskit::Role::CheckBox)
            .count()
            >= 3,
        "設定のスイッチが足りない"
    );
    // 保存とキャンセル。
    fixture.harness.get_by_label("保存");
    fixture.harness.get_by_label("キャンセル");
    // 戻る（ヘッダー）。
    fixture.harness.get_by_label("← 戻る");
}

#[test]
fn the_bot_fields_can_be_unset() {
    let mut fixture = tall();
    open(&mut fixture);

    assert!(fixture.model().draft.watch_bot.is_none());
    assert!(fixture.model().draft.default_bot.is_none());
    // コンボの名前は「欄の名前: 選択中」。
    fixture
        .harness
        .get_by_label("監視する Bot（着信通知）: 未設定");
    fixture.harness.get_by_label("既定の送信先: 未設定");
}

#[test]
fn saving_writes_the_draft() {
    let mut fixture = tall();
    open(&mut fixture);
    assert_eq!(fixture.model().draft.theme, "system");

    // 画面上部のテーマを変える（下書きだけが変わる）。
    fixture.click("テーマ: OS に合わせる");
    fixture.click("ダーク");
    assert_eq!(fixture.model().draft.theme, "dark", "下書きが変わる");
    assert!(fixture.actions().is_empty(), "保存するまで外へ出さない");

    fixture.click("保存");
    let actions = fixture.take_actions();
    match actions.as_slice() {
        [UiAction::SaveSettings(draft)] => {
            assert_eq!(draft.theme, "dark", "保存するのは下書きの値");
        }
        other => panic!("保存の操作が出ない: {other:?}"),
    }
}

#[test]
fn cancel_throws_the_draft_away() {
    let mut fixture = tall();
    open(&mut fixture);
    fixture.click("テーマ: OS に合わせる");
    fixture.click("ダーク");
    assert_eq!(fixture.model().draft.theme, "dark");

    fixture.click("キャンセル");
    assert!(
        fixture.actions().is_empty(),
        "キャンセルで保存してはいけない: {:?}",
        fixture.actions()
    );

    // 開き直すと保存済み（= 元の値）に戻る。
    open(&mut fixture);
    assert_eq!(fixture.model().draft.theme, "system");
}

#[test]
fn the_language_switches_immediately() {
    let mut fixture = tall();
    open(&mut fixture);
    assert_eq!(fixture.model().draft.language, "auto");

    // 言語のコンボを開いて English を選ぶ。
    fixture.click("言語: OS に合わせる");
    fixture.click("English");

    assert_eq!(fixture.model().draft.language, "en");
    let actions = fixture.take_actions();
    assert!(
        matches!(actions.as_slice(), [UiAction::SetLanguage(code)] if code == "en"),
        "言語の即時保存が出ない: {actions:?}"
    );
}

#[test]
fn the_three_languages_are_listed() {
    let mut fixture = tall();
    open(&mut fixture);
    fixture.click("言語: OS に合わせる");
    for label in ["日本語", "English", "简体中文"] {
        fixture.harness.get_by_label(label);
    }
}

#[test]
fn switching_the_language_changes_the_rendered_labels() {
    // アプリは SetLanguage を受けてから文言を作り直す。ここでは同じ効果を直接確かめる。
    let mut fixture = tall();
    open(&mut fixture);
    fixture.harness.get_by_label("キャンセル");

    baton::lang::set_override(Some(baton::lang::Lang::En));
    fixture.model_mut().set_language("en");
    fixture.refresh();
    fixture.harness.get_by_label("Cancel");
    assert!(
        fixture.harness.query_by_label("キャンセル").is_none(),
        "英語なのに日本語のボタンが残っている"
    );

    baton::lang::set_override(Some(baton::lang::Lang::Zh));
    fixture.model_mut().set_language("zh");
    fixture.refresh();
    fixture.harness.get_by_label("取消");

    baton::lang::set_override(Some(baton::lang::Lang::Ja));
}
