//! 見た目のトークン。Tauri 版（Tailwind + shadcn）の色を egui に写したもの。
//!
//! 角丸・余白・文字サイズを行で共有する。テーマは `config.theme`（system / dark / light）に従う。

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke};

/// パネルの角丸。**窓の角丸はこれ 1 つだけ**（OS 側の丸めは
/// Windows で明示的に切る。`platform::unify_window_corners`）。
pub const RADIUS_PANEL: u8 = 14;
/// ウインドウ端から本文までの余白。パネルの背景・枠は**ウインドウ全面**に描き、
/// 本文だけをこの分だけ内側に置く（端に透明な帯を作らない）。
pub const PANEL_PADDING: f32 = 20.0;

/// システムのライト/ダークを決める。Windows のレジストリ値を最優先し、
/// 無ければ egui が拾った値、どちらも無ければダーク。
pub fn system_is_dark(registry: Option<bool>, egui: Option<bool>) -> bool {
    registry.or(egui).unwrap_or(true)
}

/// `system`（または未指定）のとき OS のテーマに追従する。
pub fn follows_system(theme: Option<&str>) -> bool {
    matches!(theme, None | Some("system"))
}

/// パネルの背景・枠を描く矩形。ウインドウのクライアント領域と一致させる
/// （以前は 6px 内側に縮めていたため、角丸の外側に透明な帯が見えていた）。
pub fn panel_rect(max: egui::Rect) -> egui::Rect {
    max
}

/// パネルの本文を置く矩形。
pub fn panel_inner(max: egui::Rect) -> egui::Rect {
    max.shrink(PANEL_PADDING)
}
pub const RADIUS_ROW: u8 = 8;
pub const RADIUS_BADGE: u8 = 6;

pub const TEXT_TITLE: f32 = 14.5;
pub const TEXT_SUB: f32 = 12.5;
pub const TEXT_INPUT: f32 = 18.0;
pub const TEXT_H1: f32 = 17.0;
pub const TEXT_BODY: f32 = 13.5;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_bg: Color32,
    pub warn: Color32,
    pub good: Color32,
    pub danger: Color32,
    /// エラー表示（トースト）の背景と、その上に載せる文字色。
    /// 文字と背景のコントラストは WCAG AA（4.5:1）以上。
    pub toast_bg: Color32,
    pub toast_fg: Color32,
    pub row_hover: Color32,
    pub row_selected: Color32,
    pub dark: bool,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgba_unmultiplied(0x14, 0x18, 0x20, 246),
            panel: Color32::from_rgb(0x1b, 0x20, 0x29),
            border: Color32::from_rgba_unmultiplied(255, 255, 255, 28),
            text: Color32::from_rgb(0xe7, 0xea, 0xf0),
            muted: Color32::from_rgb(0xa6, 0xaf, 0xbe),
            accent: Color32::from_rgb(0x4c, 0x8d, 0xff),
            accent_bg: Color32::from_rgba_unmultiplied(0x4c, 0x8d, 0xff, 40),
            warn: Color32::from_rgb(0xf0, 0xb4, 0x3c),
            good: Color32::from_rgb(0x4a, 0xde, 0x80),
            danger: Color32::from_rgb(0xf8, 0x71, 0x71),
            // 暗い面では明るい赤地に暗い文字（白だと 2.1:1 しか出ない）。
            toast_bg: Color32::from_rgb(0xf8, 0x71, 0x71),
            toast_fg: Color32::from_rgb(0x2b, 0x14, 0x14),
            row_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 12),
            row_selected: Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            dark: true,
        }
    }

    pub fn light() -> Self {
        Self {
            bg: Color32::from_rgba_unmultiplied(0xfa, 0xfa, 0xfb, 250),
            panel: Color32::from_rgb(0xff, 0xff, 0xff),
            border: Color32::from_rgba_unmultiplied(0, 0, 0, 28),
            text: Color32::from_rgb(0x18, 0x1b, 0x21),
            muted: Color32::from_rgb(0x62, 0x6a, 0x78),
            accent: Color32::from_rgb(0x25, 0x63, 0xeb),
            accent_bg: Color32::from_rgba_unmultiplied(0x25, 0x63, 0xeb, 28),
            warn: Color32::from_rgb(0xb4, 0x6d, 0x00),
            good: Color32::from_rgb(0x15, 0x80, 0x3d),
            danger: Color32::from_rgb(0xb9, 0x1c, 0x1c),
            // 明るい面では濃い赤地に白文字（6.1:1）。
            toast_bg: Color32::from_rgb(0xb9, 0x1c, 0x1c),
            toast_fg: Color32::from_rgb(0xff, 0xff, 0xff),
            row_hover: Color32::from_rgba_unmultiplied(0, 0, 0, 8),
            row_selected: Color32::from_rgba_unmultiplied(0, 0, 0, 16),
            dark: false,
        }
    }

    /// アクセント色（設定 `accent` の名前）。知らない名前は青。
    pub fn with_accent(mut self, name: Option<&str>) -> Self {
        let color = accent_color(name.unwrap_or(""));
        self.accent = color;
        self.accent_bg = Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            40,
        );
        self
    }

    pub fn title_font(&self) -> FontId {
        FontId::proportional(TEXT_TITLE)
    }

    pub fn sub_font(&self) -> FontId {
        FontId::proportional(TEXT_SUB)
    }
}

/// アクセント色の実体（設定画面の丸と本体で同じ関数を使う）。
pub fn accent_color(name: &str) -> Color32 {
    let rgb = match name {
        "violet" => (0x8b, 0x5c, 0xf6),
        "green" => (0x22, 0xc5, 0x5e),
        "orange" => (0xf9, 0x73, 0x16),
        "rose" => (0xf4, 0x3f, 0x5e),
        "cyan" => (0x06, 0xb6, 0xd4),
        "amber" => (0xf5, 0x9e, 0x0b),
        _ => (0x4c, 0x8d, 0xff),
    };
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

/// 警告帯の背景（ペアリング失敗）。
pub fn warning_bg(palette: &Palette) -> Color32 {
    let color = palette.warn;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26)
}

/// 成功帯の背景（更新の準備完了）。
pub fn success_bg(palette: &Palette) -> Color32 {
    let color = palette.good;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26)
}

/// 設定の theme から使う配色を決める。`system` は egui が拾った OS 設定に従う。
pub fn palette(theme: Option<&str>, system_dark: Option<bool>) -> Palette {
    match theme.unwrap_or("system") {
        "light" => Palette::light(),
        "dark" => Palette::dark(),
        _ => {
            if system_dark.unwrap_or(true) {
                Palette::dark()
            } else {
                Palette::light()
            }
        }
    }
}

/// egui 全体の見た目を配色に合わせる（既定の枠・文字色を上書きする）。
pub fn apply(ctx: &egui::Context, palette: &Palette) {
    ctx.set_theme(if palette.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    ctx.all_styles_mut(|style| {
    style.visuals.dark_mode = palette.dark;
    style.visuals.override_text_color = Some(palette.text);
    style.visuals.panel_fill = Color32::TRANSPARENT;
    style.visuals.window_fill = palette.panel;
    style.visuals.extreme_bg_color = palette.panel;
    style.visuals.faint_bg_color = palette.row_hover;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.border);
    style.visuals.widgets.inactive.bg_fill = palette.row_hover;
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text);
    style.visuals.widgets.hovered.bg_fill = palette.row_selected;
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text);
    style.visuals.widgets.active.bg_fill = palette.accent_bg;
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0, palette.text);
    // 角丸を Tauri 版の rounded-lg に寄せる。
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(8);
        widget.expansion = 1.0;
    }
    style.visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    style.visuals.selection.bg_fill = palette.accent_bg;
    style.visuals.selection.stroke = Stroke::new(1.0, palette.accent);
    style.visuals.hyperlink_color = palette.accent;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    });
}

/// 角丸の背景を描くだけの小さなヘルパー。
pub fn fill_rounded(ui: &egui::Ui, rect: egui::Rect, radius: u8, color: Color32) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_setting_picks_the_palette() {
        assert!(palette(Some("dark"), Some(false)).dark);
        assert!(!palette(Some("light"), Some(true)).dark);
        // system は OS の設定に従い、分からなければダーク。
        assert!(palette(Some("system"), None).dark);
        assert!(palette(Some("system"), Some(true)).dark);
        assert!(!palette(None, Some(false)).dark);
    }

    #[test]
    fn system_theme_prefers_the_registry_and_falls_back_to_dark() {
        // Windows のレジストリが最優先。
        assert!(!system_is_dark(Some(false), Some(true)));
        assert!(system_is_dark(Some(true), Some(false)));
        // レジストリが無ければ egui の値。
        assert!(!system_is_dark(None, Some(false)));
        assert!(system_is_dark(None, Some(true)));
        // どちらも無ければダーク。
        assert!(system_is_dark(None, None));
    }

    #[test]
    fn only_system_follows_the_os_theme() {
        assert!(follows_system(None));
        assert!(follows_system(Some("system")));
        assert!(!follows_system(Some("light")));
        assert!(!follows_system(Some("dark")));
    }

    #[test]
    fn the_panel_fills_the_window_and_only_the_content_is_inset() {
        let max = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 420.0));
        // 背景・枠はウインドウ全面（端に透明な帯を作らない）。
        assert_eq!(panel_rect(max), max);
        let inner = panel_inner(max);
        assert_eq!(inner.width(), 800.0 - PANEL_PADDING * 2.0);
        assert_eq!(inner.height(), 420.0 - PANEL_PADDING * 2.0);
    }

    #[test]
    fn unknown_accent_falls_back_to_blue() {
        let base = Palette::dark();
        assert_eq!(base.with_accent(Some("nope")).accent, base.accent);
        assert_ne!(
            base.with_accent(Some("violet")).accent,
            base.with_accent(None).accent
        );
    }
}
