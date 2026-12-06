//! 画面（コマンドパレット / 詳細 / 設定）。
//!
//! egui を触るのはこのファイルだけ。判断は `model.rs`、色は `theme.rs` に置く。
//! 画面は Tauri 版（`app/desktop/ui/src/App.tsx`）の見た目と操作を写している:
//! ↑↓ で移動、Enter で開く、Esc で戻る / 隠す、`@` で Bot 補完。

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
    self, Detail, Group, Primary, QuestionState, Reply, Row, RowInput, RowKind, Submit, Tone,
    ViewState,
};
use crate::theme::{self, Palette};

const HEADER_H: f32 = 44.0;
const INPUT_H: f32 = 56.0;
const FOOTER_H: f32 = 32.0;
const ROW_H: f32 = 52.0;
const MIN_HEIGHT: f32 = 360.0;
const MAX_HEIGHT: f32 = 560.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Screen {
    Palette,
    Detail(Detail),
    Settings,
}

/// 設定画面で編集する値（保存は即時）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsDraft {
    pub language: String,
    pub theme: String,
    pub accent: String,
    pub default_bot: Option<String>,
    pub watch_bot: Option<String>,
}

#[derive(Clone, Debug)]
struct Toast {
    message: String,
    until: f64,
}

/// 画面から外へ出す操作（ワーカー・設定・終了）。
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
    SelectBot(String),
    /// Tab 補完で決まった Bot を `default_bot` に保存する（送信先 state は変えない）。
    SaveDefaultBot(String),
    CheckUpdate,
    SaveSettings(SettingsDraft),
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
    /// Tab 補完の巡回状態（入力が変わったら捨てる）。
    pub mention_cycle: Option<model::MentionCycle>,
    pub host: Option<String>,
    pub device: Option<String>,
    pub config_path: String,
    pub window_height: f32,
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
        let draft = SettingsDraft {
            language: config.language.clone().unwrap_or_else(|| "auto".to_string()),
            theme: config.theme.clone().unwrap_or_else(|| "system".to_string()),
            accent: config.accent.clone().unwrap_or_else(|| "blue".to_string()),
            default_bot: config.default_bot.clone(),
            watch_bot: config.watch_bot.clone(),
        };
        Self {
            show: true,
            screen: Screen::Palette,
            input: String::new(),
            selected: Some(0),
            target: config.default_bot.clone(),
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
            draft,
            mention_cycle: None,
            host: config.host.as_ref().map(|host| host.name.clone()),
            device: config
                .identity
                .as_ref()
                .map(|identity| identity.device_id.clone()),
            config_path,
            window_height: 0.0,
            toast: None,
            md: CommonMarkCache::default(),
            focus_input: true,
            scroll_to_selected: false,
        }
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
    pub fn on_event(&mut self, event: Event, now: SystemTime, ui_time: f64) {
        match event {
            Event::Status(text) => self.status = text,
            Event::WatchStatus(text) => self.watch_status = text,
            Event::Bots(bots) => {
                self.bots = bots;
                // 消えた Bot を送信先に残さない。
                if let Some(target) = self.target.clone() {
                    if !self.bots.is_empty() && !self.bots.iter().any(|bot| *bot == target) {
                        self.target = None;
                    }
                }
            }
            Event::Line(line) => {
                self.lines.push(line);
                if self.lines.len() > 40 {
                    let cut = self.lines.len() - 40;
                    self.lines.drain(..cut);
                }
            }
            Event::Reply { bot, text } | Event::Incoming { bot, text } => {
                self.push_reply(bot, text, now);
                self.busy = false;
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
                self.toast(text.clone(), ui_time);
                self.status = text;
            }
            Event::Done => {
                self.busy = false;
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

        let rect = ui.max_rect().shrink(6.0);
        theme::fill_rounded(ui, rect, theme::RADIUS_PANEL, self.palette.bg);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(theme::RADIUS_PANEL),
            Stroke::new(1.0, self.palette.border),
            egui::StrokeKind::Inside,
        );
        let inner = rect.shrink(14.0);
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
            self.screen = Screen::Settings;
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
                    self.input = completion.value;
                    self.mention_cycle = completion.cycle;
                    self.selected = Some(0);
                    if let Some(bot) = completion.save_default_bot {
                        actions.push(UiAction::SaveDefaultBot(bot));
                    }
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
                // 最後に選んだ Bot を既定の送信先として保存する。
                self.target = Some(row.id.clone());
                self.input.clear();
                self.selected = Some(0);
                self.focus_input = true;
                actions.push(UiAction::SelectBot(row.id.clone()));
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
                    self.busy = true;
                    actions.push(UiAction::Send("pair".to_string()));
                }
                "update" => {
                    self.input.clear();
                    actions.push(UiAction::CheckUpdate);
                }
                "settings" => self.screen = Screen::Settings,
                "quit" => actions.push(UiAction::Quit),
                _ => {}
            },
        }
    }

    /// 入力欄の内容を送る（送信先が無い素の文は送らない）。
    fn submit_input(&mut self, actions: &mut Vec<UiAction>, now: f64) {
        let text = self.input.trim().to_string();
        // `update` は設定の更新欄を開く操作（送信ではない）。
        if self.target.is_none()
            && (text == "update"
                || text
                    .strip_prefix("update")
                    .is_some_and(|rest| rest.starts_with(char::is_whitespace)))
        {
            self.input.clear();
            actions.push(UiAction::CheckUpdate);
            return;
        }
        match model::submit_for(self.target.as_deref(), &self.input) {
            Submit::Nothing => {}
            Submit::NeedsTarget => {
                let message = i18n::t("app.send.no_target").to_string();
                self.input.clear();
                self.status = message.clone();
                self.toast(message, now);
            }
            Submit::Action { input, .. } => {
                self.input.clear();
                self.busy = true;
                self.selected = Some(0);
                self.focus_input = true;
                actions.push(UiAction::Send(input));
            }
        }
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
        let list = Rect::from_min_max(
            egui::pos2(full.left(), input.bottom()),
            egui::pos2(full.right(), footer.top()),
        );

        self.ui_palette_header(ui, header, actions);
        self.ui_input(ui, input, actions, now);
        let rows = self.ui_list(ui, list, actions, now);
        self.ui_footer(ui, footer, &rows);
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
        let right = child.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button(RichText::new(i18n::t("app.settings.aria")).size(12.5))
                .clicked()
            {
                self.screen = Screen::Settings;
            }
            // 送信先（未設定なら「Bot を選ぶ」）。
            let label = match &self.target {
                Some(target) => target.clone(),
                None => i18n::t("app.target.none").to_string(),
            };
            if ui
                .button(RichText::new(format!("→ {label}")).size(12.5))
                .on_hover_text(i18n::t("app.target.tooltip"))
                .clicked()
            {
                self.target = None;
                self.input.clear();
                self.focus_input = true;
                actions.push(UiAction::SelectBot(String::new()));
            }
        });
        right.response.on_hover_text(i18n::t("app.target.tooltip"));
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
        let response = child.add_sized(
            [child.available_width(), 28.0],
            TextEdit::singleline(&mut self.input)
                .id(input_id)
                .hint_text(placeholder)
                .font(FontId::proportional(theme::TEXT_INPUT))
                .frame(egui::Frame::NONE)
                .margin(Vec2::new(2.0, 4.0)),
        );
        if response.changed() {
            self.selected = Some(0);
            self.mention_cycle = None;
        }

        let esc_rect = Rect::from_min_max(
            egui::pos2(rect.right() - esc_width, rect.top()),
            egui::pos2(rect.right(), rect.bottom()),
        );
        let mut esc = ui.new_child(
            UiBuilder::new()
                .max_rect(esc_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        esc.label(RichText::new("Esc").size(11.0).color(palette.muted));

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

        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(Vec2::new(2.0, 4.0))));
        egui::ScrollArea::vertical()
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
                            ui.add_space(4.0);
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

        if let Some(index) = hovered_index {
            self.selected = Some(index);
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
        if selected {
            theme::fill_rounded(ui, rect, theme::RADIUS_ROW, palette.row_selected);
        } else if response.hovered() {
            theme::fill_rounded(ui, rect, theme::RADIUS_ROW, palette.row_hover);
        }

        // アバター
        let center = egui::pos2(rect.left() + 20.0, rect.center().y);
        ui.painter().circle_filled(center, 13.0, palette.accent_bg);
        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            model::avatar_text(&row.avatar),
            FontId::proportional(12.0),
            palette.accent,
        );

        // バッジ（右）
        let mut text_right = rect.right() - 10.0;
        if let Some(badge) = &row.badge {
            let size = badge_size(ui, badge);
            let badge_rect = Rect::from_min_size(
                egui::pos2(text_right - size.x, rect.center().y - size.y / 2.0),
                size,
            );
            draw_badge(ui, badge, row.badge_tone, palette, badge_rect);
            text_right = badge_rect.left() - 8.0;
        }

        let text_rect = Rect::from_min_max(
            egui::pos2(rect.left() + 42.0, rect.top() + 7.0),
            egui::pos2(text_right, rect.bottom() - 7.0),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(text_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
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
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(4.0, 4.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        let dot = if self.busy || !self.cards.is_empty() {
            self.palette.warn
        } else {
            self.palette.good
        };
        child.painter().circle_filled(
            egui::pos2(rect.left() + 8.0, rect.center().y),
            3.0,
            dot,
        );
        child.add_space(12.0);
        child.add(
            egui::Label::new(
                RichText::new(self.footer_text())
                    .size(11.5)
                    .color(self.palette.muted),
            )
            .truncate(),
        );
        let _ = rows;
        child.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (keys, key) in [
                ("Esc", "app.hint.hide"),
                ("@", "app.hint.bot"),
                ("Enter", "app.hint.open"),
                ("↑↓", "app.hint.move"),
            ] {
                ui.label(
                    RichText::new(format!("{keys} {}", i18n::t(key)))
                        .size(11.0)
                        .color(self.palette.muted),
                );
            }
        });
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
        let mut child = ui.new_child(UiBuilder::new().max_rect(body.shrink2(Vec2::new(4.0, 0.0))));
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
        child.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("Esc {}", i18n::t("detail.back")))
                    .size(11.0)
                    .color(self.palette.muted),
            );
        });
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
            ui.label(
                RichText::new(i18n::t("detail.custom.label"))
                    .size(12.5)
                    .color(palette.muted),
            );
            ui.add(
                TextEdit::multiline(&mut self.question.custom)
                    .hint_text(i18n::t("detail.custom.placeholder"))
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .font(FontId::proportional(14.0)),
            );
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
                ui.label(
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
                    if ui
                        .add(
                            TextEdit::multiline(&mut value)
                                .hint_text(field.placeholder.clone().unwrap_or_default())
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .font(FontId::proportional(14.0)),
                        )
                        .changed()
                    {
                        self.view.fields.insert(field.id.clone(), value);
                    }
                } else {
                    let mut value = self
                        .view
                        .fields
                        .get(&field.id)
                        .cloned()
                        .unwrap_or_default();
                    if ui
                        .add(
                            TextEdit::singleline(&mut value)
                                .hint_text(field.placeholder.clone().unwrap_or_default())
                                .desired_width(f32::INFINITY)
                                .font(FontId::proportional(14.0)),
                        )
                        .changed()
                    {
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
        ui.horizontal(|ui| {
            ui.label(RichText::new(model::input_label(spec)).size(12.5).color(palette.muted));
        });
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
                if ui.add(slider).changed() {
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
                if ui.add(drag).changed() {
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
                egui::ComboBox::from_id_salt(format!("choice-{id}"))
                    .selected_text(label)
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
            }
            InputSpec::Toggle { value, .. } => {
                let mut on = self
                    .view
                    .inputs
                    .get(&id)
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(*value);
                if ui.checkbox(&mut on, "").changed() {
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
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(RichText::new(i18n::t("detail.copy")).size(12.0)).clicked() {
                    actions.push(UiAction::Copy(reply.text.clone()));
                }
            });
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
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(6.0, 8.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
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

    /* ---------------- 設定（最小） ---------------- */

    fn ui_settings(&mut self, ui: &mut Ui, actions: &mut Vec<UiAction>, now: f64) {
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

        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(header.shrink2(Vec2::new(0.0, 6.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        if child
            .button(RichText::new(format!("← {}", i18n::t("detail.back"))).size(12.5))
            .clicked()
        {
            self.back_to_palette();
        }
        child.label(
            RichText::new(i18n::t("settings.title"))
                .size(13.0)
                .color(self.palette.text),
        );
        ui.painter().line_segment(
            [
                egui::pos2(header.left(), header.bottom()),
                egui::pos2(header.right(), header.bottom()),
            ],
            Stroke::new(1.0, self.palette.border),
        );

        let mut draft = self.draft.clone();
        let mut changed = false;
        let mut child = ui.new_child(UiBuilder::new().max_rect(body.shrink2(Vec2::new(4.0, 4.0))));
        egui::ScrollArea::vertical()
            .id_salt("settings-body")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(i18n::t("settings.language"))
                        .size(12.5)
                        .color(self.palette.muted),
                );
                egui::ComboBox::from_id_salt("settings-language")
                    .selected_text(language_label(&draft.language))
                    .show_ui(ui, |ui| {
                        for code in ["auto", "ja", "en", "zh"] {
                            if ui
                                .selectable_label(draft.language == code, language_label(code))
                                .clicked()
                                && draft.language != code
                            {
                                draft.language = code.to_string();
                                changed = true;
                            }
                        }
                    });

                ui.add_space(8.0);
                ui.label(
                    RichText::new(i18n::t("settings.theme"))
                        .size(12.5)
                        .color(self.palette.muted),
                );
                egui::ComboBox::from_id_salt("settings-theme")
                    .selected_text(i18n::t(match draft.theme.as_str() {
                        "dark" => "theme.dark",
                        "light" => "theme.light",
                        _ => "theme.system",
                    }))
                    .show_ui(ui, |ui| {
                        for (code, key) in [
                            ("system", "theme.system"),
                            ("dark", "theme.dark"),
                            ("light", "theme.light"),
                        ] {
                            if ui
                                .selectable_label(draft.theme == code, i18n::t(key))
                                .clicked()
                                && draft.theme != code
                            {
                                draft.theme = code.to_string();
                                changed = true;
                            }
                        }
                    });

                ui.add_space(8.0);
                ui.label(
                    RichText::new(i18n::t("settings.default_bot"))
                        .size(12.5)
                        .color(self.palette.muted),
                );
                if bot_select(ui, "default-bot", &self.bots, &mut draft.default_bot) {
                    changed = true;
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new(i18n::t("settings.watch"))
                        .size(12.5)
                        .color(self.palette.muted),
                );
                if bot_select(ui, "watch-bot", &self.bots, &mut draft.watch_bot) {
                    changed = true;
                }

                ui.add_space(10.0);
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        i18n::t("settings.host.connected"),
                        self.host.clone().unwrap_or_else(|| {
                            i18n::t("settings.host.unpaired").to_string()
                        })
                    ))
                    .size(12.0)
                    .color(self.palette.muted),
                );
                ui.label(
                    RichText::new(&self.config_path)
                        .size(11.0)
                        .color(self.palette.muted),
                );
                ui.add_space(6.0);
            });

        if changed {
            self.draft = draft.clone();
            actions.push(UiAction::SaveSettings(draft));
            actions.push(UiAction::SelectBot(
                self.draft.default_bot.clone().unwrap_or_default(),
            ));
            self.toast(i18n::t("settings.saved"), now);
        }

        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(footer.shrink2(Vec2::new(6.0, 8.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        if child
            .button(RichText::new(i18n::t("detail.back")).size(13.0))
            .clicked()
        {
            self.back_to_palette();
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
    pub fn press_tab(&mut self, actions: &mut Vec<UiAction>) -> bool {
        let Some(completion) =
            model::complete_mention(&self.input, &self.bots, self.mention_cycle.as_ref())
        else {
            return false;
        };
        self.input = completion.value;
        self.mention_cycle = completion.cycle;
        self.selected = Some(0);
        if let Some(bot) = completion.save_default_bot {
            actions.push(UiAction::SaveDefaultBot(bot));
        }
        true
    }

    pub fn back(&mut self) {
        self.back_to_palette();
    }

    pub fn open_settings(&mut self) {
        self.screen = Screen::Settings;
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
            "input": self.input,
            "target": self.target,
            "busy": self.busy,
            "status": self.status,
            "watch_status": self.watch_status,
            "cards": self.cards.len(),
            "replies": self.replies.len(),
            "rows": describe_rows(&rows),
            "toast": self.toast.as_ref().map(|toast| toast.message.clone()),
        })
    }

    /* ---------------- トースト ---------------- */

    fn draw_toast(&mut self, ctx: &egui::Context, now: f64) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        if now > toast.until {
            self.toast = None;
            return;
        }
        let screen = ctx.content_rect();
        let text = toast.message.clone();
        let galley = ctx.fonts_mut(|fonts| {
            fonts.layout_no_wrap(
                text.clone(),
                FontId::proportional(12.5),
                self.palette.text,
            )
        });
        let size = Vec2::new(galley.size().x + 24.0, 32.0);
        let rect = Rect::from_center_size(
            egui::pos2(screen.center().x, screen.top() + 18.0 + size.y / 2.0),
            size,
        );
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("toast"),
        ));
        painter.rect_filled(
            rect,
            CornerRadius::same(9),
            Color32::from_rgba_unmultiplied(0x30, 0x18, 0x18, 240),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(1.0, self.palette.danger),
            egui::StrokeKind::Inside,
        );
        painter.galley(
            egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0),
            galley,
            self.palette.text,
        );
        ctx.request_repaint();
    }

    /* ---------------- ウィンドウの高さ ---------------- */

    /// 中身に合わせた窓の高さ（Tauri 版の resize_window と同じ考え方）。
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
                let list = (rows.len() as f32 * ROW_H) + (groups as f32 * 26.0) + 16.0;
                (HEADER_H + INPUT_H + list + FOOTER_H).clamp(MIN_HEIGHT, MAX_HEIGHT)
            }
        }
    }

    /// 高さだけを中身に合わせる。幅は「いまの窓の実サイズ」をそのまま使う
    /// （窓サイズと描画領域を二重に管理しない。DPI は egui の論理座標に一本化）。
    fn apply_height(&mut self, ctx: &egui::Context, height: f32) {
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

fn language_label(code: &str) -> String {
    match code {
        "ja" => "日本語".to_string(),
        "en" => "English".to_string(),
        "zh" => "简体中文".to_string(),
        _ => "OS".to_string(),
    }
}

fn bot_select(ui: &mut Ui, salt: &str, bots: &[String], value: &mut Option<String>) -> bool {
    let label = value.clone().unwrap_or_else(|| i18n::t("settings.none").to_string());
    let mut changed = false;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(label)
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
    changed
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

/// テスト用: 送信先の表示名（未設定なら「Bot を選ぶ」）。
pub fn target_label(target: Option<&str>) -> String {
    match target {
        Some(target) => target.to_string(),
        None => i18n::t("app.target.none").to_string(),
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
