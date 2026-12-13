//! ボタンの中の文字の位置（左右・上下の余白）を測る。
//!
//! 各画面を描いたあと、AccessKit のボタン矩形と、その中に描かれた文字
//! （`FullOutput.shapes` の `Shape::Text`）の矩形を比べる。文字がボタンの
//! 片側へ寄っていれば、左右の余白の差として出る。
//!
//! 一覧の行（`[cmd-row:…]`）は「行全体」がボタンで、文字は行の左に寄せる
//! 決まりなので対象外。ここで見るのは押せるボタン（`Button` / `add_enabled`）。

use egui::accesskit::Role;
use egui::epaint::Shape;
use egui_kittest::kittest::{NodeT, Queryable};

use super::support::Fixture;

/// 1 つのボタンの実測値（すべて画面の論理座標）。
#[derive(Clone, Debug)]
pub struct ButtonMetric {
    pub label: String,
    pub rect: egui::Rect,
    pub text: Option<egui::Rect>,
}

impl ButtonMetric {
    pub fn left(&self) -> f32 {
        self.text.map_or(0.0, |text| text.left() - self.rect.left())
    }

    pub fn right(&self) -> f32 {
        self.text.map_or(0.0, |text| self.rect.right() - text.right())
    }

    pub fn top(&self) -> f32 {
        self.text.map_or(0.0, |text| text.top() - self.rect.top())
    }

    pub fn bottom(&self) -> f32 {
        self.text.map_or(0.0, |text| self.rect.bottom() - text.bottom())
    }

    pub fn horizontal_gap(&self) -> f32 {
        (self.left() - self.right()).abs()
    }

    pub fn vertical_gap(&self) -> f32 {
        (self.top() - self.bottom()).abs()
    }
}

impl std::fmt::Display for ButtonMetric {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:>24} rect=({:.1},{:.1})-({:.1},{:.1}) text={} l={:.1} r={:.1} t={:.1} b={:.1}",
            format!("{:?}", self.label),
            self.rect.left(),
            self.rect.top(),
            self.rect.right(),
            self.rect.bottom(),
            match self.text {
                Some(text) => format!(
                    "({:.1},{:.1})-({:.1},{:.1})",
                    text.left(),
                    text.top(),
                    text.right(),
                    text.bottom()
                ),
                None => "<none>".to_string(),
            },
            self.left(),
            self.right(),
            self.top(),
            self.bottom(),
        )
    }
}

fn collect_texts(shape: &Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        Shape::Text(text) => out.push((
            text.galley.text().to_string(),
            egui::Rect::from_min_size(text.pos, text.galley.size()),
        )),
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_texts(shape, out);
            }
        }
        _ => {}
    }
}

/// 描いたフレームに含まれる文字の矩形（文字そのもの、余白は含まない）。
pub(crate) fn text_rects(fixture: &Fixture) -> Vec<(String, egui::Rect)> {
    let mut texts = Vec::new();
    for clipped in &fixture.harness.output().shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    texts
}

/// 画面に出ているボタンの実測値（一覧の行は除く）。
pub fn button_metrics(fixture: &Fixture) -> Vec<ButtonMetric> {
    let texts = text_rects(fixture);
    let mut metrics = Vec::new();
    for node in fixture
        .harness
        .get_all_by(|node| node.role() == Role::Button)
    {
        let label = node.accesskit_node().label().unwrap_or_default();
        if label.contains("[cmd-row:") {
            continue;
        }
        let rect = node.rect();
        // ボタンの中に描かれた文字だけを拾う（複数あるときは和を取る）。
        let mut inside: Option<egui::Rect> = None;
        for (_, text) in &texts {
            if rect.expand(1.0).contains_rect(*text) {
                inside = Some(match inside {
                    Some(union) => union.union(*text),
                    None => *text,
                });
            }
        }
        metrics.push(ButtonMetric {
            label,
            rect,
            text: inside,
        });
    }
    metrics
}

/// 実測値を表にして返し、ずれているものをまとめる。
pub fn assert_buttons_centered(fixture: &Fixture, screen: &str) -> Vec<ButtonMetric> {
    let metrics = button_metrics(fixture);
    assert!(
        !metrics.is_empty(),
        "{screen}: ボタンが 1 つも見つからない（計測できていない）"
    );
    let visible = fixture.harness.ctx.content_rect();
    let mut failures = Vec::new();
    for metric in &metrics {
        println!("{screen} {metric}");
        if !visible.expand(1.0).contains_rect(metric.rect) {
            // スクロールで隠れているボタンは描かれない（測れない）。数には入れない。
            continue;
        }
        if metric.text.is_none() {
            failures.push(format!("{screen}: {} の文字が見つからない", metric.label));
            continue;
        }
        if metric.horizontal_gap() > 1.0 {
            failures.push(format!(
                "{screen}: {} の左右の余白が非対称 (l={:.1} r={:.1})",
                metric.label,
                metric.left(),
                metric.right()
            ));
        }
        if metric.vertical_gap() > 1.0 {
            failures.push(format!(
                "{screen}: {} の上下の余白が非対称 (t={:.1} b={:.1})",
                metric.label,
                metric.top(),
                metric.bottom()
            ));
        }
        if let Some(text) = metric.text {
            if !metric.rect.expand(0.5).contains_rect(text) {
                failures.push(format!(
                    "{screen}: {} の文字がボタンからはみ出している (button={:?} text={:?})",
                    metric.label, metric.rect, text
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    metrics
}

// ── 画面ごとの見本 ─────────────────────────────────────────

fn tall(bots: &[&str]) -> Fixture {
    let mut fixture = Fixture::new_sized(super::support::config(None), 800.0, 1200.0);
    fixture.set_bots(bots);
    fixture.model_mut().input = "status".to_string();
    fixture.refresh();
    fixture
}

fn question(multi: bool, custom: bool) -> baton::cards::QuestionCard {
    baton::cards::QuestionCard {
        session_id: "sess".to_string(),
        id: "q-layout".to_string(),
        bot: "秘書".to_string(),
        question: "どちらにしますか".to_string(),
        detail: Some("詳しくはこちら".to_string()),
        options: vec![
            baton::cards::OptionItem {
                label: "はい".to_string(),
                description: None,
            },
            baton::cards::OptionItem {
                label: "いいえ".to_string(),
                description: None,
            },
        ],
        multi_select: multi,
        allow_custom: custom,
    }
}

#[test]
fn the_palette_buttons_are_centered() {
    let fixture = tall(&["alice", "bob"]);
    assert_buttons_centered(&fixture, "palette");
}

#[test]
fn the_palette_banner_buttons_are_centered() {
    let mut fixture = tall(&["alice"]);
    fixture.model_mut().begin_pairing();
    fixture.model_mut().fail_pairing("接続できません".to_string());
    fixture.model_mut().sync_update(crate::ui::UpdateView {
        phase: "ready".to_string(),
        version: Some("0.7.5".to_string()),
        ..Default::default()
    });
    fixture.refresh();
    assert_buttons_centered(&fixture, "palette+banners");
}

#[test]
fn the_question_buttons_are_centered() {
    let mut fixture = tall(&["秘書"]);
    fixture.event(baton::worker::Event::Cards(baton::cards::Cards {
        questions: vec![question(false, false)],
        views: Vec::new(),
    }));
    fixture.refresh();
    fixture.click_row("cmd-row:Card:q-layout");
    assert_buttons_centered(&fixture, "question");
}

#[test]
fn the_multi_select_buttons_are_centered() {
    let mut fixture = tall(&["秘書"]);
    fixture.event(baton::worker::Event::Cards(baton::cards::Cards {
        questions: vec![question(true, true)],
        views: Vec::new(),
    }));
    fixture.refresh();
    fixture.click_row("cmd-row:Card:q-layout");
    assert_buttons_centered(&fixture, "question-multi");
}

#[test]
fn the_settings_buttons_are_centered() {
    let mut fixture = tall(&["alice", "bob"]);
    // 「更新」欄まで送る（一番下のボタンも画面に入れて測る）。
    fixture
        .model_mut()
        .open_settings_for_update(&super::support::config(Some("alice")));
    fixture.model_mut().sync_update(crate::ui::UpdateView {
        phase: "error".to_string(),
        version: Some("0.7.5".to_string()),
        message: "更新を適用できませんでした".to_string(),
        ..Default::default()
    });
    fixture.refresh();
    assert_buttons_centered(&fixture, "settings");
}

#[test]
fn the_reply_buttons_are_centered() {
    let mut fixture = tall(&["alice"]);
    fixture.model_mut().push_reply(
        "alice".to_string(),
        "こんにちは".to_string(),
        std::time::UNIX_EPOCH,
    );
    fixture.refresh();
    fixture.click_row("cmd-row:Reply:1");
    assert_buttons_centered(&fixture, "reply");
}

// ── 一覧の行（行全体がボタン）──────────────────────────────

/// 行の見本（題名 + 補足 + バッジ）。
fn rows(fixture: &Fixture) -> Vec<crate::model::Row> {
    let model = fixture.model();
    crate::model::rows_for(&crate::model::RowInput {
        input: &model.input,
        target: model.target.as_deref(),
        cards: &model.cards,
        replies: &model.replies,
        bots: &model.bots,
    })
}

#[test]
fn the_row_layout_centers_the_text_block() {
    let rect = egui::Rect::from_min_size(egui::pos2(22.0, 100.0), egui::vec2(756.0, 52.0));
    let layout = crate::ui::row_layout(rect, 34.0, Some(34.0));
    // 左は「余白 10 + アバター 28 + 間隔 12」。
    assert_eq!(
        layout.text.left() - rect.left(),
        crate::ui::ROW_PADDING + crate::ui::ROW_AVATAR_RADIUS * 2.0 + crate::ui::ROW_GAP
    );
    // 本文の塊は上下中央。
    let top = layout.text.top() - rect.top();
    let bottom = rect.bottom() - layout.text.bottom();
    assert!((top - bottom).abs() < 0.01, "top={top} bottom={bottom}");
    // バッジは右の余白に寄せ、本文はそこから 8px 空ける。
    assert_eq!(layout.badge_right, rect.right() - crate::ui::ROW_PADDING);
    assert_eq!(
        layout.text.right(),
        layout.badge_right - 34.0 - crate::ui::ROW_BADGE_GAP
    );
    // アバターは左の余白に置き、縦は中央。
    assert_eq!(
        layout.avatar_center.x - rect.left(),
        crate::ui::ROW_PADDING + crate::ui::ROW_AVATAR_RADIUS
    );
    assert_eq!(layout.avatar_center.y, rect.center().y);
    // バッジが無ければ右の余白まで本文に使う。
    let no_badge = crate::ui::row_layout(rect, 34.0, None);
    assert_eq!(no_badge.text.right(), rect.right() - crate::ui::ROW_PADDING);
}

#[test]
fn the_list_row_text_is_centered_in_the_row() {
    // 行がすべて画面に入る状態にする（Bot 無し・入力なし = 操作の 4 行）。
    let mut fixture = Fixture::new_sized(super::support::config(None), 800.0, 560.0);
    fixture.refresh();

    let texts = text_rects(&fixture);
    let inset =
        crate::ui::ROW_PADDING + crate::ui::ROW_AVATAR_RADIUS * 2.0 + crate::ui::ROW_GAP;
    let mut checked = 0;
    for row in rows(&fixture) {
        if row.subtitle.is_empty() {
            continue;
        }
        let key = format!("{} · {} [{}]", row.title, row.subtitle, row.widget_key());
        let rect = fixture
            .harness
            .get_all_by(|node| node.label().as_deref() == Some(key.as_str()))
            .next()
            .map(|node| node.rect())
            .unwrap_or_else(|| panic!("行が見つからない: {key}"));
        if !fixture.harness.ctx.content_rect().expand(1.0).contains_rect(rect) {
            // スクロールで隠れている行は描かれない（測れない）。
            continue;
        }

        // 行の中に描かれた文字だけを、題名・補足の文字列で引く。
        let find = |text: &str| {
            texts
                .iter()
                .find(|(label, shape)| label == text && rect.expand(1.0).contains_rect(*shape))
                .map(|(_, shape)| *shape)
        };
        // 一覧の下端（フッターの手前）に掛かっている行は、描かれないので測れない。
        let (Some(title), Some(subtitle)) = (find(&row.title), find(&row.subtitle)) else {
            continue;
        };

        assert!(
            (title.left() - rect.left() - inset).abs() <= 1.0,
            "{}: 題名の左余白 {} (期待 {inset})",
            row.title,
            title.left() - rect.left()
        );
        assert!(
            (subtitle.left() - title.left()).abs() <= 0.5,
            "{}: 題名と補足の左端が違う",
            row.title
        );
        let top = title.top() - rect.top();
        let bottom = rect.bottom() - subtitle.bottom();
        assert!(
            (top - bottom).abs() <= 1.0,
            "{}: 文字の塊が上下中央でない (上 {top} / 下 {bottom})",
            row.title
        );
        assert!(
            subtitle.top() - title.bottom() <= 1.0,
            "{}: 題名と補足の間が空きすぎ ({} px)",
            row.title,
            subtitle.top() - title.bottom()
        );
        for (name, text) in [("題名", title), ("補足", subtitle)] {
            assert!(
                rect.expand(0.5).contains_rect(text),
                "{}: {name} が行からはみ出している ({text:?} / {rect:?})",
                row.title
            );
        }
        checked += 1;
    }
    assert!(checked >= 2, "題名と補足を持つ行が足りない（{checked} 行しか測れない）");
}

// ── 右端の整列・最終行とフッター・チップ ─────────────────────

/// 右寄せ要素の右端。ボタンは AccessKit のノード、ラベルは描かれた文字で測る。
fn element_right(fixture: &Fixture, label: &str) -> f32 {
    if let Some(node) = fixture
        .harness
        .query_all_by(|node| node.label().as_deref() == Some(label))
        .next()
    {
        return node.rect().right();
    }
    text_rects(fixture)
        .into_iter()
        .find(|(text, _)| text == label)
        .map(|(_, rect)| rect.right())
        .unwrap_or_else(|| panic!("要素が見つからない: {label}"))
}

fn assert_one_right_edge(fixture: &Fixture, screen: &str, labels: &[&str]) {
    let expected = crate::ui::right_edge(&fixture.harness.ctx);
    for label in labels {
        let right = element_right(fixture, label);
        assert!(
            (right - expected).abs() <= 1.0,
            "{screen}: {label} の右端 {right} が基準 {expected} と 1px 以上ずれている"
        );
    }
}

#[test]
fn the_palette_right_edges_line_up() {
    let mut fixture = tall(&["alice"]);
    fixture.model_mut().sync_update(crate::ui::UpdateView {
        phase: "ready".to_string(),
        version: Some("0.7.5".to_string()),
        ..Default::default()
    });
    fixture.refresh();
    assert_one_right_edge(
        &fixture,
        "palette",
        &[
            crate::i18n::t("app.settings.aria"),
            crate::i18n::t("app.update.restart"),
            "Esc",
            &format!("Esc {}", crate::i18n::t("app.hint.hide")),
        ],
    );
}

#[test]
fn the_settings_right_edges_line_up() {
    let mut fixture = tall(&["alice", "bob"]);
    fixture
        .model_mut()
        .open_settings_with(&super::support::config(Some("alice")));
    fixture.refresh();
    // フッターは「保存」が右端（キャンセルはその左）。
    assert_one_right_edge(
        &fixture,
        "settings",
        &[
            crate::i18n::t("settings.save"),
            &format!("Esc {}", crate::i18n::t("detail.back")),
        ],
    );
}

#[test]
fn the_detail_right_edges_line_up() {
    let mut fixture = tall(&["秘書"]);
    fixture.event(baton::worker::Event::Cards(baton::cards::Cards {
        questions: vec![question(false, false)],
        views: Vec::new(),
    }));
    fixture.refresh();
    fixture.click_row("cmd-row:Card:q-layout");
    assert_one_right_edge(
        &fixture,
        "question",
        &[
            crate::i18n::t("detail.back"),
            &format!("Esc {}", crate::i18n::t("detail.back")),
        ],
    );
}

#[test]
fn the_palette_window_is_sized_from_the_list_contents() {
    // 行がすべて画面に入る状態（Bot 無し・入力なし = 操作の 5 行）。
    let mut fixture = Fixture::new_sized(super::support::config(None), 800.0, 560.0);
    fixture.refresh();
    let content = fixture.model().list_content;
    assert!(content > 0.0, "一覧の中身の高さを測れていない");
    // 窓の高さ = 一覧の中身 + ヘッダー + 入力欄 + フッター。
    // （中身の実測値を使うので、最終行がフッターに掛からない）
    let expected = crate::ui::clamp_height(
        crate::theme::PANEL_PADDING * 2.0
            + content
            + crate::ui::HEADER_H
            + crate::ui::INPUT_H
            + crate::ui::FOOTER_H,
    );
    let actual = fixture.model().window_height;
    assert!(
        (actual - expected).abs() <= 1.0,
        "窓の高さ {actual} が中身から決まる値 {expected} と違う（中身 {content}）"
    );
    // 中身は「行の高さ + 行間 + 見出し + 余白」より大きい（末尾の余白を含む）。
    let rows = rows(&fixture).len() as f32;
    assert!(
        content >= rows * crate::ui::ROW_H,
        "中身 {content} が行 {rows} 本ぶんより小さい"
    );
}

#[test]
fn the_settings_chip_fits_and_uses_an_available_glyph() {
    let fixture = Fixture::with_bots(&[]);
    let settings = rows(&fixture)
        .into_iter()
        .find(|row| row.id == "settings")
        .expect("設定の行が無い");
    let badge = settings.badge.clone().expect("設定の行にチップが無い");
    if cfg!(target_os = "macos") {
        assert_eq!(badge, "⌘ ,");
    } else {
        // Windows/Linux のフォントに ⌘（U+2318）が無い（豆腐になる）。
        assert!(!badge.contains('⌘'), "フォントに無い字がチップにある: {badge}");
        assert_eq!(badge, "Ctrl+,");
    }
    // チップは行の中に収まる（右端で切れない）。
    let texts = text_rects(&fixture);
    let key = format!(
        "{} · {} [{}]",
        settings.title,
        settings.subtitle,
        settings.widget_key()
    );
    let rect = fixture
        .harness
        .query_all_by(|node| node.label().as_deref() == Some(key.as_str()))
        .next()
        .map(|node| node.rect())
        .expect("設定の行が見つからない");
    let chip = texts
        .iter()
        .find(|(label, _)| label == &badge)
        .map(|(_, rect)| *rect)
        .expect("チップの文字が描かれていない");
    assert!(
        chip.right() <= rect.right() - crate::ui::ROW_PADDING,
        "チップが行の右端で切れている (chip={chip:?} row={rect:?})"
    );
}

// ── 文字の縦位置（全テキスト × それを包む枠）─────────────────

/// 画面の全テキストについて「文字の galley の縦中心 − 枠の縦中心」を測る。
///
/// 枠は AccessKit のノード（ボタン・入力欄・行・スイッチ）から取り、文字は描かれた
/// `Shape::Text` から取る。同じ枠に複数の文字が入っているとき（行の題名と補足など）は
/// まとまりの中心で比べる。行の中のアバターとチップは、行の中心に置く決まりなので
/// 個別に比べる。
fn vertical_offsets(fixture: &Fixture) -> Vec<(String, f32)> {
    let texts = text_rects(fixture);
    let mut boxes: Vec<egui::Rect> = fixture
        .harness
        .get_all_by(|node| node.bounding_box().is_some())
        .map(|node| node.rect())
        .filter(|rect| rect.width() > 8.0 && rect.height() > 8.0)
        .collect();
    // トーストはノードを持たないので、枠を計算して足す。
    if let Some((_, toast)) = texts
        .iter()
        .find(|(text, _)| text.contains("失敗") || text.contains("failed"))
        .map(|(text, rect)| (text.clone(), *rect))
    {
        boxes.push(egui::Rect::from_min_max(
            egui::pos2(toast.left() - 12.0, toast.top() - 7.0),
            egui::pos2(toast.right() + 12.0, toast.bottom() + 7.0),
        ));
    }

    let mut result = Vec::new();
    // 文字ごとに、それを包む最小の枠を探す。
    let mut groups: Vec<(egui::Rect, Vec<(String, egui::Rect)>)> = Vec::new();
    for (text, rect) in &texts {
        if rect.width() <= 0.5 || rect.height() <= 0.5 {
            continue;
        }
        let center = rect.center();
        let owner = boxes
            .iter()
            .filter(|b| b.contains(center))
            .min_by(|a, b| {
                (a.width() * a.height())
                    .partial_cmp(&(b.width() * b.height()))
                    .unwrap()
            })
            .copied();
        let Some(owner) = owner else { continue };
        match groups.iter_mut().find(|(b, _)| *b == owner) {
            Some((_, list)) => list.push((text.clone(), *rect)),
            None => groups.push((owner, vec![(text.clone(), *rect)])),
        }
    }

    for (owner, list) in groups {
        // 行の中のアバター・チップは、行の中心に置く決まり。
        let is_row = owner.height() > 40.0 && owner.height() < 70.0;
        if is_row && list.len() > 1 {
            let mut block: Vec<(String, egui::Rect)> = Vec::new();
            for (text, rect) in list {
                let left_zone = rect.left() < owner.left() + 40.0;
                let right_zone = rect.right() > owner.right() - 70.0;
                if left_zone || right_zone {
                    result.push((
                        format!("{text} (行の中の付属)"),
                        rect.center().y - owner.center().y,
                    ));
                } else {
                    block.push((text, rect));
                }
            }
            if !block.is_empty() {
                let top = block
                    .iter()
                    .map(|(_, r)| r.top())
                    .fold(f32::INFINITY, f32::min);
                let bottom = block
                    .iter()
                    .map(|(_, r)| r.bottom())
                    .fold(f32::NEG_INFINITY, f32::max);
                let names: Vec<String> = block.iter().map(|(t, _)| t.clone()).collect();
                result.push((
                    format!("{} (行の文字のまとまり)", names.join(" / ")),
                    (top + bottom) / 2.0 - owner.center().y,
                ));
            }
            continue;
        }
        for (text, rect) in list {
            result.push((text, rect.center().y - owner.center().y));
        }
    }
    result.sort_by(|a, b| b.1.abs().partial_cmp(&a.1.abs()).unwrap());
    result
}

fn assert_all_texts_centered(fixture: &Fixture, screen: &str) {
    let offsets = vertical_offsets(fixture);
    assert!(
        offsets.len() >= 3,
        "{screen}: 測れた文字が少なすぎる ({} 件)",
        offsets.len()
    );
    let worst = offsets
        .iter()
        .map(|(_, diff)| diff.abs())
        .fold(0.0_f32, f32::max);
    let bad: Vec<String> = offsets
        .iter()
        .filter(|(_, diff)| diff.abs() > 1.0)
        .map(|(text, diff)| format!("{text:?} {diff:+.1}px"))
        .collect();
    eprintln!("{screen}: {} 件, 最大 {worst:.1}px", offsets.len());
    for (text, diff) in offsets.iter().take(6) {
        eprintln!("    {text:?} {diff:+.1}px");
    }
    assert!(
        bad.is_empty(),
        "{screen}: 縦中心が 1px を超えてずれている: {}",
        bad.join(" / ")
    );
}

#[test]
fn every_text_is_vertically_centered() {
    let _lang = super::support::lang_lock();
    baton::lang::set_override(Some(baton::lang::Lang::Ja));
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);
    assert_all_texts_centered(&fixture, "palette/bots");

    // 入力中 + @ の候補 + 更新バナー + エラー表示
    fixture.model_mut().input = "@".to_string();
    fixture.model_mut().sync_update(crate::ui::UpdateView {
        phase: "ready".to_string(),
        version: Some("0.7.7".to_string()),
        ..Default::default()
    });
    fixture.model_mut().toast(
        "接続に失敗しました: the private key is invalid",
        super::support::NOW,
    );
    fixture.refresh();
    assert_all_texts_centered(&fixture, "palette/typing+banner+error");

    // 未ペアリング（空の一覧）
    let mut empty = Fixture::new(super::support::config(None));
    assert_all_texts_centered(&empty, "palette/empty");

    // 質問カード（単一選択）と自由記述
    let mut cards = Fixture::with_bots(&["秘書"]);
    cards.event(baton::worker::Event::Cards(baton::cards::Cards {
        questions: vec![question(true, true)],
        views: Vec::new(),
    }));
    cards.refresh();
    cards.click_row("cmd-row:Card:q-layout");
    assert_all_texts_centered(&cards, "question/custom");

    // 設定画面
    let mut settings = Fixture::with_bots(&["alice"]);
    settings
        .model_mut()
        .open_settings_with(&super::support::config(Some("alice")));
    settings.refresh();
    assert_all_texts_centered(&settings, "settings");

    // 言語を変えても崩れない
    for lang in [baton::lang::Lang::En, baton::lang::Lang::Zh] {
        baton::lang::set_override(Some(lang));
        let mut f = Fixture::with_bots(&["alice"]);
        f.refresh();
        assert_all_texts_centered(&f, "palette/lang");
        let mut s = Fixture::with_bots(&["alice"]);
        s.model_mut()
            .open_settings_with(&super::support::config(Some("alice")));
        s.refresh();
        assert_all_texts_centered(&s, "settings/lang");
    }
    baton::lang::set_override(Some(baton::lang::Lang::Ja));
}


/// エラー帯が、ヘッダー・入力帯・一覧の見出し・どの行とも交差しないこと。
/// 更新バナーと同時に出ても同じ（帯は縦に積まれる）。
#[test]
fn the_error_banner_does_not_overlap_anything() {
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);
    fixture.model_mut().sync_update(crate::ui::UpdateView {
        phase: "ready".to_string(),
        version: Some("0.7.7".to_string()),
        ..Default::default()
    });
    fixture.model_mut().toast(
        "接続に失敗しました: the private key is invalid",
        super::support::NOW,
    );
    fixture.refresh();

    let toast = fixture
        .model()
        .toast_rect_for_test()
        .expect("エラー帯の矩形が取れない");
    // ヘッダー・入力帯は固定の帯（パネル内側の上から 44 + 56）。
    let panel = crate::theme::panel_inner(fixture.harness.ctx.content_rect());
    let header = egui::Rect::from_min_size(panel.min, egui::vec2(panel.width(), crate::ui::HEADER_H));
    let input = egui::Rect::from_min_size(
        egui::pos2(panel.left(), header.bottom()),
        egui::vec2(panel.width(), crate::ui::INPUT_H),
    );
    for (name, rect) in [("header", header), ("input", input)] {
        assert!(!toast.intersects(rect), "エラー帯が {name} と交差している");
    }
    // 一覧の見出しと行（コマンド行）とも交差しない。
    let rows = fixture
        .harness
        .get_all_by(|node| {
            node.role() == Role::Button
                && node.label().as_deref().is_some_and(|l| l.contains("[cmd-row:"))
        })
        .map(|node| node.rect())
        .collect::<Vec<_>>();
    for rect in &rows {
        assert!(!toast.intersects(*rect), "エラー帯が行 {rect:?} と交差している");
    }
    // 見出し（一覧の先頭の文字）とも交差しない。
    for (text, rect) in text_rects(&fixture) {
        if text == "操作" {
            assert!(!toast.intersects(rect), "エラー帯が見出しと交差している");
        }
    }
    assert!(toast.height() > 0.0 && toast.top() >= input.bottom(), "エラー帯が入力帯の下に無い");
}
