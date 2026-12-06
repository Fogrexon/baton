//! 返信詳細（Markdown の描画と選択コピー）。

use egui_kittest::kittest::Queryable;

use crate::model::Detail;
use crate::ui::{Screen, UiAction};

use super::support::Fixture;

fn open_reply(fixture: &mut Fixture, text: &str) {
    fixture.model_mut().push_reply(
        "alice".to_string(),
        text.to_string(),
        std::time::UNIX_EPOCH,
    );
    fixture.refresh();
    fixture.click_row("cmd-row:Reply:1");
    assert!(matches!(fixture.screen(), Screen::Detail(Detail::Reply(_))));
}

#[test]
fn markdown_is_rendered_not_shown_raw() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    open_reply(
        &mut fixture,
        "# 見出し\n\n**太字** と `code` と [link](https://example.com)",
    );

    // リンクは AccessKit のノードになる（Markdown が解釈されている証拠）。
    assert!(
        fixture.shows("link"),
        "リンクが描画されていない: {:?}",
        fixture.labels()
    );
    // 生の記法（`#` や `**`）はノードとしては出ない。
    assert!(
        !fixture.shows("**太字**"),
        "Markdown が生のまま出ている: {:?}",
        fixture.labels()
    );
    // 本文そのものは詳細の状態が持っている。
    match fixture.screen() {
        crate::ui::Screen::Detail(Detail::Reply(reply)) => {
            assert!(reply.text.contains("**太字**"));
        }
        other => panic!("返信の詳細ではない: {other:?}"),
    }
}

#[test]
fn the_copy_button_asks_for_the_whole_text() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    open_reply(&mut fixture, "コピーする本文");

    fixture.click("コピー");
    let actions = fixture.take_actions();
    assert!(
        matches!(actions.as_slice(), [UiAction::Copy(text)] if text == "コピーする本文"),
        "コピーの操作が出ない: {actions:?}"
    );
}

#[test]
fn the_reply_header_shows_the_bot_and_the_back_button() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    open_reply(&mut fixture, "本文");

    fixture.harness.get_by_label("コピー");
    fixture.click("← 戻る");
    assert_eq!(fixture.screen(), Screen::Palette);
}
