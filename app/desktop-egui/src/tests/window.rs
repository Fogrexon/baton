//! 窓の高さ: 実サイズと描画領域の差が 1px 以内で、決めているのは 1 か所。

use std::cell::Cell;
use std::rc::Rc;
use std::time::SystemTime;

use crate::theme::Palette;
use crate::ui::{clamp_height, UiModel, MAX_HEIGHT, MIN_HEIGHT};

use super::support::{config, Fixture, NOW, VERSION};

#[test]
fn a_short_palette_uses_the_minimum_height() {
    // 行が少なくても、操作の行（status / pair / update / settings / quit）で
    // 最低限の高さになる。範囲の外に出ないことが約束。
    let mut fixture = Fixture::with_bots(&[]);
    fixture.refresh();
    let height = fixture.model().window_height;
    assert!(height >= MIN_HEIGHT, "低すぎる: {height}");
    assert!(height <= MAX_HEIGHT, "高すぎる: {height}");
}

#[test]
fn a_long_list_is_clamped_to_the_maximum() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    for index in 0..20 {
        fixture.model_mut().push_reply(
            "alice".to_string(),
            format!("返信 {index}"),
            SystemTime::UNIX_EPOCH,
        );
    }
    fixture.refresh();
    assert_eq!(fixture.model().window_height, MAX_HEIGHT);
}

#[test]
fn the_decided_height_is_always_the_clamped_value() {
    let mut fixture = Fixture::with_bots(&["alice", "bob"]);
    for count in 0..6 {
        while fixture.model().replies.len() < count {
            let index = fixture.model().replies.len();
            fixture.model_mut().push_reply(
                "alice".to_string(),
                format!("返信 {index}"),
                SystemTime::UNIX_EPOCH,
            );
        }
        fixture.refresh();
        let height = fixture.model().window_height;
        assert!(
            (MIN_HEIGHT..=MAX_HEIGHT).contains(&height),
            "範囲外の高さ: {height}"
        );
        assert_eq!(height, clamp_height(height), "クランプは 1 か所だけ");
    }
}

#[test]
fn the_drawn_area_matches_the_decided_height() {
    let model = Rc::new(std::cell::RefCell::new(UiModel::new(
        VERSION,
        Palette::dark(),
        &config(Some("alice")),
        "/tmp/baton/config.json".to_string(),
    )));
    model
        .borrow_mut()
        .set_bots(vec!["alice".to_string(), "bob".to_string()]);
    let drawn = Rc::new(Cell::new(egui::Rect::NOTHING));
    let window = Rc::new(Cell::new(egui::Rect::NOTHING));
    let (sink, rect, inner) = (model.clone(), drawn.clone(), window.clone());
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(800.0, 420.0))
        .allow_missing_glyphs()
        .build_ui(move |ui| {
            // 描画に使った領域（= 窓だと思っている大きさ）。
            rect.set(ui.max_rect());
            inner.set(ui.ctx().content_rect());
            sink.borrow_mut().show(ui, NOW);
        });
    harness.run_steps(3);

    let decided = model.borrow().window_height;
    // 窓を「決めた高さ」に合わせる。ここで描画領域も同じ高さになるはず。
    harness.set_size(egui::vec2(800.0, decided));
    harness.run_steps(3);

    let drawn = drawn.get().height();
    let window = window.get().height();
    assert!(
        (window - decided).abs() <= 1.0,
        "窓 {window} と決めた高さ {decided} が 1px 以上ずれる"
    );
    // 描画は窓の内側（パネルの余白ぶんだけ小さい）に収まっている。
    assert!(
        drawn <= window + 0.5,
        "描画領域 {drawn} が窓 {window} より大きい"
    );
    assert!(
        (model.borrow().window_height - decided).abs() <= 1.0,
        "窓へ返す値も同じでなければならない"
    );
}

#[test]
fn the_settings_and_the_detail_use_the_maximum_height() {
    let mut fixture = Fixture::with_bots(&["alice"]);
    fixture.model_mut().open_settings_with(&config(None));
    fixture.refresh();
    assert_eq!(fixture.model().window_height, MAX_HEIGHT);
}

#[test]
fn the_window_region_matches_the_drawn_corner_at_any_dpi() {
    // 窓の実形状は描画の弧（`theme::RADIUS_PANEL`）と同じ半径にする。
    let plan = crate::platform::region_plan(800, 434, 1.0, false).expect("region");
    assert_eq!(plan.radius, crate::theme::RADIUS_PANEL as i32);
    assert_eq!((plan.width, plan.height), (800, 434));

    // DPI 125% / 150% / 200% は物理ピクセルへ換算する（描画の弧と同じ比率）。
    assert_eq!(crate::platform::corner_radius_px(1.25), 18); // 17.5 → 18
    assert_eq!(crate::platform::corner_radius_px(1.5), 21);
    assert_eq!(crate::platform::corner_radius_px(2.0), 28);

    // 最大化では領域を外す（画面の端で角が欠けない）。
    assert_eq!(crate::platform::region_plan(1920, 1080, 1.5, true), None);
    // 潰れた窓では作らない。
    assert_eq!(crate::platform::region_plan(0, 100, 1.0, false), None);
    assert_eq!(crate::platform::region_plan(100, 0, 1.0, false), None);
}
