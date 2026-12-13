//! 更新の表示（設定の「更新」欄と、パレット上の「準備ができました」の帯）。
//!
//! 状態は 1 か所（[`crate::updater::Updater`]）が持ち、画面はその写し
//! [`UpdateView`] だけを見る。操作は [`UiAction`] で外へ出す。

use super::*;
use crate::updater;

/// `updater` の状態の写し（描画用）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateView {
    pub phase: String,
    pub version: Option<String>,
    pub notes: String,
    pub message: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub last_checked: Option<u64>,
    pub can_self_update: bool,
}

impl UpdateView {
    pub fn from_updater(updater: &updater::Updater) -> Self {
        Self {
            phase: updater.phase.as_str().to_string(),
            version: updater.version.clone(),
            notes: updater.notes.clone(),
            message: updater.message.clone(),
            downloaded: updater.downloaded,
            total: updater.total,
            last_checked: updater.last_checked,
            can_self_update: updater.can_self_update,
        }
    }

    /// 再起動すれば適用できる（パレットの帯を出す条件）。
    pub fn ready(&self) -> bool {
        self.phase == "ready"
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.phase.as_str(),
            "checking" | "downloading" | "verifying"
        )
    }

    pub fn can_download(&self) -> bool {
        self.phase == "available" && self.can_self_update
    }

    /// 失敗からやり直すとき、ダウンロードから始められるか。
    pub fn retry_downloads(&self) -> bool {
        self.version.is_some() && self.can_self_update
    }

    pub fn percent(&self) -> Option<u32> {
        updater::percent(self.downloaded, self.total)
    }

    /// 状態の 1 行（Tauri 版 `UpdateStatus` と同じ優先順位）。
    pub fn status_text(&self) -> String {
        match self.phase.as_str() {
            "checking" => i18n::t("update.status.checking").to_string(),
            "downloading" => match &self.version {
                Some(version) => i18n::tf("update.status.downloading", &[("version", version)]),
                None => i18n::t("update.status.downloading_plain").to_string(),
            },
            "latest" => match &self.version {
                Some(version) => i18n::tf("update.status.latest", &[("version", version)]),
                None => non_empty_or(&self.message, "update.status.idle"),
            },
            "available" => {
                if !self.message.trim().is_empty() {
                    self.message.clone()
                } else if !self.can_self_update {
                    // .deb など自分で差し替えられない版は、案内だけ出す（lang.rs）。
                    baton::lang::t("update.deb_note").to_string()
                } else {
                    match &self.version {
                        Some(version) => {
                            i18n::tf("update.status.available", &[("version", version)])
                        }
                        None => i18n::t("update.status.failed").to_string(),
                    }
                }
            }
            "verifying" => non_empty_or(&self.message, "update.status.verifying"),
            "ready" => non_empty_or(&self.message, "update.status.failed"),
            "error" => non_empty_or(&self.message, "update.status.failed"),
            _ => {
                if self.message.trim().is_empty() {
                    i18n::t("update.status.idle").to_string()
                } else {
                    self.message.clone()
                }
            }
        }
    }
}

fn non_empty_or(message: &str, key: &str) -> String {
    if message.trim().is_empty() {
        i18n::t(key).to_string()
    } else {
        message.to_string()
    }
}

impl UiModel {
    /// 設定画面の「更新」欄。
    pub(super) fn ui_update_section(&mut self, ui: &mut Ui, actions: &mut Vec<UiAction>) {
        let palette = self.palette;
        let update = self.update.clone();
        let mut expanded = self.notes_expanded;
        egui::Frame::NONE
            .fill(palette.row_hover)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(i18n::t("update.title"))
                            .size(12.5)
                            .strong()
                            .color(palette.muted),
                    );
                    let row = ui.available_rect_before_wrap();
                    let mut right = aligned_right(ui, row.top(), row.bottom());
                    let checked = match update.last_checked {
                        Some(ms) => {
                            i18n::tf("update.last_checked", &[("time", &format_utc(ms))])
                        }
                        None => i18n::t("update.never").to_string(),
                    };
                    let current =
                        i18n::tf("update.current", &[("version", &self.version.clone())]);
                    right.add(
                        egui::Label::new(
                            RichText::new(format!("{current}{checked}"))
                                .size(11.5)
                                .color(palette.muted),
                        )
                        .halign(Align::LEFT),
                    );
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let checking = update.phase == "checking";
                    let label = if checking {
                        i18n::t("update.checking")
                    } else {
                        i18n::t("update.check")
                    };
                    ui.push_id(ids::SETTINGS_UPDATE_CHECK, |ui| {
                        if ui
                            .add_enabled(
                                !update.busy(),
                                egui::Button::new(RichText::new(label).size(12.5)),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::CheckUpdate);
                        }
                    });
                    if matches!(update.phase.as_str(), "downloading" | "verifying") {
                        ui.push_id(ids::UPDATE_CANCEL, |ui| {
                            if ui
                                .button(
                                    RichText::new(i18n::t("update.cancel")).size(12.5),
                                )
                                .clicked()
                            {
                                actions.push(UiAction::CancelUpdate);
                            }
                        });
                    }
                });

                ui.add_space(4.0);
                let color = match update.phase.as_str() {
                    "error" => palette.danger,
                    "ready" => palette.good,
                    _ => palette.muted,
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(update.status_text()).size(12.0).color(color),
                    )
                    .wrap(),
                );

                // リリースノート（長いときは畳む）。
                let notes = update.notes.trim();
                if !notes.is_empty()
                    && update.phase != "downloading"
                    && update.phase != "ready"
                {
                    let long = notes.lines().count() > 5 || notes.chars().count() > 400;
                    ui.add_space(4.0);
                    ui.push_id("update-notes", |ui| {
                        egui::Frame::NONE
                            .fill(palette.panel)
                            .corner_radius(CornerRadius::same(8))
                            .stroke(Stroke::new(1.0, palette.border))
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                let mut area = egui::ScrollArea::vertical()
                                    .id_salt("update-notes-body")
                                    .auto_shrink([false, false]);
                                if long && !expanded {
                                    area = area.max_height(88.0);
                                } else {
                                    area = area.max_height(180.0);
                                }
                                area.show(ui, |ui| {
                                    ui.scope(|ui| {
                                        // 設定画面の中なので、リリースノートの見出しは
                                        // 本文より少し大きい程度に抑える（Tauri 版の prose 相当）。
                                        ui.style_mut().text_styles.insert(
                                            egui::TextStyle::Heading,
                                            FontId::proportional(15.0),
                                        );
                                        ui.style_mut().text_styles.insert(
                                            egui::TextStyle::Body,
                                            FontId::proportional(12.5),
                                        );
                                        ui.style_mut().interaction.selectable_labels = true;
                                        CommonMarkViewer::new().show(
                                            ui,
                                            &mut self.md,
                                            notes,
                                        );
                                    });
                                });
                            });
                        if long && !expanded && ui.small_button(i18n::t("update.notes.more")).clicked()
                        {
                            expanded = true;
                        }
                    });
                }

                // 進捗（ダウンロード中）。
                if update.phase == "downloading" {
                    ui.add_space(6.0);
                    ui.push_id(ids::UPDATE_PROGRESS, |ui| {
                        progress_bar(ui, &update, palette);
                    });
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    match update.phase.as_str() {
                        "available" => {
                            if update.can_download() {
                                ui.push_id(ids::UPDATE_DOWNLOAD, |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(i18n::t("update.download"))
                                                    .size(12.5),
                                            )
                                            .fill(palette.accent_bg)
                                            .stroke(Stroke::new(1.0, palette.accent)),
                                        )
                                        .clicked()
                                    {
                                        actions.push(UiAction::DownloadUpdate);
                                    }
                                });
                            } else {
                                ui.push_id(ids::UPDATE_DOWNLOAD_PAGE, |ui| {
                                    if ui
                                        .button(
                                            RichText::new(i18n::t("update.download_page"))
                                                .size(12.5),
                                        )
                                        .clicked()
                                    {
                                        actions.push(UiAction::OpenDownloadPage);
                                    }
                                });
                            }
                        }
                        "ready" => {
                            ui.push_id(ids::UPDATE_RESTART, |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(i18n::t("update.restart")).size(12.5),
                                        )
                                        .fill(palette.accent_bg)
                                        .stroke(Stroke::new(1.0, palette.accent)),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::RestartUpdate);
                                }
                            });
                        }
                        "error" => {
                            ui.push_id(ids::UPDATE_RETRY, |ui| {
                                if ui
                                    .button(RichText::new(i18n::t("update.retry")).size(12.5))
                                    .clicked()
                                {
                                    actions.push(UiAction::RetryUpdate {
                                        download: update.retry_downloads(),
                                    });
                                }
                            });
                        }
                        _ => {}
                    }
                });
            });
        self.notes_expanded = expanded;
    }
}

fn progress_bar(ui: &mut Ui, update: &UpdateView, palette: Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(3), palette.row_selected);
    let percent = update.percent().unwrap_or(0);
    if percent > 0 {
        let filled = Rect::from_min_size(
            rect.min,
            Vec2::new(rect.width() * percent as f32 / 100.0, rect.height()),
        );
        ui.painter()
            .rect_filled(filled, CornerRadius::same(3), palette.accent);
    }
    let label = match update.total {
        Some(total) => format!(
            "{} / {}  {}%",
            format_bytes(update.downloaded),
            format_bytes(total),
            percent
        ),
        None => format_bytes(update.downloaded),
    };
    ui.label(
        RichText::new(label)
            .size(11.5)
            .color(palette.muted),
    );
}

/// バイト数を読みやすくする（Tauri 版 `formatBytes` と同じ規則）。
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let kb = bytes as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{kb:.1} KB");
    }
    format!("{:.1} MB", kb / 1024.0)
}

/// 最終確認時刻。依存を増やさないため UTC で出す（`YYYY-MM-DD HH:MM UTC`）。
pub fn format_utc(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        (rest % 3600) / 60
    )
}

/// 1970-01-01 からの日数 → (年, 月, 日)。Howard Hinnant の civil_from_days。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use baton::lang::{set_override, Lang};

    fn view(phase: &str) -> UpdateView {
        UpdateView {
            phase: phase.to_string(),
            ..UpdateView::default()
        }
    }

    #[test]
    fn ready_is_the_banner_condition() {
        assert!(view("ready").ready());
        assert!(!view("available").ready());
        assert!(view("checking").busy());
        assert!(view("downloading").busy());
        assert!(!view("available").busy());
    }

    #[test]
    fn status_text_follows_the_phase_in_three_languages() {
        let _lang = crate::tests::support::lang_lock();
        set_override(Some(Lang::Ja));
        let mut available = view("available");
        available.version = Some("0.7.0".into());
        available.can_self_update = true;
        assert!(available.status_text().contains("0.7.0"));
        // 自分で差し替えられない版は、ダウンロードページへ誘導する（lang.rs）。
        available.can_self_update = false;
        assert_eq!(available.status_text(), baton::lang::t("update.deb_note"));
        let mut downloading = view("downloading");
        downloading.version = Some("0.7.0".into());
        assert!(downloading.status_text().contains("ダウンロード"));
        assert_eq!(
            view("latest").status_text(),
            i18n::t("update.status.idle").to_string()
        );
        let mut error = view("error");
        error.message = "接続できません".into();
        assert_eq!(error.status_text(), "接続できません");

        set_override(Some(Lang::En));
        assert!(downloading.status_text().contains("Downloading"));
        set_override(Some(Lang::Zh));
        assert!(downloading.status_text().contains("正在下载"));
        set_override(None);
    }

    #[test]
    fn a_ready_update_says_it_is_ready() {
        let _lang = crate::tests::support::lang_lock();
        set_override(Some(Lang::Ja));
        let mut ready = view("ready");
        ready.message = i18n::tf("app.update.ready", &[("version", "0.7.0")]);
        assert!(ready.status_text().contains("0.7.0"));
        set_override(None);
    }

    #[test]
    fn only_a_self_updatable_available_version_can_download() {
        let mut available = view("available");
        assert!(!available.can_download());
        available.can_self_update = true;
        assert!(available.can_download());
        assert!(available.retry_downloads() == false);
        available.version = Some("0.7.0".into());
        assert!(available.retry_downloads());
        assert!(!view("ready").can_download());
    }

    #[test]
    fn bytes_are_formatted_like_the_tauri_panel() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 + 512 * 1024), "3.5 MB");
    }

    #[test]
    fn the_last_checked_time_is_utc_and_stable() {
        assert_eq!(format_utc(0), "1970-01-01 00:00 UTC");
        // 2026-12-06T19:32:00Z
        assert_eq!(format_utc(1_796_585_520_000), "2026-12-06 19:32 UTC");
        // うるう日
        assert_eq!(format_utc(1_709_164_800_000), "2024-02-29 00:00 UTC");
    }

    #[test]
    fn percent_comes_from_the_updater_helper() {
        let mut view = view("downloading");
        view.downloaded = 50;
        view.total = Some(100);
        assert_eq!(view.percent(), Some(50));
        view.total = None;
        assert_eq!(view.percent(), None);
    }
}
