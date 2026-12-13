//! 画面（コマンドパレット / 詳細 / 設定）。
//!
//! egui を触るのはこのモジュール（`ui/mod.rs` と `ui/settings_screen.rs`・
//! `ui/update.rs`）だけ。判断は `model.rs`、色は `theme.rs`、設定の写しは
//! `settings.rs` に置く。
//!
//! 画面は Tauri 版（`app/desktop/ui/src/App.tsx`）の見た目と操作を写している:
//! ↑↓ で移動、Enter で開く、Esc で戻る / 隠す、`@` で Bot 補完。
//!
//! **窓の大きさはここ 1 か所で決める**。描画は `ui.max_rect()`（= 窓の実サイズ、
//! egui の論理座標）をそのまま使い、窓へ返すのも [`clamp_height`] を通した同じ値だけ。
//! DPI 換算は egui が論理座標に寄せているので、ここでは行わない。

mod settings_screen;
mod update;

use std::time::SystemTime;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke,
    TextEdit, Ui, UiBuilder, Vec2,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use baton::cards::{Cards, InputSpec};
use baton::worker::Event;
use serde_json::json;

use crate::i18n;
use crate::model::{
    self, Detail, Group, Primary, QuestionState, Reply, Row, RowInput, RowKind, Tone, ViewState,
};
use crate::theme::{self, Palette};

pub use crate::settings::SettingsDraft;
pub use update::UpdateView;

pub(crate) const HEADER_H: f32 = 44.0;
pub(crate) const INPUT_H: f32 = 56.0;
pub(crate) const FOOTER_H: f32 = 32.0;
pub(crate) const ROW_H: f32 = 52.0;
/// 一覧の行の中の余白。Tauri 版の行（`px-2.5` / `gap-3` / アバター `h-7 w-7`）に合わせる。
pub(crate) const ROW_PADDING: f32 = 10.0;
pub(crate) const ROW_GAP: f32 = 12.0;
pub(crate) const ROW_AVATAR_RADIUS: f32 = 14.0;
pub(crate) const ROW_BADGE_GAP: f32 = 8.0;
/// 一覧の中の行間（`theme::apply` の `item_spacing.y`）。
const ROW_GAP_Y: f32 = 8.0;
/// 一覧の見出し 1 つぶんの高さ（見出しの上の余白 6 + 見出し + 行間）。
const GROUP_HEADING_H: f32 = 30.0;
/// 右寄せの基準。パネル本文の右端からこの分だけ内側に揃える（全画面で同じ x）。
/// エラー表示の行の高さ（更新バナーと同じ帯）。
pub(crate) const TOAST_H: f32 = 32.0;
pub(crate) const RIGHT_GUTTER: f32 = 10.0;

/// 右寄せの基準になる x（パネル本文の右端 - 10px）。
pub(crate) fn right_edge(ctx: &egui::Context) -> f32 {
    theme::panel_rect(ctx.content_rect()).right() - theme::PANEL_PADDING - RIGHT_GUTTER
}

/// 右寄せの子 UI。右端を [`right_edge`] に固定する。
///
/// `ui.with_layout(Layout::right_to_left(..))` は直前の要素との間隔（8px）ぶん右が
/// 内側に入るため、置く場所ごとに右端がばらつく。rect を明示して 1px もずらさない。
pub(crate) fn aligned_right(ui: &mut Ui, top: f32, bottom: f32) -> Ui {
    let left = ui.available_rect_before_wrap().left();
    let rect = Rect::from_min_max(
        egui::pos2(left, top),
        egui::pos2(right_edge(ui.ctx()), bottom),
    );
    ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    )
}
pub const MIN_HEIGHT: f32 = 360.0;
pub const MAX_HEIGHT: f32 = 560.0;

/// 一覧の上に出す帯（ペアリング・更新）の高さ。
/// 文言が長いものは中でスクロールさせるため、ここは固定にして高さを二重管理しない。
const PAIR_WAITING_H: f32 = 42.0;
const PAIR_FAILED_H: f32 = 124.0;
const UPDATE_BANNER_H: f32 = 42.0;

/// 窓の高さを 1 か所で決める（Tauri 版 `window_size_for` と同じ）。
pub fn clamp_height(height: f32) -> f32 {
    if !height.is_finite() {
        return MIN_HEIGHT;
    }
    height.clamp(MIN_HEIGHT, MAX_HEIGHT)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Screen {
    Palette,
    Detail(Detail),
    Settings,
}

/// ペアリングの表示状態（Tauri 版 `lib/pairing.ts` と同じ 3 状態）。
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PairingState {
    #[default]
    Idle,
    Waiting,
    Failed(String),
}

impl PairingState {
    pub fn is_idle(&self) -> bool {
        matches!(self, PairingState::Idle)
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self, PairingState::Waiting)
    }

    pub fn is_failed(&self) -> bool {
        matches!(self, PairingState::Failed(_))
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            PairingState::Idle => "idle",
            PairingState::Waiting => "waiting",
            PairingState::Failed(_) => "failed",
        }
    }
}

/// data-testid 相当の識別子。あとで `egui_kittest` から引く。
pub mod ids {
    pub const SETTINGS_DIALOG: &str = "settings-dialog";
    pub const SETTINGS_BACK: &str = "detail-back";
    pub const SETTINGS_HOTKEY: &str = "settings-hotkey";
    pub const SETTINGS_WATCH: &str = "settings-watch";
    pub const SETTINGS_DEFAULT_BOT: &str = "settings-default-bot";
    pub const SETTINGS_THEME: &str = "settings-theme";
    pub const SETTINGS_LANGUAGE: &str = "settings-language";
    pub const SETTINGS_AUTOSTART: &str = "settings-autostart";
    pub const SETTINGS_UPDATE_AUTO: &str = "settings-update-auto";
    pub const SETTINGS_UPDATE_APPLY: &str = "settings-update-apply";
    pub const SETTINGS_UPDATE_CHECK: &str = "settings-update-check";
    pub const SETTINGS_SAVE: &str = "action-submit";
    pub const SETTINGS_CANCEL: &str = "action-cancel";
    pub const PAIRING_PROGRESS: &str = "pairing-progress";
    pub const PAIRING_ERROR: &str = "pairing-error";
    pub const UPDATE_BANNER: &str = "update-banner";
    pub const UPDATE_CANCEL: &str = "update-cancel";
    pub const UPDATE_DOWNLOAD: &str = "update-download";
    pub const UPDATE_DOWNLOAD_PAGE: &str = "update-download-page";
    pub const UPDATE_RESTART: &str = "update-restart";
    pub const UPDATE_RETRY: &str = "update-retry";
    pub const UPDATE_PROGRESS: &str = "update-progress";
    pub const TARGET_CHIP: &str = "target-chip";
    pub const SETTINGS_BUTTON: &str = "settings-button";

    pub const ALL: &[&str] = &[
        SETTINGS_DIALOG,
        SETTINGS_BACK,
        SETTINGS_HOTKEY,
        SETTINGS_WATCH,
        SETTINGS_DEFAULT_BOT,
        SETTINGS_THEME,
        SETTINGS_LANGUAGE,
        SETTINGS_AUTOSTART,
        SETTINGS_UPDATE_AUTO,
        SETTINGS_UPDATE_APPLY,
        SETTINGS_UPDATE_CHECK,
        SETTINGS_SAVE,
        SETTINGS_CANCEL,
        PAIRING_PROGRESS,
        PAIRING_ERROR,
        UPDATE_BANNER,
        UPDATE_CANCEL,
        UPDATE_DOWNLOAD,
        UPDATE_DOWNLOAD_PAGE,
        UPDATE_RESTART,
        UPDATE_RETRY,
        UPDATE_PROGRESS,
        TARGET_CHIP,
        SETTINGS_BUTTON,
    ];
}

#[derive(Clone, Debug)]
struct Toast {
    message: String,
    until: f64,
}

/// 画面から外へ出す操作（ワーカー・設定・更新・終了）。
#[derive(Clone, Debug)]
pub enum UiAction {
    Send(String),
    AnswerQuestion {
        session_id: String,
        question_id: String,
        selected: Vec<String>,
        custom: String,
    },
    AnswerView {
        session_id: String,
        view_id: String,
        action: String,
        values: serde_json::Value,
    },
    /// 一覧の「送信先にする」（既定の送信先として保存する）。
    SelectDefaultBot(String),
    /// 設定を開く（保存済みの設定を読み直す）。
    OpenSettings,
    /// 設定の「更新」欄を開いて確認を始める（`update` の入力・操作から）。
    OpenUpdate,
    /// 設定の保存（画面を閉じる）。
    SaveSettings(SettingsDraft),
    /// 言語の即時保存（設定画面の言語欄だけは即時）。
    SetLanguage(String),
    CheckUpdate,
    DownloadUpdate,
    CancelUpdate,
    RestartUpdate,
    OpenDownloadPage,
    /// 失敗からやり直す（ダウンロードできた版があるなら再取得）。
    RetryUpdate { download: bool },
    Quit,
    Copy(String),
    Hide,
}

pub struct UiModel {
    pub show: bool,
    pub screen: Screen,
    pub input: String,
    pub selected: Option<usize>,
    pub target: Option<String>,
    /// 設定に保存された既定の送信先（送信成功後に戻る先）。
    pub default_bot: Option<String>,
    /// 送信を出して返信待ちか（成功したときだけ送信先を既定へ戻す）。
    pub pending_send: bool,
    pub pairing: PairingState,
    pub bots: Vec<String>,
    pub cards: Cards,
    pub replies: Vec<Reply>,
    pub lines: Vec<String>,
    pub status: String,
    pub watch_status: String,
    pub busy: bool,
    pub palette: Palette,
    pub version: String,
    pub reply_seq: u64,
    pub question: QuestionState,
    pub view: ViewState,
    pub detail_key: String,
    pub draft: SettingsDraft,
    /// 設定画面の「更新」欄の写し（`updater` から毎フレーム写す）。
    pub update: UpdateView,
    pub notes_expanded: bool,
    /// 設定を開いた次の数フレームで「更新」欄までスクロールする（残りフレーム数）。
    pub scroll_to_update: u8,
    /// Tab 補完の巡回状態（入力が変わったら捨てる）。
    pub mention_cycle: Option<model::MentionCycle>,
    pub host: Option<String>,
    pub device: Option<String>,
    pub config_path: String,
    pub window_height: f32,
    /// 一覧の中身の実測高さ（前フレーム）。窓の高さをこれに合わせる。
    pub list_content: f32,
    /// エラー帯の矩形（前フレーム。テストと重なり検査のため）。
    pub toast_rect: Option<Rect>,
    toast: Option<Toast>,
    md: CommonMarkCache,
    focus_input: bool,
    scroll_to_selected: bool,
}

impl UiModel {
    pub fn new(
        version: &str,
        palette: Palette,
        config: &baton::config::Config,
        config_path: String,
    ) -> Self {
        Self {
            show: true,
            screen: Screen::Palette,
            input: String::new(),
            selected: Some(0),
            target: config.default_bot.clone(),
            default_bot: config.default_bot.clone(),
            pending_send: false,
            pairing: PairingState::Idle,
            bots: Vec::new(),
            cards: Cards::default(),
            replies: Vec::new(),
            lines: Vec::new(),
            status: String::new(),
            watch_status: String::new(),
            busy: false,
            palette,
            version: version.to_string(),
            reply_seq: 0,
            question: QuestionState::new(),
            view: ViewState::default(),
            detail_key: String::new(),
            draft: SettingsDraft::from_config(config),
            update: UpdateView::default(),
            notes_expanded: false,
            scroll_to_update: 0,
            mention_cycle: None,
            host: config.host.as_ref().map(|host| host.name.clone()),
            device: config
                .identity
                .as_ref()
                .map(|identity| identity.device_id.clone()),
            config_path,
            window_height: 0.0,
            list_content: 0.0,
            toast_rect: None,
            toast: None,
            md: CommonMarkCache::default(),
            focus_input: true,
            scroll_to_selected: false,
        }
    }

    /// 設定を開き直す（保存済みの設定を読み直してから画面を出す）。
    pub fn open_settings_with(&mut self, config: &baton::config::Config) {
        self.draft = SettingsDraft::from_config(config);
        self.host = config.host.as_ref().map(|host| host.name.clone());
        self.notes_expanded = false;
        self.scroll_to_update = 0;
        self.screen = Screen::Settings;
    }

    /// 設定の「更新」欄を開く（`update` の入力・操作）。最初のフレームで下まで送る。
    pub fn open_settings_for_update(&mut self, config: &baton::config::Config) {
        self.open_settings_with(config);
        // 画面が組み上がるまで数フレームかかるので、少しのあいだ送り続ける。
        self.scroll_to_update = 4;
    }

    /// `updater` の状態を画面へ写す（描画は写しだけを見る）。
    pub fn sync_update(&mut self, view: UpdateView) {
        self.update = view;
    }

    /// 試験用: Bot 一覧を直接入れる（制御チャネル）。
    pub fn set_bots(&mut self, bots: Vec<String>) {
        self.bots = bots;
    }

    /// 試験用: ペアリングの表示状態を直接入れる（制御チャネル）。
    pub fn set_pairing(&mut self, state: PairingState) {
        self.pairing = state;
    }

    pub fn begin_pairing(&mut self) {
        self.pairing = PairingState::Waiting;
        self.busy = true;
    }

    pub fn fail_pairing(&mut self, message: impl Into<String>) {
        self.pairing = PairingState::Failed(message.into());
        self.busy = false;
    }

    /// 言語が変わったら、設定の写しも合わせる。
    /// バックエンドが作った状態文（監視・接続）は前の言語のままなので捨てる
    /// （次の周回で新しい言語で作り直される）。
    pub fn set_language(&mut self, code: &str) {
        self.draft.language = code.to_string();
        self.status.clear();
        self.watch_status.clear();
    }

    pub fn toast(&mut self, message: impl Into<String>, now: f64) {
        self.toast = Some(Toast {
            message: message.into(),
            until: now + 4.0,
        });
    }

    /// 返信を積む（同じ Bot の同じ文は 90 秒以内なら重複させない）。
    pub fn push_reply(&mut self, bot: String, text: String, now: SystemTime) {
        if self.replies.iter().any(|reply| {
            reply.bot == bot
                && reply.text == text
                && now
                    .duration_since(reply.at)
                    .map(|elapsed| elapsed.as_secs() < 90)
                    .unwrap_or(true)
        }) {
            return;
        }
        self.reply_seq += 1;
        self.replies.insert(
            0,
            Reply {
                id: self.reply_seq,
                bot,
                text,
                at: now,
            },
        );
        self.replies.truncate(20);
    }

    /// ワーカーのイベントを取り込む。
    ///
    /// 送信先の戻し（v0.6.2）はここが唯一の場所:
    /// - 返信が来た（= 送信成功）→ 既定の送信先へ戻す（未設定なら未設定）
    /// - エラー → **戻さない**（同じ宛先で送り直せるように）
    /// - 返信を伴わない完了（status など）→ 何もしない
    pub fn on_event(&mut self, event: Event, now: SystemTime, ui_time: f64) {
        match event {
            Event::Status(text) => self.status = text,
            Event::WatchStatus(text) => self.watch_status = text,
            Event::Bots(bots) => self.bots = bots,
            Event::Line(line) => {
                self.lines.push(line);
                if self.lines.len() > 40 {
                    let cut = self.lines.len() - 40;
                    self.lines.drain(..cut);
                }
            }
            Event::Reply { bot, text } => {
                self.push_reply(bot, text, now);
                self.busy = false;
                if self.pending_send {
                    self.pending_send = false;
                    self.target = self.default_bot.clone();
                }
                if self.pairing.is_waiting() {
                    self.pairing = PairingState::Idle;
                }
            }
            Event::Incoming { bot, text } => {
                self.push_reply(bot, text, now);
            }
            Event::Cards(cards) => {
                // 開いているカードが消えたら一覧へ戻す。
                if let Screen::Detail(Detail::Question(card)) = &self.screen {
                    if !cards.questions.iter().any(|item| item.id == card.id) {
                        self.back_to_palette();
                    }
                }
                if let Screen::Detail(Detail::View(card)) = &self.screen {
                    if !cards.views.iter().any(|item| item.id == card.id) {
                        self.back_to_palette();
                    }
                }
                self.cards = cards;
            }
            Event::Error(text) => {
                self.busy = false;
                // 失敗した送信は送信先を残す（同じ宛先で再送できるように）。
                self.pending_send = false;
                let was_pairing = self.pairing.is_waiting();
                self.toast(text.clone(), ui_time);
                self.status = text.clone();
                if was_pairing {
                    // ペアリング中のタイムアウトだけ、`lang.rs` の案内文に置き換える
                    // （Tauri 版 `describeError` と同じ）。それ以外の失敗は元の文言。
                    self.pairing = PairingState::Failed(pairing_message(&text));
                }
            }
            Event::Done => {
                self.busy = false;
                self.pending_send = false;
                if self.pairing.is_waiting() {
                    self.pairing = PairingState::Idle;
                }
            }
        }
    }

    fn back_to_palette(&mut self) {
        self.screen = Screen::Palette;
        self.question = QuestionState::new();
        self.view = ViewState::default();
        self.detail_key.clear();
        self.focus_input = true;
    }

    fn open_detail(&mut self, detail: Detail) {
        self.question = QuestionState::new();
        self.view = match &detail {
            Detail::View(card) => ViewState::new(card),
            _ => ViewState::default(),
        };
        self.detail_key = detail.key();
        self.screen = Screen::Detail(detail);
        self.selected = None;
    }

    fn rows(&self) -> Vec<Row> {
        model::rows_for(&RowInput {
            input: &self.input,
            target: self.target.as_deref(),
            cards: &self.cards,
            replies: &self.replies,
            bots: &self.bots,
        })
    }

    fn footer_text(&self) -> String {
        if self.busy {
            return i18n::t("app.busy").to_string();
        }
        if !self.watch_status.is_empty() {
            return self.watch_status.clone();
        }
        if !self.status.is_empty() {
            return self.status.clone();
        }
        i18n::t("app.preparing").to_string()
    }

    /// 1 フレーム描く。戻り値は外へ出す操作。
    pub fn show(&mut self, ui: &mut Ui, now: f64) -> Vec<UiAction> {
        let ctx = ui.ctx().clone();
        let mut actions = Vec::new();
        self.handle_keys(&ctx, &mut actions, now);
        theme::apply(&ctx, &self.palette);

        let height = self.desired_height(&ctx);
        self.apply_height(&ctx, height);

        let rect = theme::panel_rect(ui.max_rect());
        theme::fill_rounded(ui, rect, theme::RADIUS_PANEL, self.palette.bg);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(theme::RADIUS_PANEL),
            Stroke::new(1.0, self.palette.border),
            egui::StrokeKind::Inside,
        );
        let inner = theme::panel_inner(rect);
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
        match self.screen.clone() {
            Screen::Palette => self.ui_palette(&mut child, &mut actions, now),
            Screen::Detail(detail) => self.ui_detail(&mut child, &detail, &mut actions, now),
            Screen::Settings => self.ui_settings(&mut child, &mut actions, now),
        }

        self.draw_toast(&ctx, now);
        // 入力欄が空でも常に再描画を促す（時計・経過時間のためではなく、制御チャネルの応答性のため）。
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        actions
    }

    /* ---------------- キー操作 ---------------- */

    fn handle_keys(&mut self, ctx: &egui::Context, actions: &mut Vec<UiAction>, now: f64) {
        let escape = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let command_enter = ctx.input_mut(|input| {
            input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                || input.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)
        });
        let command_comma = ctx.input_mut(|input| {
            input.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)
                || input.consume_key(egui::Modifiers::CTRL, egui::Key::Comma)
        });
        let tab_pressed = ctx.input(|input| input.key_pressed(egui::Key::Tab))
            && !ctx.input(|input| input.modifiers.shift || input.modifiers.ctrl || input.modifiers.command || input.modifiers.alt);
        let down = ctx
            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
        let up =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
        let enter = ctx
            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));

        if escape {
            match &self.screen {
                Screen::Palette => actions.push(UiAction::Hide),
                _ => self.back_to_palette(),
            }
            return;
        }
        if command_comma {
            actions.push(UiAction::OpenSettings);
            return;
        }

        if tab_pressed {
            if let Screen::Palette = self.screen {
                if let Some(completion) =
                    model::complete_mention(&self.input, &self.bots, self.mention_cycle.as_ref())
                {
                    // 補完できるときだけ Tab を奪う（既定のフォーカス移動は壊さない）。
                    ctx.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
                    });
                    // v0.6.2: Tab で確定した `@Bot名` は **今回だけ** の宛先。
                    // `default_bot` には保存しない（保存するのは一覧の「送信先にする」と設定）。
                    self.input = completion.value;
                    self.mention_cycle = completion.cycle;
                    self.selected = Some(0);
                }
            }
        }

        match self.screen.clone() {
            Screen::Palette => {
                let rows = self.rows();
                if up {
                    self.selected = model::move_selection(rows.len(), self.selected, -1);
                    self.scroll_to_selected = true;
                }
                if down {
                    self.selected = model::move_selection(rows.len(), self.selected, 1);
                    self.scroll_to_selected = true;
                }
                if enter {
                    match self.selected.and_then(|index| rows.get(index)).cloned() {
                        Some(row) => self.activate(&row, actions, now),
                        None => self.submit_input(actions, now),
                    }
                }
            }
            Screen::Detail(detail) => {
                if command_enter {
                    self.submit_detail(&detail, actions, now);
                }
            }
            Screen::Settings => {}
        }
    }

    /// 一覧の行を実行する。
    fn activate(&mut self, row: &Row, actions: &mut Vec<UiAction>, now: f64) {
        match row.kind {
            RowKind::Send => self.submit_input(actions, now),
            RowKind::Card => {
                let detail = self
                    .cards
                    .questions
                    .iter()
                    .find(|card| card.id == row.id)
                    .map(|card| Detail::Question(card.clone()))
                    .or_else(|| {
                        self.cards
                            .views
                            .iter()
                            .find(|card| card.id == row.id)
                            .map(|card| Detail::View(card.clone()))
                    });
                if let Some(detail) = detail {
                    self.open_detail(detail);
                }
            }
            RowKind::Reply => {
                if let Some(reply) = self
                    .replies
                    .iter()
                    .find(|reply| reply.id.to_string() == row.id)
                    .cloned()
                {
                    self.open_detail(Detail::Reply(reply));
                }
            }
            RowKind::Bot => {
                self.target = Some(row.id.clone());
                self.input.clear();
                self.selected = Some(0);
                self.focus_input = true;
                if row.persist_target {
                    // 一覧の「送信先にする」= 既定の送信先として保存する。
                    self.default_bot = Some(row.id.clone());
                    actions.push(UiAction::SelectDefaultBot(row.id.clone()));
                }
                // `@` の候補から選ぶのは今回だけの宛先（保存しない）。
            }
            RowKind::Action => match row.id.as_str() {
                "status" => {
                    self.input.clear();
                    self.lines.clear();
                    self.busy = true;
                    actions.push(UiAction::Send("status".to_string()));
                }
                "pair" => {
                    self.input.clear();
                    // スピナーを出して待つ。10 秒で応答が無ければ worker が
                    // `lang.rs` の案内文つきで Error を返し、失敗表示に切り替わる。
                    self.begin_pairing();
                    actions.push(UiAction::Send("pair".to_string()));
                }
                "update" => {
                    // 設定の「更新」欄へ push 遷移して、そのまま確認を始める。
                    self.input.clear();
                    self.busy = false;
                    actions.push(UiAction::OpenUpdate);
                }
                "settings" => {
                    actions.push(UiAction::OpenSettings);
                }
                "quit" => actions.push(UiAction::Quit),
                _ => {}
            },
        }
    }

    /// 入力欄の内容を送る（送信先が無い素の文は送らない）。
    ///
    /// 組み立ては `model::plan_send`（Tauri 版 v0.6.3 の `planSend()` と同じ）。
    /// 本文の `@Bot名 ` は **その宛先を優先** し、本文からは取り除く
    /// （既定の送信先を二重に付けない）。送信行の宛先も同じ値になる。
    fn submit_input(&mut self, actions: &mut Vec<UiAction>, now: f64) {
        if self.input.trim().is_empty() {
            return;
        }
        let plan = model::plan_send(self.target.as_deref(), &self.input);
        let is_pair = plan.command == Some(model::SendCommand::Pair);
        let is_update = plan.command == Some(model::SendCommand::Update);
        // 別の操作を始めたら、前回のペアリング失敗の案内は片付ける。
        if self.pairing.is_failed() && !is_pair {
            self.pairing = PairingState::Idle;
        }
        // 送信先が決まらない素の文（`@ こんにちは` など）は送らずに案内する。
        if !model::decide_send(self.target.as_deref(), &self.input) {
            let message = i18n::t("app.send.no_target").to_string();
            self.input.clear();
            self.status = message.clone();
            self.toast(message, now);
            return;
        }
        // `update` は設定の更新欄を開く操作（送信ではない）。
        if is_update {
            self.input.clear();
            self.busy = false;
            actions.push(UiAction::OpenUpdate);
            return;
        }
        self.input.clear();
        self.busy = true;
        self.selected = Some(0);
        self.focus_input = true;
        // 返信が来たら（成功したら）送信先を既定へ戻す。ここでは印だけ付ける。
        self.pending_send = true;
        if is_pair {
            self.begin_pairing();
        }
        actions.push(UiAction::Send(plan.input));
    }

    /// 詳細画面の主操作（Cmd/Ctrl+Enter と固定バーのボタン）。
    fn submit_detail(&mut self, detail: &Detail, actions: &mut Vec<UiAction>, now: f64) {
        match detail {
            Detail::Question(card) => {
                if let Some((selected, custom)) = self.question.answer(card) {
                    self.busy = true;
                    actions.push(UiAction::AnswerQuestion {
                        session_id: card.session_id.clone(),
                        question_id: card.id.clone(),
                        selected,
                        custom,
                    });
                    self.back_to_palette();
                } else if card.multi_select || card.allow_custom {
                    self.toast(i18n::t("app.empty"), now);
                }
            }
            Detail::View(card) => {
                if let Some(primary) = model::view_primary(card) {
                    let (action, values) = match &primary {
                        Primary::Form(form) => (form.action.clone(), self.view.form_values(form)),
                        Primary::Button(action) => {
                            (action.action.clone(), self.view.payload(action.values.clone()))
                        }
                    };
                    self.busy = true;
                    actions.push(UiAction::AnswerView {
                        session_id: card.session_id.clone(),
                        view_id: card.id.clone(),
                        action,
                        values,
                    });
                    self.back_to_palette();
                }
            }
            Detail::Reply(_) => {}
        }
    }

    /* ---------------- コマンドパレット ---------------- */

    fn ui_palette(&mut self, ui: &mut Ui, actions: &mut Vec<UiAction>, now: f64) {
        let full = ui.available_rect_before_wrap();
        let header = Rect::from_min_size(full.min, Vec2::new(full.width(), HEADER_H));
        let input = Rect::from_min_size(
            egui::pos2(full.left(), header.bottom()),
            Vec2::new(full.width(), INPUT_H),
        );
        let footer = Rect::from_min_max(
            egui::pos2(full.left(), full.bottom() - FOOTER_H),
            full.max,
        );

        // 一覧の上に出す帯（ペアリング → 更新）。高さは固定で二重管理しない。
        let mut top = input.bottom();
        let pairing_banner = self.pairing_banner_height().map(|height| {
            let rect = Rect::from_min_size(
                egui::pos2(full.left(), top),
                Vec2::new(full.width(), height),
            );
            top += height;
            rect
        });
        let update_banner = self
            .update
            .ready()
            .then(|| {
                let rect = Rect::from_min_size(
                    egui::pos2(full.left(), top),
                    Vec2::new(full.width(), UPDATE_BANNER_H),
                );
                top += UPDATE_BANNER_H;
                rect
            });
        // エラーは浮かせず、入力欄の下に 1 行として流し込む（一覧はその分下がる）。
        let error_banner = self.toast.is_some().then(|| {
            let rect = Rect::from_min_size(
                egui::pos2(full.left(), top),
                Vec2::new(full.width(), TOAST_H),
            );
            top += TOAST_H;
            rect
        });
        self.toast_rect = error_banner;
        let list = Rect::from_min_max(
            egui::pos2(full.left(), top),
            egui::pos2(full.right(), footer.top()),
        );

        self.ui_palette_header(ui, header, actions);
        self.ui_input(ui, input, actions, now);
        if let Some(rect) = pairing_banner {
            self.ui_pairing_banner(ui, rect, now);
        }
        if let Some(rect) = update_banner {
            self.ui_update_banner(ui, rect, actions);
        }
        if let Some(rect) = error_banner {
            self.ui_error_banner(ui, rect, now);
        }
        let rows = self.ui_list(ui, list, actions, now);
        self.ui_footer(ui, footer, &rows);
    }

    /// ペアリングの帯の高さ（出さないときは `None`）。
    fn pairing_banner_height(&self) -> Option<f32> {
        match self.pairing {
            PairingState::Idle => None,
            PairingState::Waiting => Some(PAIR_WAITING_H),
            PairingState::Failed(_) => Some(PAIR_FAILED_H),
        }
    }

    /// ペアリング中はスピナー、失敗したら案内文（`lang.rs` の文面）を出す。
    fn ui_pairing_banner(&mut self, ui: &mut Ui, rect: Rect, now: f64) {
        let palette = self.palette;
        match &self.pairing {
            PairingState::Idle => {}
            PairingState::Waiting => {
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(rect.shrink2(Vec2::new(10.0, 6.0)))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                child.push_id(ids::PAIRING_PROGRESS, |ui| {
                    draw_spinner(ui, now, palette.accent);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(i18n::t("pairing.waiting"))
                            .size(13.0)
                            .color(palette.muted),
                    );
                });
            }
            PairingState::Failed(message) => {
                let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(
                    Vec2::new(10.0, 4.0),
                )));
                child.push_id(ids::PAIRING_ERROR, |ui| {
                    egui::Frame::NONE
                        .fill(theme::warning_bg(&palette))
                        .corner_radius(CornerRadius::same(9))
                        .stroke(Stroke::new(1.0, palette.warn))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(i18n::t("pairing.failed"))
                                    .size(12.5)
                                    .strong()
                                    .color(palette.warn),
                            );
                            egui::ScrollArea::vertical()
                                .id_salt("pairing-hint")
                                .max_height(PAIR_FAILED_H - 40.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(message)
                                                .size(12.5)
                                                .color(palette.text),
                                        )
                                        .wrap(),
                                    );
                                });
                        });
                });
            }
        }
    }

    /// 自動更新の「準備ができました［再起動して更新］」。
    fn ui_update_banner(&mut self, ui: &mut Ui, rect: Rect, actions: &mut Vec<UiAction>) {
        let palette = self.palette;
        let version = self.update.version.clone().unwrap_or_default();
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(10.0, 4.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.push_id(ids::UPDATE_BANNER, |ui| {
            egui::Frame::NONE
                .fill(theme::success_bg(&palette))
                .corner_radius(CornerRadius::same(9))
                .stroke(Stroke::new(1.0, palette.good))
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(i18n::tf(
                                    "app.update.ready",
                                    &[("version", &version)],
                                ))
                                .size(13.0)
                                .color(palette.text),
                            )
                            .truncate(),
                        );
                        let row = ui.available_rect_before_wrap();
                        let mut right = aligned_right(ui, row.top(), row.bottom());
                        if right
                            .button(RichText::new(i18n::t("app.update.restart")).size(13.0))
                            .clicked()
                        {
                            actions.push(UiAction::RestartUpdate);
                        }
                    });
                });
        });
    }

    fn ui_palette_header(&mut self, ui: &mut Ui, rect: Rect, actions: &mut Vec<UiAction>) {
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(0.0, 6.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.label(
            RichText::new("Baton")
                .size(14.0)
                .strong()
                .color(self.palette.text),
        );
        child.label(
            RichText::new(&self.version)
                .size(12.0)
                .color(self.palette.muted),
        );
        let (row_top, row_bottom) = (child.max_rect().top(), child.max_rect().bottom());
        let mut right = aligned_right(&mut child, row_top, row_bottom);
        right.push_id(ids::SETTINGS_BUTTON, |ui| {
            if ui
                .button(RichText::new(i18n::t("app.settings.aria")).size(12.5))
                .clicked()
            {
                actions.push(UiAction::OpenSettings);
            }
        });
        // 送信先（未設定なら「Bot を選ぶ」）。押すと未設定へ戻す（今回だけの宛先）。
        let label = match &self.target {
            Some(target) => target.clone(),
            None => i18n::t("app.target.none").to_string(),
        };
        right.push_id(ids::TARGET_CHIP, |ui| {
            if ui
                .button(RichText::new(format!("→ {label}")).size(12.5))
                .on_hover_text(i18n::t("app.target.tooltip"))
                .clicked()
            {
                self.target = None;
                self.input.clear();
                self.focus_input = true;
            }
        });
        ui.painter().line_segment(
            [
                egui::pos2(rect.left(), rect.bottom()),
                egui::pos2(rect.right(), rect.bottom()),
            ],
            Stroke::new(1.0, self.palette.border),
        );
    }

    fn ui_input(&mut self, ui: &mut Ui, rect: Rect, _actions: &mut Vec<UiAction>, _now: f64) {
        let palette = self.palette;
        // 左にアイコン、右に Esc。入力欄はその間だけを使う（文字が右端で切れない）。
        let esc_width = 34.0;
        let icon_center = egui::pos2(rect.left() + 18.0, rect.center().y);
        ui.painter()
            .circle_stroke(icon_center, 5.0, Stroke::new(1.4, palette.muted));
        ui.painter().line_segment(
            [
                icon_center + Vec2::new(3.6, 3.6),
                icon_center + Vec2::new(8.0, 8.0),
            ],
            Stroke::new(1.4, palette.muted),
        );

        let field_rect = Rect::from_min_max(
            egui::pos2(rect.left() + 34.0, rect.top() + 6.0),
            egui::pos2(rect.right() - esc_width, rect.bottom() - 6.0),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(field_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let input_id = egui::Id::new("cmd-input");
        if self.focus_input {
            child.ctx().memory_mut(|memory| memory.request_focus(input_id));
            self.focus_input = false;
        }
        let placeholder = if self.target.is_none() {
            i18n::t("app.placeholder.none").to_string()
        } else {
            i18n::tf(
                "app.placeholder",
                &[("target", self.target.as_deref().unwrap_or(""))],
            )
        };
        // 文字の行高 + 上下の余白 = 入力欄の高さ。固定の 28px に押し込むと、
        // 行送りのほうが高くて文字が上にずれる（実測で帯の中心より 7px 上）。
        let font = FontId::proportional(theme::TEXT_INPUT);
        let margin_y = 4.0;
        let field_height = child.ctx().fonts_mut(|fonts| fonts.row_height(&font)) + margin_y * 2.0;
        let field = Rect::from_center_size(
            field_rect.center(),
            Vec2::new(field_rect.width(), field_height),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(field)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let response = child.add_sized(
            [field.width(), field_height],
            TextEdit::singleline(&mut self.input)
                .id(input_id)
                .hint_text(placeholder)
                .font(font)
                .frame(egui::Frame::NONE)
                .margin(Vec2::new(2.0, margin_y))
                .vertical_align(Align::Center),
        );
        // 入力欄の名前（読み上げと `egui_kittest` の両方で使う）。
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::accesskit::Role::TextInput, true, i18n::t("app.input.aria"))
        });
        if response.changed() {
            self.selected = Some(0);
            self.mention_cycle = None;
        }

        let esc_rect = Rect::from_min_max(
            egui::pos2(rect.right() - esc_width, rect.top()),
            egui::pos2(right_edge(ui.ctx()), rect.bottom()),
        );
        let mut esc = ui.new_child(
            UiBuilder::new()
                .max_rect(esc_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        // RTL の ui では Label が galley を rect の右端から描くため、左揃えを明示する
        // （rect 自体は右寄せで確保されている）。
        esc.add(
            egui::Label::new(RichText::new("Esc").size(11.0).color(palette.muted))
                .halign(Align::LEFT),
        );

        ui.painter().line_segment(
            [
                egui::pos2(rect.left(), rect.bottom()),
                egui::pos2(rect.right(), rect.bottom()),
            ],
            Stroke::new(1.0, palette.border),
        );
    }

    fn ui_list(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        actions: &mut Vec<UiAction>,
        now: f64,
    ) -> Vec<Row> {
        let rows = self.rows();
        if let Some(index) = self.selected {
            if index >= rows.len() {
                self.selected = if rows.is_empty() { None } else { Some(rows.len() - 1) };
            }
        }
        let pw = self.palette;
        let selected = self.selected;
        let scroll_to = self.scroll_to_selected;
        self.scroll_to_selected = false;
        let mut clicked: Option<Row> = None;
        let mut hovered_index: Option<usize> = None;
        // ポインタが **動いたときだけ** 選択を移す（Tauri 版 cmdk と同じ）。
        // 止まったままのポインタで選択を上書きすると、入力中に Enter が
        // 別の行（返信など）を開いてしまう。
        let pointer_moved = ui.input(|input| input.pointer.delta() != Vec2::ZERO);

        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(Vec2::new(0.0, 4.0))));
        let output = egui::ScrollArea::vertical()
            .id_salt("palette-list")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                if rows.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(i18n::t("app.empty"))
                                .size(14.0)
                                .color(pw.muted),
                        );
                    });
                    return;
                }
                let mut group: Option<Group> = None;
                let card_count = self.cards.len();
                for (index, row) in rows.iter().enumerate() {
                    if group != Some(row.group) {
                        group = Some(row.group);
                        ui.add_space(6.0);
                        let color = if row.group == Group::Questions {
                            pw.warn
                        } else {
                            pw.muted
                        };
                        ui.horizontal(|ui| {
                            // 行のアバターの左端（10px）に揃える。
                            ui.add_space(ROW_PADDING);
                            ui.label(
                                RichText::new(row.group.heading(card_count))
                                    .size(12.0)
                                    .color(color),
                            );
                        });
                    }
                    let response = self.ui_row(ui, row, selected == Some(index), &pw);
                    if response.clicked() {
                        clicked = Some(row.clone());
                    }
                    if response.hovered() {
                        hovered_index = Some(index);
                    }
                    if scroll_to && selected == Some(index) {
                        response.scroll_to_me(Some(Align::Center));
                    }
                }
                ui.add_space(8.0);
            });
        // 一覧の中身の高さ（末尾の余白まで含む）。窓の高さをこれに合わせる。
        self.list_content = output.content_size.y;

        if pointer_moved {
            if let Some(index) = hovered_index {
                self.selected = Some(index);
            }
        }
        if let Some(row) = clicked {
            self.selected = rows.iter().position(|item| item == &row);
            self.activate(&row, actions, now);
        }
        rows
    }

    fn ui_row(&self, ui: &mut Ui, row: &Row, selected: bool, palette: &Palette) -> egui::Response {
        let width = ui.available_width();
        // 行ごとに固定の Id を振る（data-testid 相当。あとで egui_kittest から引く）。
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW_H), Sense::hover());
        let response = ui.interact(rect, egui::Id::new(row.widget_key()), Sense::click());
        // data-testid 相当の識別子を AccessKit にも載せる（`egui_kittest` が名前で引ける。
        // 読み上げにも「行の題名 + 識別子」で届く）。
        let label = if row.subtitle.is_empty() {
            format!("{} [{}]", row.title, row.widget_key())
        } else {
            format!("{} · {} [{}]", row.title, row.subtitle, row.widget_key())
        };
        response.widget_info(|| {
            if selected {
                egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, true, label.clone())
            } else {
                egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, label.clone())
            }
        });
        if selected {
            theme::fill_rounded(ui, rect, theme::RADIUS_ROW, palette.row_selected);
        } else if response.hovered() {
            theme::fill_rounded(ui, rect, theme::RADIUS_ROW, palette.row_hover);
        }

        // 題名と補足を 1 つの塊として測り、行の上下中央に置く（Tauri 版の `items-center` と
        // `leading-snug` 相当）。以前は上から 7px の位置に 8px 空けて積んでいたため、
        // 塊が下へずれて補足が行の下端に寄っていた。
        let title_font = FontId::proportional(theme::TEXT_TITLE);
        let sub_font = FontId::proportional(theme::TEXT_SUB);
        let title_galley = ui
            .painter()
            .layout_no_wrap(row.title.clone(), title_font, palette.text);
        let subtitle_galley = (!row.subtitle.is_empty()).then(|| {
            ui.painter()
                .layout_no_wrap(row.subtitle.clone(), sub_font, palette.muted)
        });
        let text_height = title_galley.size().y
            + subtitle_galley
                .as_ref()
                .map_or(0.0, |galley| galley.size().y);
        let badge = row
            .badge
            .as_ref()
            .map(|badge| (badge, badge_size(ui, badge)));
        let layout = row_layout(rect, text_height, badge.as_ref().map(|(_, size)| size.x));

        // アバター
        ui.painter()
            .circle_filled(layout.avatar_center, ROW_AVATAR_RADIUS, palette.accent_bg);
        ui.painter().text(
            layout.avatar_center,
            Align2::CENTER_CENTER,
            model::avatar_text(&row.avatar),
            FontId::proportional(12.5),
            palette.accent,
        );

        // バッジ（右）
        if let Some((badge, size)) = badge {
            let badge_rect = Rect::from_min_size(
                egui::pos2(layout.badge_right - size.x, rect.center().y - size.y / 2.0),
                size,
            );
            draw_badge(ui, badge, row.badge_tone, palette, badge_rect);
        }

        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(layout.text)
                .layout(Layout::top_down(Align::LEFT)),
        );
        // 題名と補足は隙間なく積む（行間はフォントの行送りだけ）。
        child.spacing_mut().item_spacing.y = 0.0;
        child.add(
            egui::Label::new(
                RichText::new(&row.title)
                    .size(theme::TEXT_TITLE)
                    .color(palette.text),
            )
            .truncate(),
        );
        if !row.subtitle.is_empty() {
            child.add(
                egui::Label::new(
                    RichText::new(&row.subtitle)
                        .size(theme::TEXT_SUB)
                        .color(palette.muted),
                )
                .truncate(),
            );
        }
        response
    }

    fn ui_footer(&self, ui: &mut Ui, rect: Rect, rows: &[Row]) {
        let _ = rows;
        // 右側のキーヒントの幅を先に測り、左の状態文には残りだけを渡す
        // （長い状態文がヒントと重ならないようにする）。
        let hints = [
            ("Esc", "app.hint.hide"),
            ("@", "app.hint.bot"),
            ("Enter", "app.hint.open"),
            ("↑↓", "app.hint.move"),
        ];
        let mut hints_width = 0.0;
        for (keys, key) in hints {
            let galley = ui.painter().layout_no_wrap(
                format!("{keys} {}", i18n::t(key)),
                FontId::proportional(11.0),
                self.palette.muted,
            );
            hints_width += galley.size().x + 10.0;
        }
        let inner = rect.shrink2(Vec2::new(4.0, 4.0));
        let right_x = right_edge(ui.ctx());
        let right = Rect::from_min_max(
            egui::pos2((right_x - hints_width).max(inner.left()), inner.top()),
            egui::pos2(right_x, inner.bottom()),
        );
        let left = Rect::from_min_max(inner.min, egui::pos2(right.left(), inner.bottom()));

        let mut status = ui.new_child(
            UiBuilder::new()
                .max_rect(left)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let dot = if self.busy || !self.cards.is_empty() {
            self.palette.warn
        } else {
            self.palette.good
        };
        status.painter().circle_filled(
            egui::pos2(rect.left() + 8.0, rect.center().y),
            3.0,
            dot,
        );
        status.add_space(12.0);
        status.add(
            egui::Label::new(
                RichText::new(self.footer_text())
                    .size(11.5)
                    .color(self.palette.muted),
            )
            .truncate(),
        );

        let mut hint_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(right)
                .layout(Layout::right_to_left(Align::Center)),
        );
        for (keys, key) in hints {
            hint_ui.add(
                egui::Label::new(
                    RichText::new(format!("{keys} {}", i18n::t(key)))
                        .size(11.0)
                        .color(self.palette.muted),
                )
                .halign(Align::LEFT),
            );
        }
    }

    /* ---------------- 詳細（push 遷移） ---------------- */

    fn ui_detail(
        &mut self,
        ui: &mut Ui,
        detail: &Detail,
        actions: &mut Vec<UiAction>,
        now: f64,
    ) {
        let full = ui.available_rect_before_wrap();
        let header = Rect::from_min_size(full.min, Vec2::new(full.width(), HEADER_H));
        let footer_h = if matches!(detail, Detail::Reply(_)) {
            44.0
        } else {
            56.0
        };
        let footer = Rect::from_min_max(
            egui::pos2(full.left(), full.bottom() - footer_h),
            full.max,
        );
        let body = Rect::from_min_max(
            egui::pos2(full.left(), header.bottom()),
            egui::pos2(full.right(), footer.top()),
        );

        self.ui_detail_header(ui, header, detail);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        egui::ScrollArea::vertical()
            .id_salt("detail-body")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.add_space(6.0);
                match detail {
                    Detail::Question(card) => self.ui_question_body(ui, card, actions),
                    Detail::View(card) => self.ui_view_body(ui, card, actions),
                    Detail::Reply(reply) => self.ui_reply_body(ui, reply, actions),
                }
                ui.add_space(8.0);
            });
        self.ui_detail_footer(ui, footer, detail, actions, now);
    }

    fn ui_detail_header(&mut self, ui: &mut Ui, rect: Rect, detail: &Detail) {
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(0.0, 6.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        if child
            .button(RichText::new(format!("← {}", i18n::t("detail.back"))).size(12.5))
            .clicked()
        {
            self.back_to_palette();
        }
        child.label(
            RichText::new(detail.bot())
                .size(12.5)
                .color(self.palette.muted),
        );
        child.label(RichText::new("›").size(12.0).color(self.palette.muted));
        child.add(
            egui::Label::new(
                RichText::new(detail.crumb())
                    .size(12.5)
                    .color(self.palette.text),
            )
            .truncate(),
        );
        let (row_top, row_bottom) = (child.max_rect().top(), child.max_rect().bottom());
        let mut right = aligned_right(&mut child, row_top, row_bottom);
        right.add(
            egui::Label::new(
                RichText::new(format!("Esc {}", i18n::t("detail.back")))
                    .size(11.0)
                    .color(self.palette.muted),
            )
            .halign(Align::LEFT),
        );
        ui.painter().line_segment(
            [
                egui::pos2(rect.left(), rect.bottom()),
                egui::pos2(rect.right(), rect.bottom()),
            ],
            Stroke::new(1.0, self.palette.border),
        );
    }

    fn ui_question_body(
        &mut self,
        ui: &mut Ui,
        card: &baton::cards::QuestionCard,
        actions: &mut Vec<UiAction>,
    ) {
        let palette = self.palette;
        ui.add(
            egui::Label::new(
                RichText::new(&card.question)
                    .size(theme::TEXT_H1)
                    .strong()
                    .color(palette.text),
            )
            .wrap(),
        );
        let hint = if card.multi_select {
            format!("{}{}", card.bot, i18n::t("detail.multi.hint"))
        } else {
            card.bot.clone()
        };
        ui.label(RichText::new(hint).size(12.5).color(palette.muted));
        if let Some(detail) = &card.detail {
            ui.label(RichText::new(detail).size(13.0).color(palette.muted));
        }
        ui.add_space(10.0);

        let mut single_choice: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            for option in &card.options {
                if card.multi_select {
                    let checked = self.question.selected.iter().any(|item| item == &option.label);
                    let text = RichText::new(format!(
                        "{} {}",
                        if checked { "☑" } else { "☐" },
                        option.label
                    ))
                    .size(14.0)
                    .color(if checked { palette.text } else { palette.text });
                    let button = egui::Button::new(text)
                        .fill(if checked { palette.accent_bg } else { palette.row_hover })
                        .stroke(Stroke::new(
                            1.0,
                            if checked { palette.accent } else { palette.border },
                        ));
                    if ui.add(button).clicked() {
                        self.question.toggle(&option.label);
                    }
                } else if ui
                    .add(
                        egui::Button::new(RichText::new(&option.label).size(14.0))
                            .fill(palette.row_hover)
                            .stroke(Stroke::new(1.0, palette.border)),
                    )
                    .on_hover_text(option.description.clone().unwrap_or_default())
                    .clicked()
                {
                    single_choice = Some(option.label.clone());
                }
            }
        });
        if let Some(label) = single_choice {
            self.busy = true;
            actions.push(UiAction::AnswerQuestion {
                session_id: card.session_id.clone(),
                question_id: card.id.clone(),
                selected: vec![label],
                custom: String::new(),
            });
            self.back_to_palette();
        }

        if card.allow_custom {
            ui.add_space(10.0);
            let label = ui.label(
                RichText::new(i18n::t("detail.custom.label"))
                    .size(12.5)
                    .color(palette.muted),
            );
            ui.add(
                TextEdit::multiline(&mut self.question.custom)
                    .hint_text(i18n::t("detail.custom.placeholder"))
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .font(FontId::proportional(14.0))
                    .vertical_align(Align::Center),
            )
            .labelled_by(label.id);
        }
    }

    fn ui_view_body(
        &mut self,
        ui: &mut Ui,
        card: &baton::cards::ViewCard,
        actions: &mut Vec<UiAction>,
    ) {
        let palette = self.palette;
        ui.add(
            egui::Label::new(
                RichText::new(&card.title)
                    .size(theme::TEXT_H1)
                    .strong()
                    .color(palette.text),
            )
            .wrap(),
        );
        ui.label(RichText::new(&card.bot).size(12.5).color(palette.muted));
        for note in &card.notes {
            ui.add(
                egui::Label::new(RichText::new(note).size(13.0).color(palette.muted)).wrap(),
            );
        }

        if !card.inputs.is_empty() {
            ui.add_space(8.0);
            egui::Frame::NONE
                .fill(palette.row_hover)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    for spec in &card.inputs {
                        self.ui_input_spec(ui, spec);
                    }
                });
        }

        if let Some(form) = &card.form {
            ui.add_space(8.0);
            for field in &form.fields {
                let label = ui.label(
                    RichText::new(&field.label)
                        .size(12.5)
                        .color(palette.muted),
                );
                if field.read_only {
                    ui.label(RichText::new(&field.value).size(14.0).color(palette.text));
                } else if field.multiline {
                    let mut value = self
                        .view
                        .fields
                        .get(&field.id)
                        .cloned()
                        .unwrap_or_default();
                    let response = ui
                        .add(
                            TextEdit::multiline(&mut value)
                                .hint_text(field.placeholder.clone().unwrap_or_default())
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .font(FontId::proportional(14.0))
                                .vertical_align(Align::Center),
                        )
                        .labelled_by(label.id);
                    if response.changed() {
                        self.view.fields.insert(field.id.clone(), value);
                    }
                } else {
                    let mut value = self
                        .view
                        .fields
                        .get(&field.id)
                        .cloned()
                        .unwrap_or_default();
                    let response = ui
                        .add(
                            TextEdit::singleline(&mut value)
                                .hint_text(field.placeholder.clone().unwrap_or_default())
                                .desired_width(f32::INFINITY)
                                .font(FontId::proportional(14.0))
                                .vertical_align(Align::Center),
                        )
                        .labelled_by(label.id);
                    if response.changed() {
                        self.view.fields.insert(field.id.clone(), value);
                    }
                }
                ui.add_space(4.0);
            }
        }

        // 2 つ目以降のボタン（最初の 1 つは固定バー）。
        if card.actions.len() > 1 {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for action in card.actions.iter().skip(1) {
                    if ui.button(RichText::new(&action.label).size(14.0)).clicked() {
                        self.busy = true;
                        actions.push(UiAction::AnswerView {
                            session_id: card.session_id.clone(),
                            view_id: card.id.clone(),
                            action: action.action.clone(),
                            values: self.view.payload(action.values.clone()),
                        });
                        self.back_to_palette();
                    }
                }
            });
        }
    }

    fn ui_input_spec(&mut self, ui: &mut Ui, spec: &InputSpec) {
        let palette = self.palette;
        let label = ui
            .horizontal(|ui| {
                ui.label(RichText::new(model::input_label(spec)).size(12.5).color(palette.muted))
            })
            .inner;
        let id = spec.id().to_string();
        match spec {
            InputSpec::Slider {
                min,
                max,
                step,
                unit,
                ..
            } => {
                let mut value = self
                    .view
                    .inputs
                    .get(&id)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(*min);
                let mut slider = egui::Slider::new(&mut value, *min..=*max);
                if let Some(step) = step {
                    slider = slider.step_by(*step);
                }
                if let Some(unit) = unit {
                    slider = slider.suffix(format!(" {unit}"));
                }
                if ui.add(slider).labelled_by(label.id).changed() {
                    self.view.set_input(&id, json!(value));
                }
            }
            InputSpec::Number {
                min,
                max,
                step,
                unit,
                ..
            } => {
                let mut value = self
                    .view
                    .inputs
                    .get(&id)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let mut drag = egui::DragValue::new(&mut value);
                if let Some(min) = min {
                    drag = drag.range(*min..=max.unwrap_or(f64::MAX));
                }
                if let Some(step) = step {
                    drag = drag.speed(*step);
                }
                if let Some(unit) = unit {
                    drag = drag.suffix(format!(" {unit}"));
                }
                if ui.add(drag).labelled_by(label.id).changed() {
                    self.view.set_input(&id, json!(value));
                }
            }
            InputSpec::Choice { options, value, .. } => {
                let current = self
                    .view
                    .inputs
                    .get(&id)
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| value.clone());
                let label = options
                    .iter()
                    .find(|option| option.value == current)
                    .map(|option| option.label.clone())
                    .unwrap_or_else(|| current.clone());
                let combo = egui::ComboBox::from_id_salt(format!("choice-{id}"))
                    .selected_text(label.clone())
                    .show_ui(ui, |ui| {
                        for option in options {
                            if ui
                                .selectable_label(option.value == current, &option.label)
                                .clicked()
                            {
                                self.view
                                    .set_input(&id, json!(option.value.clone()));
                            }
                        }
                    });
                combo.response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::accesskit::Role::ComboBox,
                        true,
                        format!("{}: {}", model::input_label(spec), label),
                    )
                });
            }
            InputSpec::Toggle { value, .. } => {
                let mut on = self
                    .view
                    .inputs
                    .get(&id)
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(*value);
                if ui.checkbox(&mut on, "").labelled_by(label.id).changed() {
                    self.view.set_input(&id, json!(on));
                }
            }
        }
    }

    fn ui_reply_body(&mut self, ui: &mut Ui, reply: &Reply, actions: &mut Vec<UiAction>) {
        let palette = self.palette;
        ui.horizontal(|ui| {
            let center = ui.cursor().min + Vec2::new(14.0, 14.0);
            ui.painter()
                .circle_filled(center, 13.0, palette.accent_bg);
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                model::avatar_text(&reply.bot),
                FontId::proportional(12.0),
                palette.accent,
            );
            ui.add_space(30.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(&reply.bot)
                        .size(14.0)
                        .color(palette.text),
                );
                ui.label(
                    RichText::new(model::time_of(reply.at))
                        .size(11.5)
                        .color(palette.muted),
                );
            });
            let row = ui.available_rect_before_wrap();
            let mut right = aligned_right(ui, row.top(), row.bottom());
            if right
                .button(RichText::new(i18n::t("detail.copy")).size(12.0))
                .clicked()
            {
                actions.push(UiAction::Copy(reply.text.clone()));
            }
        });
        ui.add_space(6.0);
        ui.scope(|ui| {
            ui.style_mut().interaction.selectable_labels = true;
            CommonMarkViewer::new().show(ui, &mut self.md, &reply.text);
        });
    }

    fn ui_detail_footer(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        detail: &Detail,
        actions: &mut Vec<UiAction>,
        now: f64,
    ) {
        let palette = self.palette;
        ui.painter().line_segment(
            [
                egui::pos2(rect.left(), rect.top()),
                egui::pos2(rect.right(), rect.top()),
            ],
            Stroke::new(1.0, palette.border),
        );
        let mut child = aligned_right(ui, rect.top() + 8.0, rect.bottom() - 8.0);
        let cancel_label = match detail {
            Detail::View(card) if card.form.is_some() => card
                .form
                .as_ref()
                .map(|form| form.cancel_label.clone())
                .unwrap_or_else(|| i18n::t("detail.back").to_string()),
            _ => i18n::t("detail.back").to_string(),
        };

        // 主操作（reply は無し。choice だけの質問はボタンで即答）。
        let mut primary: Option<(String, bool)> = None;
        match detail {
            Detail::Question(card) => {
                if let Some(label) = self.question.submit_label(card) {
                    primary = Some((label, self.question.can_submit(card)));
                }
            }
            Detail::View(card) => {
                if let Some(action) = model::view_primary(card) {
                    primary = Some((action.label(), true));
                }
            }
            Detail::Reply(_) => {}
        }

        let mut do_submit = false;
        if let Some((label, enabled)) = &primary {
            let button = egui::Button::new(RichText::new(label).size(13.5))
                .fill(if *enabled {
                    palette.accent_bg
                } else {
                    palette.row_hover
                })
                .stroke(Stroke::new(
                    1.0,
                    if *enabled { palette.accent } else { palette.border },
                ));
            if child.add_enabled(*enabled, button).clicked() {
                do_submit = true;
            }
            child.label(
                RichText::new(enter_hint())
                    .size(11.0)
                    .color(palette.muted),
            );
        }
        let mut do_cancel = false;
        if child
            .button(RichText::new(&cancel_label).size(13.0))
            .clicked()
        {
            do_cancel = true;
        }

        if do_cancel {
            if let Detail::View(card) = detail {
                if let Some(form) = &card.form {
                    self.busy = true;
                    actions.push(UiAction::AnswerView {
                        session_id: card.session_id.clone(),
                        view_id: card.id.clone(),
                        action: form.action.clone(),
                        values: self.view.payload(json!({ "canceled": true })),
                    });
                    self.back_to_palette();
                    return;
                }
            }
            self.back_to_palette();
        }
        if do_submit {
            self.submit_detail(detail, actions, now);
        }
    }

    /* ---------------- 外から操作する（制御チャネル・試験） ---------------- */

    /// Enter を押したのと同じ。
    pub fn press_enter(&mut self, actions: &mut Vec<UiAction>, now: f64) {
        match self.screen.clone() {
            Screen::Palette => {
                let rows = self.rows();
                match self.selected.and_then(|index| rows.get(index)).cloned() {
                    Some(row) => self.activate(&row, actions, now),
                    None => self.submit_input(actions, now),
                }
            }
            Screen::Detail(detail) => self.submit_detail(&detail, actions, now),
            Screen::Settings => {}
        }
    }

    /// `kind:id` の行を選んで実行する（data-testid 相当）。
    pub fn select_row(&mut self, spec: &str, actions: &mut Vec<UiAction>, now: f64) {
        let Some((kind, id)) = spec.split_once(':') else {
            return;
        };
        let rows = self.rows();
        if let Some(index) = rows
            .iter()
            .position(|row| row.kind.as_str() == kind && row.id == id)
        {
            self.selected = Some(index);
            let row = rows[index].clone();
            self.activate(&row, actions, now);
        }
    }

    /// 入力欄にフォーカスを戻す（`--show` や ホットキーで出したとき）。
    pub fn request_input_focus(&mut self) {
        self.focus_input = true;
        self.selected = Some(0);
    }

    /// Tab を押したのと同じ（制御チャネルの `tab`）。
    ///
    /// Tab の確定は「今回だけの宛先」なので、ここでは何も保存しない。
    pub fn press_tab(&mut self, _actions: &mut Vec<UiAction>) -> bool {
        let Some(completion) =
            model::complete_mention(&self.input, &self.bots, self.mention_cycle.as_ref())
        else {
            return false;
        };
        self.input = completion.value;
        self.mention_cycle = completion.cycle;
        self.selected = Some(0);
        true
    }

    pub fn back(&mut self) {
        self.back_to_palette();
    }

    /// 画面の状態（制御チャネルが読む）。行の識別子はここに出す。
    pub fn snapshot(&self) -> serde_json::Value {
        let rows = self.rows();
        let (screen, detail) = match &self.screen {
            Screen::Palette => ("palette", None),
            Screen::Detail(detail) => ("detail", Some(detail.key())),
            Screen::Settings => ("settings", None),
        };
        json!({
            "screen": screen,
            "detail": detail,
            "show": self.show,
            "input": self.input,
            "target": self.target,
            "default_bot": self.default_bot,
            "pending_send": self.pending_send,
            "pairing": self.pairing.as_str(),
            "pairing_message": match &self.pairing {
                PairingState::Failed(message) => Some(message.clone()),
                _ => None,
            },
            "busy": self.busy,
            "status": self.status,
            "watch_status": self.watch_status,
            "cards": self.cards.len(),
            "replies": self.replies.len(),
            "rows": describe_rows(&rows),
            "toast": self.toast.as_ref().map(|toast| toast.message.clone()),
            "window": { "height": self.window_height },
            "update": {
                "phase": self.update.phase,
                "version": self.update.version,
                "message": self.update.message,
                "downloaded": self.update.downloaded,
                "total": self.update.total,
                "can_self_update": self.update.can_self_update,
                "ready": self.update.ready(),
            },
            "settings": {
                "hotkey": self.draft.hotkey,
                "watch_bot": self.draft.watch_bot,
                "default_bot": self.draft.default_bot,
                "theme": self.draft.theme,
                "accent": self.draft.accent,
                "language": self.draft.language,
                "autostart": self.draft.autostart,
                "update_check": self.draft.update_check,
                "update_apply": self.draft.update_apply,
            },
        })
    }

    /* ---------------- トースト ---------------- */

    /// テスト用: エラー帯の矩形（無ければ None）。
    pub fn toast_rect_for_test(&self) -> Option<Rect> {
        self.toast_rect
    }

    /// エラーを 1 行の帯として描く（入力欄と一覧の間。一覧はこの分だけ下がる）。
    fn ui_error_banner(&mut self, ui: &mut Ui, rect: Rect, now: f64) {
        let Some(toast) = self.toast.clone() else { return };
        if now > toast.until {
            self.toast = None;
            return;
        }
        let palette = self.palette;
        let inner = rect.shrink2(Vec2::new(0.0, 4.0));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
        );
        egui::Frame::NONE
            .fill(palette.toast_bg)
            .corner_radius(CornerRadius::same(9))
            .show(&mut child, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(&toast.message)
                            .size(12.5)
                            .color(palette.toast_fg),
                    )
                    .truncate(),
                );
            });
    }

    /// 期限が切れたら消す（描画は一覧の上に流し込む `ui_error_banner` が行う）。
    fn draw_toast(&mut self, _ctx: &egui::Context, now: f64) {
        if let Some(toast) = &self.toast {
            if now > toast.until {
                self.toast = None;
            }
        }
    }

    /* ---------------- ウィンドウの高さ ---------------- */

    /// 中身に合わせた窓の高さ（Tauri 版の resize_window と同じ考え方）。
    ///
    /// クランプは [`clamp_height`] の 1 か所だけ。呼び側もここで決めた値を
    /// そのまま窓へ返す（描画は `ui.max_rect()` = 窓の実サイズを使う）。
    fn desired_height(&self, _ctx: &egui::Context) -> f32 {
        match &self.screen {
            // 詳細と設定は本文がスクロールするので上限で固定。
            Screen::Detail(_) | Screen::Settings => MAX_HEIGHT,
            Screen::Palette => {
                let rows = self.rows();
                let groups = rows
                    .iter()
                    .fold(Vec::new(), |mut acc: Vec<Group>, row| {
                        if acc.last() != Some(&row.group) {
                            acc.push(row.group);
                        }
                        acc
                    })
                    .len();
                // 中身の高さは前フレームの実測値を使う（初回だけ見積もる）。
                // 見積もりが小さいと最終行がフッターに隠れるので、行間と見出しも数える。
                let estimate = (rows.len() as f32 * ROW_H)
                    + (rows.len().saturating_sub(1) as f32 * ROW_GAP_Y)
                    + (groups as f32 * GROUP_HEADING_H)
                    + 16.0;
                let list = if self.list_content > 0.0 {
                    self.list_content
                } else {
                    estimate
                };
                let error = if self.toast.is_some() { TOAST_H } else { 0.0 };
                let banners = error
                    + self.pairing_banner_height().unwrap_or(0.0)
                    + if self.update.ready() {
                        UPDATE_BANNER_H
                    } else {
                        0.0
                    };
                // 窓の高さ = パネルの上下余白 + ヘッダー + 入力欄 + 帯 + 一覧 + フッター。
                // パネルの余白（20px×2）を忘れると、その分だけ一覧が短くなり最終行が隠れる。
                clamp_height(
                    theme::PANEL_PADDING * 2.0
                        + HEADER_H
                        + INPUT_H
                        + banners
                        + list
                        + FOOTER_H,
                )
            }
        }
    }

    /// 高さだけを中身に合わせる。幅は「いまの窓の実サイズ」をそのまま使う
    /// （窓サイズと描画領域を二重に管理しない。DPI 換算は egui の論理座標に一本化）。
    fn apply_height(&mut self, ctx: &egui::Context, height: f32) {
        let height = clamp_height(height);
        if (self.window_height - height).abs() < 2.0 {
            return;
        }
        let width = ctx
            .input(|input| input.viewport().inner_rect.map(|rect| rect.width()))
            .unwrap_or(800.0);
        self.window_height = height;
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(width, height)));
    }
}

/* ---------------- 小さな部品 ---------------- */

/// 一覧の行の中の配置（アバター・本文・バッジ）。
///
/// アバターは左の余白から `h-7 w-7`（28px）。本文はそこから `gap-3`（12px）空けて始め、
/// 題名 + 補足の塊を**行の上下中央**に置く。バッジは右の余白（10px）に寄せる。
/// 数値は `src/tests/layout.rs` で確かめる。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLayout {
    pub avatar_center: egui::Pos2,
    pub text: Rect,
    /// バッジの右端（バッジが無くても本文の右端の基準になる）。
    pub badge_right: f32,
}

pub fn row_layout(rect: Rect, text_height: f32, badge_width: Option<f32>) -> RowLayout {
    let text_left = rect.left() + ROW_PADDING + ROW_AVATAR_RADIUS * 2.0 + ROW_GAP;
    let badge_right = rect.right() - ROW_PADDING;
    let text_right = match badge_width {
        Some(width) => badge_right - width - ROW_BADGE_GAP,
        None => badge_right,
    };
    let height = text_height.min(rect.height());
    let top = rect.center().y - height / 2.0;
    RowLayout {
        avatar_center: egui::pos2(rect.left() + ROW_PADDING + ROW_AVATAR_RADIUS, rect.center().y),
        text: Rect::from_min_size(
            egui::pos2(text_left, top),
            Vec2::new((text_right - text_left).max(0.0), height),
        ),
        badge_right,
    }
}

/// ペアリング中の失敗を画面に出す文言へ。
///
/// DS Bot が黙って切った（時間切れ）ときだけ `lang.rs` の案内を出す。
/// 原因が違う失敗（URI 不正・QR なしなど）は元の文言のまま。
pub fn pairing_message(text: &str) -> String {
    if baton::messages::is_timeout(text) {
        baton::messages::pairing_timeout_hint().to_string()
    } else {
        text.to_string()
    }
}

/// 回転するスピナー（ペアリング中）。
fn draw_spinner(ui: &mut Ui, now: f64, color: Color32) {
    let center = ui.cursor().min + Vec2::new(8.0, 8.0);
    let radius = 7.0;
    let start = (now * 4.0) as f32;
    let mut points = Vec::with_capacity(18);
    for step in 0..=16 {
        let angle = start + step as f32 / 16.0 * std::f32::consts::TAU * 0.75;
        points.push(center + Vec2::angled(angle) * radius);
    }
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(1.8, color)));
    ui.allocate_space(Vec2::new(16.0, 16.0));
}

fn badge_size(ui: &Ui, text: &str) -> Vec2 {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        FontId::proportional(11.0),
        Color32::WHITE,
    );
    Vec2::new(galley.size().x + 12.0, 18.0)
}

fn draw_badge(ui: &Ui, text: &str, tone: Tone, palette: &Palette, rect: Rect) {
    let color = tone_color(tone, palette);
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36);
    ui.painter()
        .rect_filled(rect, CornerRadius::same(theme::RADIUS_BADGE), fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(11.0),
        color,
    );
}

/// 送信のショートカット表示（macOS は ⌘、それ以外は Ctrl）。
fn enter_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘Enter"
    } else {
        "Ctrl+Enter"
    }
}

fn tone_color(tone: Tone, palette: &Palette) -> Color32 {
    match tone {
        Tone::Accent => palette.accent,
        Tone::Warn => palette.warn,
        Tone::Good => palette.good,
        Tone::Muted => palette.muted,
        Tone::Normal => palette.text,
    }
}

/// 画面の行を外から引く（試験用の制御チャネルが使う）。
pub fn describe_rows(rows: &[Row]) -> Vec<serde_json::Value> {
    rows.iter()
        .map(|row| {
            json!({
                "kind": row.kind.as_str(),
                "id": row.id,
                "title": row.title,
                "subtitle": row.subtitle,
            })
        })
        .collect()
}

/// 編集途中の入力を 1 か所にまとめる（制御チャネルからの `input` 用）。
pub fn set_input(model: &mut UiModel, text: &str) {
    model.input = text.to_string();
    model.selected = Some(0);
    model.focus_input = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use baton::config::Config;
    use baton::worker::Event;

    fn model() -> UiModel {
        UiModel::new(
            "0.7.0",
            Palette::dark(),
            &Config::default(),
            "/tmp/config.json".to_string(),
        )
    }

    #[test]
    fn every_widget_id_is_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for id in ids::ALL {
            assert!(seen.insert(*id), "duplicate id: {id}");
            assert!(!id.trim().is_empty());
        }
    }

    #[test]
    fn the_window_height_is_clamped_in_one_place() {
        assert_eq!(clamp_height(100.0), MIN_HEIGHT);
        assert_eq!(clamp_height(420.0), 420.0);
        assert_eq!(clamp_height(900.0), MAX_HEIGHT);
        assert_eq!(clamp_height(f32::NAN), MIN_HEIGHT);
        assert_eq!(clamp_height(f32::INFINITY), MIN_HEIGHT);
    }

    #[test]
    fn a_successful_send_returns_to_the_default_target() {
        let mut model = model();
        model.default_bot = Some("秘書".into());
        model.target = Some("総指揮".into());
        model.pending_send = true;
        model.on_event(
            Event::Reply {
                bot: "総指揮".into(),
                text: "了解".into(),
            },
            SystemTime::now(),
            0.0,
        );
        assert_eq!(model.target.as_deref(), Some("秘書"));
        assert!(!model.pending_send);
    }

    #[test]
    fn no_default_means_the_target_goes_back_to_none() {
        let mut model = model();
        model.default_bot = None;
        model.target = Some("秘書".into());
        model.pending_send = true;
        model.on_event(
            Event::Reply {
                bot: "秘書".into(),
                text: "はい".into(),
            },
            SystemTime::now(),
            0.0,
        );
        assert_eq!(model.target, None);
    }

    #[test]
    fn a_failed_send_keeps_the_temporary_target() {
        let mut model = model();
        model.default_bot = Some("秘書".into());
        model.target = Some("総指揮".into());
        model.pending_send = true;
        model.on_event(Event::Error("送れません".into()), SystemTime::now(), 0.0);
        assert_eq!(model.target.as_deref(), Some("総指揮"));
        assert!(!model.pending_send);
    }

    #[test]
    fn a_completion_without_a_reply_does_not_change_the_target() {
        let mut model = model();
        model.default_bot = Some("秘書".into());
        model.target = Some("総指揮".into());
        model.pending_send = true;
        model.on_event(Event::Done, SystemTime::now(), 0.0);
        assert_eq!(model.target.as_deref(), Some("総指揮"));
        assert!(!model.busy);
    }

    #[test]
    fn tab_completion_never_saves_the_default() {
        let mut model = model();
        model.default_bot = None;
        model.bots = vec!["秘書".into(), "総指揮".into()];
        model.input = "@秘".into();
        let mut actions = Vec::new();
        assert!(model.press_tab(&mut actions));
        assert_eq!(model.input, "@秘書 ");
        assert!(actions.is_empty(), "Tab must not save anything");
        assert_eq!(model.default_bot, None);
    }

    #[test]
    fn picking_from_the_mention_list_is_temporary() {
        let mut model = model();
        model.default_bot = Some("秘書".into());
        model.bots = vec!["秘書".into(), "総指揮".into()];
        model.input = "@".into();
        let mut actions = Vec::new();
        model.select_row("bot:総指揮", &mut actions, 0.0);
        assert_eq!(model.target.as_deref(), Some("総指揮"));
        assert_eq!(model.default_bot.as_deref(), Some("秘書"));
        assert!(actions
            .iter()
            .all(|action| !matches!(action, UiAction::SelectDefaultBot(_))));
    }

    #[test]
    fn picking_from_the_bot_list_persists_the_default() {
        let mut model = model();
        model.bots = vec!["秘書".into()];
        let mut actions = Vec::new();
        model.select_row("bot:秘書", &mut actions, 0.0);
        assert_eq!(model.target.as_deref(), Some("秘書"));
        assert_eq!(model.default_bot.as_deref(), Some("秘書"));
        assert!(actions.iter().any(
            |action| matches!(action, UiAction::SelectDefaultBot(bot) if bot == "秘書")
        ));
    }

    #[test]
    fn pairing_starts_waiting_and_turns_into_a_failure() {
        let mut model = model();
        model.input = "pair".into();
        let mut actions = Vec::new();
        model.submit_input(&mut actions, 0.0);
        assert!(model.pairing.is_waiting());
        assert!(matches!(actions.first(), Some(UiAction::Send(_))));
        model.on_event(
            Event::Error("QR が古い可能性があります".into()),
            SystemTime::now(),
            0.0,
        );
        assert!(model.pairing.is_failed());
        match &model.pairing {
            PairingState::Failed(message) => {
                assert!(message.contains("QR"), "{message}")
            }
            _ => unreachable!(),
        }
        // 失敗の案内は次の操作で片付く。
        model.input = "status".into();
        model.submit_input(&mut Vec::new(), 0.0);
        assert!(model.pairing.is_idle());
    }

    #[test]
    fn a_waiting_pairing_finishes_on_done() {
        let mut model = model();
        model.begin_pairing();
        assert!(model.busy);
        model.on_event(Event::Done, SystemTime::now(), 0.0);
        assert!(model.pairing.is_idle());
        assert!(!model.busy);
    }

    #[test]
    fn the_update_command_opens_the_settings_and_checks() {
        let mut model = model();
        model.input = "update".into();
        let mut actions = Vec::new();
        model.submit_input(&mut actions, 0.0);
        assert!(actions
            .iter()
            .any(|action| matches!(action, UiAction::OpenUpdate)));
        // 画面は main が開く（設定を読み直すため）。ここでは操作だけを出す。
        assert_eq!(model.screen, Screen::Palette);
    }

    #[test]
    fn the_settings_draft_is_reloaded_when_the_screen_opens() {
        let mut model = model();
        let config = Config {
            hotkey: Some("Ctrl+Space".into()),
            default_bot: Some("秘書".into()),
            watch_bot: Some("総指揮".into()),
            theme: Some("light".into()),
            accent: Some("rose".into()),
            language: Some("en".into()),
            autostart: Some(true),
            update_check: Some(false),
            update_apply: Some(false),
            ..Config::default()
        };
        model.open_settings_with(&config);
        assert_eq!(model.screen, Screen::Settings);
        assert_eq!(model.draft.hotkey, "Ctrl+Space");
        assert_eq!(model.draft.default_bot.as_deref(), Some("秘書"));
        assert_eq!(model.draft.watch_bot.as_deref(), Some("総指揮"));
        assert_eq!(model.draft.theme, "light");
        assert_eq!(model.draft.accent, "rose");
        assert_eq!(model.draft.language, "en");
        assert!(model.draft.autostart);
        assert!(!model.draft.update_check);
        assert!(!model.draft.update_apply);
    }

    #[test]
    fn the_update_banner_only_shows_a_ready_update() {
        let mut model = model();
        assert!(model.pairing_banner_height().is_none());
        let mut view = UpdateView {
            phase: "available".into(),
            ..UpdateView::default()
        };
        model.sync_update(view.clone());
        assert!(!model.update.ready());
        view.phase = "ready".into();
        view.version = Some("0.7.0".into());
        model.sync_update(view);
        assert!(model.update.ready());
    }

    #[test]
    fn pairing_banners_have_a_stable_height() {
        let mut model = model();
        model.begin_pairing();
        assert_eq!(model.pairing_banner_height(), Some(PAIR_WAITING_H));
        model.fail_pairing("案内");
        assert_eq!(model.pairing_banner_height(), Some(PAIR_FAILED_H));
        model.set_pairing(PairingState::Idle);
        assert_eq!(model.pairing_banner_height(), None);
    }

    #[test]
    fn a_pairing_timeout_gets_the_guide_from_lang_rs() {
        // 言語は他のテストと共有なので、翻訳に依存しない部分だけを見る
        // （3 言語とも「Connect → Phone」を含み、原因の原文は消える）。
        let message = pairing_message("接続に失敗しました: the Server did not answer in time");
        assert!(message.contains("Connect"), "{message}");
        assert!(!message.contains("did not answer in time"), "{message}");
        // 原因が違う失敗はそのまま。
        let other = pairing_message("QR を読めません");
        assert_eq!(other, "QR を読めません");
    }

    #[test]
    fn a_pairing_error_shows_the_guide_in_the_banner() {
        let mut model = model();
        model.begin_pairing();
        model.on_event(
            Event::Error("接続に失敗しました: the Server did not answer in time".into()),
            SystemTime::now(),
            0.0,
        );
        match &model.pairing {
            PairingState::Failed(message) => assert!(message.contains("Connect"), "{message}"),
            other => panic!("unexpected pairing state: {other:?}"),
        }
    }

    #[test]
    fn the_snapshot_exposes_the_new_slices() {
        let mut model = model();
        model.begin_pairing();
        let state = model.snapshot();
        assert_eq!(state["pairing"], "waiting");
        assert_eq!(state["screen"], "palette");
        assert_eq!(state["default_bot"], serde_json::Value::Null);
        assert_eq!(state["update"]["ready"], false);
    }
}
