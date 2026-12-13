//! 設定画面（ホットキー・通知・送信先・テーマ・アクセント・自動起動・言語・更新）。
//!
//! Tauri 版 `SettingsScreen`（`app/desktop/ui/src/App.tsx`）の写し。
//! 編集は下書き（[`SettingsDraft`]）に対して行い、**「保存」を押したときだけ**
//! `config` に書く。言語だけは Tauri 版と同じく即時に反映・保存する。
//! 戻る / Esc / キャンセルは下書きを捨てる（次に開いたとき読み直す）。

use super::*;
use crate::settings::{ACCENTS, HOTKEYS, LANGUAGES, THEMES};

impl UiModel {
    pub(super) fn ui_settings(
        &mut self,
        ui: &mut Ui,
        actions: &mut Vec<UiAction>,
        _now: f64,
    ) {
        let palette = self.palette;
        let full = ui.available_rect_before_wrap();
        let header = Rect::from_min_size(full.min, Vec2::new(full.width(), HEADER_H));
        let footer = Rect::from_min_max(
            egui::pos2(full.left(), full.bottom() - 44.0),
            full.max,
        );
        let body = Rect::from_min_max(
            egui::pos2(full.left(), header.bottom()),
            egui::pos2(full.right(), footer.top()),
        );

        // ヘッダー
        let mut head = ui.new_child(
            UiBuilder::new()
                .max_rect(header.shrink2(Vec2::new(0.0, 6.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        head.push_id(ids::SETTINGS_BACK, |ui| {
            if ui
                .button(RichText::new(format!("← {}", i18n::t("detail.back"))).size(12.5))
                .clicked()
            {
                self.back_to_palette();
            }
        });
        head.label(
            RichText::new(i18n::t("settings.title"))
                .size(13.5)
                .strong()
                .color(palette.text),
        );
        let (head_top, head_bottom) = (head.max_rect().top(), head.max_rect().bottom());
        let mut head_right = aligned_right(&mut head, head_top, head_bottom);
        head_right.add(
            egui::Label::new(
                RichText::new(format!("Esc {}", i18n::t("detail.back")))
                    .size(11.0)
                    .color(palette.muted),
            )
            .halign(Align::LEFT),
        );
        ui.painter().line_segment(
            [
                egui::pos2(header.left(), header.bottom()),
                egui::pos2(header.right(), header.bottom()),
            ],
            Stroke::new(1.0, palette.border),
        );

        let mut draft = self.draft.clone();
        let mut back = false;
        let mut language_changed: Option<String> = None;
        // `update` から開いたときだけ、最初のフレームで「更新」欄まで送る。
        let scroll_to_update = self.scroll_to_update > 0;
        if scroll_to_update {
            self.scroll_to_update -= 1;
        }
        let mut body_ui =
            ui.new_child(UiBuilder::new().max_rect(body.shrink2(Vec2::new(0.0, 4.0))));
        body_ui.push_id(ids::SETTINGS_DIALOG, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings-body")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    field_label(ui, i18n::t("settings.hotkey"), palette);
                    let hotkey = egui::ComboBox::from_id_salt(ids::SETTINGS_HOTKEY)
                        .selected_text(&draft.hotkey)
                        .show_ui(ui, |ui| {
                            for hotkey in HOTKEYS {
                                if ui
                                    .selectable_label(draft.hotkey == *hotkey, *hotkey)
                                    .clicked()
                                {
                                    draft.hotkey = (*hotkey).to_string();
                                }
                            }
                        });
                    // コンボは選択中の文字しか描かないので、AccessKit には
                    // 「欄の名前: 選択中」を載せる（読み上げと試験の両方のため）。
                    hotkey.response.widget_info(|| {
                        combo_info(i18n::t("settings.hotkey"), &draft.hotkey)
                    });

                    ui.add_space(10.0);
                    field_label(ui, i18n::t("settings.watch"), palette);
                    bot_select(
                        ui,
                        ids::SETTINGS_WATCH,
                        i18n::t("settings.watch"),
                        &self.bots,
                        &mut draft.watch_bot,
                    );

                    ui.add_space(10.0);
                    field_label(ui, i18n::t("settings.default_bot"), palette);
                    bot_select(
                        ui,
                        ids::SETTINGS_DEFAULT_BOT,
                        i18n::t("settings.default_bot"),
                        &self.bots,
                        &mut draft.default_bot,
                    );

                    ui.add_space(10.0);
                    field_label(ui, i18n::t("settings.theme"), palette);
                    let theme = egui::ComboBox::from_id_salt(ids::SETTINGS_THEME)
                        .selected_text(theme_label(&draft.theme))
                        .show_ui(ui, |ui| {
                            for theme in THEMES {
                                if ui
                                    .selectable_label(draft.theme == *theme, theme_label(theme))
                                    .clicked()
                                {
                                    draft.theme = (*theme).to_string();
                                }
                            }
                        });
                    theme.response.widget_info(|| {
                        combo_info(i18n::t("settings.theme"), &theme_label(&draft.theme))
                    });

                    ui.add_space(10.0);
                    field_label(ui, i18n::t("settings.language"), palette);
                    let language = egui::ComboBox::from_id_salt(ids::SETTINGS_LANGUAGE)
                        .selected_text(language_label(&draft.language))
                        .show_ui(ui, |ui| {
                            for code in LANGUAGES {
                                if ui
                                    .selectable_label(
                                        draft.language == *code,
                                        language_label(code),
                                    )
                                    .clicked()
                                    && draft.language != *code
                                {
                                    draft.language = (*code).to_string();
                                    // 言語だけは即時に反映・保存する（Tauri 版と同じ）。
                                    language_changed = Some(draft.language.clone());
                                }
                            }
                        });
                    language.response.widget_info(|| {
                        combo_info(i18n::t("settings.language"), &language_label(&draft.language))
                    });
                    ui.label(
                        RichText::new(i18n::t("settings.language.desc"))
                            .size(11.5)
                            .color(palette.muted),
                    );

                    ui.add_space(10.0);
                    field_label(ui, i18n::t("settings.accent"), palette);
                    accent_row(ui, palette, &mut draft.accent);

                    ui.add_space(12.0);
                    ui.separator();
                    toggle_row(
                        ui,
                        ids::SETTINGS_AUTOSTART,
                        i18n::t("settings.autostart"),
                        Some(i18n::t("settings.autostart.desc")),
                        &mut draft.autostart,
                        palette,
                    );
                    toggle_row(
                        ui,
                        ids::SETTINGS_UPDATE_AUTO,
                        i18n::t("settings.update.auto"),
                        Some(i18n::t("settings.update.auto.desc")),
                        &mut draft.update_check,
                        palette,
                    );
                    toggle_row(
                        ui,
                        ids::SETTINGS_UPDATE_APPLY,
                        i18n::t("settings.update.apply"),
                        Some(i18n::t("settings.update.apply.desc")),
                        &mut draft.update_apply,
                        palette,
                    );

                    ui.add_space(10.0);
                    // 更新の状態と操作（パレットの帯と同じ `UpdateView` を見る）。
                    let update = ui.scope(|ui| self.ui_update_section(ui, actions));
                    if scroll_to_update {
                        // `update` から開いたときは、この欄が真ん中に来るまで送る。
                        ui.scroll_to_rect(update.response.rect, Some(Align::Center));
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    info_box(self, ui);
                    ui.add_space(8.0);
                });
        });

        self.draft = draft.clone();
        if let Some(code) = language_changed {
            actions.push(UiAction::SetLanguage(code));
        }

        // フッター（キャンセル / 保存）
        let mut foot = aligned_right(ui, footer.top() + 6.0, footer.bottom() - 6.0);
        foot.push_id(ids::SETTINGS_SAVE, |ui| {
            let save = egui::Button::new(RichText::new(i18n::t("settings.save")).size(13.5))
                .fill(palette.accent_bg)
                .stroke(Stroke::new(1.0, palette.accent));
            if ui.add(save).clicked() {
                actions.push(UiAction::SaveSettings(draft.clone()));
            }
        });
        foot.push_id(ids::SETTINGS_CANCEL, |ui| {
            if ui
                .button(RichText::new(i18n::t("settings.cancel")).size(13.0))
                .clicked()
            {
                back = true;
            }
        });
        if back {
            self.back_to_palette();
        }
    }
}

/// コンボの AccessKit の名前（「欄の名前: 選択中」）。
fn combo_info(title: &str, selected: &str) -> egui::WidgetInfo {
    egui::WidgetInfo::labeled(
        egui::accesskit::Role::ComboBox,
        true,
        format!("{title}: {selected}"),
    )
}

fn field_label(ui: &mut Ui, text: &str, palette: Palette) {
    ui.label(RichText::new(text).size(12.5).color(palette.muted));
}

fn language_label(code: &str) -> String {
    match code {
        "ja" => "日本語".to_string(),
        "en" => "English".to_string(),
        "zh" => "简体中文".to_string(),
        _ => i18n::t("settings.language.auto").to_string(),
    }
}

fn theme_label(code: &str) -> String {
    i18n::t(match code {
        "dark" => "theme.dark",
        "light" => "theme.light",
        _ => "theme.system",
    })
    .to_string()
}

/// Bot の選択（「未設定」あり）。
fn bot_select(
    ui: &mut Ui,
    id: &str,
    title: &str,
    bots: &[String],
    value: &mut Option<String>,
) -> bool {
    let label = value
        .clone()
        .unwrap_or_else(|| i18n::t("settings.none").to_string());
    let mut changed = false;
    let combo = egui::ComboBox::from_id_salt(id)
        .selected_text(&label)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(value.is_none(), i18n::t("settings.none"))
                .clicked()
                && value.is_some()
            {
                *value = None;
                changed = true;
            }
            for name in bots {
                if ui
                    .selectable_label(value.as_deref() == Some(name.as_str()), name)
                    .clicked()
                    && value.as_deref() != Some(name.as_str())
                {
                    *value = Some(name.clone());
                    changed = true;
                }
            }
        });
    combo
        .response
        .widget_info(|| combo_info(title, &label));
    changed
}

/// アクセント色の丸。選んだ色だけ外側に輪を描く。
fn accent_row(ui: &mut Ui, palette: Palette, value: &mut String) {
    ui.horizontal(|ui| {
        for name in ACCENTS {
            let (rect, response) =
                ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            let center = rect.center();
            ui.painter()
                .circle_filled(center, 9.0, theme::accent_color(name));
            if value == name {
                ui.painter().circle_stroke(
                    center,
                    11.5,
                    Stroke::new(1.5, palette.text),
                );
            }
            if response.clicked() {
                *value = (*name).to_string();
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        ui.label(
            RichText::new(value.clone())
                .size(11.5)
                .color(palette.muted),
        );
    });
}

/// 見出し + 説明 + スイッチの行。
fn toggle_row(
    ui: &mut Ui,
    id: &str,
    title: &str,
    description: Option<&str>,
    value: &mut bool,
    palette: Palette,
) {
    egui::Frame::NONE
        .fill(palette.row_hover)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            // 背景は本文の全幅に広げる（中身の幅に縮めない）。
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let mut title_id = None;
                ui.vertical(|ui| {
                    title_id = Some(
                        ui.label(
                            RichText::new(title)
                                .size(13.0)
                                .color(palette.text),
                        )
                        .id,
                    );
                    if let Some(description) = description {
                        ui.label(
                            RichText::new(description)
                                .size(11.5)
                                .color(palette.muted),
                        );
                    }
                });
                let row = ui.available_rect_before_wrap();
                let mut right = aligned_right(ui, row.top(), row.bottom());
                right.push_id(id, |ui| {
                    let checkbox = ui.checkbox(value, "");
                    if let Some(title_id) = title_id {
                        checkbox.labelled_by(title_id);
                    }
                });
            });
        });
}

/// 接続先・端末 ID・版数（Tauri 版の情報欄）。
fn info_box(model: &UiModel, ui: &mut Ui) {
    let palette = model.palette;
    egui::Frame::NONE
        .fill(palette.row_hover)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let host = match &model.host {
                Some(name) if !name.is_empty() => name.clone(),
                Some(_) => i18n::t("settings.host.connected").to_string(),
                None => i18n::t("settings.host.unpaired").to_string(),
            };
            for line in [
                format!("host: {host}"),
                format!(
                    "device: {}",
                    model.device.as_deref().unwrap_or("-")
                ),
                format!("version: {}", model.version),
            ] {
                ui.add(
                    egui::Label::new(
                        RichText::new(line).size(11.5).color(palette.muted),
                    )
                    .truncate(),
                );
            }
            ui.add(
                egui::Label::new(
                    RichText::new(&model.config_path)
                        .size(11.0)
                        .color(palette.muted),
                )
                .truncate(),
            );
        });
}
