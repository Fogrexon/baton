//! Raycast 風ランチャー GUI（eframe/egui）。
//!
//! 常駐し、グローバルホットキー（既定 Alt+Space）で画面中央に入力窓を出す。
//! Esc で隠す。Windows/macOS ではトレイアイコン、返信や新着があれば OS 通知。
//! Linux はトレイ無し（X11 のホットキーと CLI で操作する。README に明記）。

use crate::cards::{self, Cards, FormSpec, InputSpec, QuestionCard, ViewCard};
use crate::history::History;
use crate::launcher::{self, Action};
use crate::markdown;
use crate::worker::{self, Event, Request};
use eframe::egui::{self, Color32, RichText};
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

const DEFAULT_HOTKEY: &str = "Alt+Space";
const WINDOW_SIZE: [f32; 2] = [820.0, 720.0];
const MAX_ENTRIES: usize = 200;
const RECENT_SECS: u64 = 90;

pub fn run() -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(WINDOW_SIZE)
            .with_min_inner_size([560.0, 420.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_visible(false)
            .with_title("win-dev"),
        ..Default::default()
    };
    eframe::run_native(
        "win-dev",
        options,
        Box::new(|cc| Ok(Box::new(LauncherApp::new(cc)))),
    )
    .map_err(|error| {
        anyhow::anyhow!("GUI を開けません（DISPLAY が無い環境では CLI を使ってください）: {error}")
    })
}

enum Entry {
    Note(String),
    Bot { name: String, text: String },
    Error(String),
}

struct LauncherApp {
    input: String,
    entries: Vec<Entry>,
    status: String,
    watch_status: String,
    busy: bool,
    focus_input: bool,
    hidden: bool,
    bots: Vec<String>,
    cards: Cards,
    edits: HashMap<String, CardEdit>,
    history: History,
    autostart: bool,
    worker_tx: Sender<Request>,
    worker_rx: Receiver<Event>,
    hotkey: Option<Hotkey>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    tray: Option<tray::Tray>,
    centered: bool,
    recent: Vec<(String, Instant)>,
}

struct Hotkey {
    _manager: global_hotkey::GlobalHotKeyManager,
    id: u32,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::proportional(18.0),
        );
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(22.0));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(13.0));
        cc.egui_ctx.set_style(style);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let worker = worker::spawn();
        let (hotkey, hotkey_error) = install_hotkey();
        let visible_on_start = std::env::var("WIN_DEV_GUI_VISIBLE")
            .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let show_now = visible_on_start || hotkey.is_none();
        let autostart = crate::config::load()
            .ok()
            .and_then(|config| config.autostart)
            .unwrap_or(false);

        let app = Self {
            input: String::new(),
            entries: Vec::new(),
            status: match hotkey_error {
                Some(error) => format!("ホットキーを登録できません: {error}"),
                None => "準備中…".to_string(),
            },
            watch_status: String::new(),
            busy: false,
            focus_input: true,
            hidden: !show_now,
            bots: Vec::new(),
            cards: Cards::default(),
            edits: HashMap::new(),
            history: History::load(),
            autostart,
            worker_tx: worker.tx,
            worker_rx: worker.rx,
            hotkey,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            tray: tray::create(),
            centered: false,
            recent: Vec::new(),
        };
        let _ = app.worker_tx.send(Request::Refresh);
        app
    }

    fn show(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.hidden = false;
        self.focus_input = true;
    }

    fn hide(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        self.hidden = true;
    }

    fn push_entry(&mut self, entry: Entry) {
        self.entries.push(entry);
        if self.entries.len() > MAX_ENTRIES {
            let excess = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(0..excess);
        }
    }

    fn submit(&mut self) {
        let action = launcher::parse_action(&self.input);
        if matches!(action, Action::Empty) {
            return;
        }
        self.history.push(&self.input);
        self.history.reset_cursor();
        self.push_entry(Entry::Note(format!("> {}", self.input.trim())));
        self.input.clear();
        self.busy = true;
        let _ = self.worker_tx.send(Request::Action(action));
    }

    fn notify(&self, title: &str, text: &str) {
        let body: String = text.chars().take(200).collect();
        let _ = notify_rust::Notification::new()
            .summary(title)
            .body(&body)
            .appname("win-dev")
            .show();
    }

    fn seen_recently(&mut self, text: &str) -> bool {
        let now = Instant::now();
        self.recent
            .retain(|(_, at)| now.duration_since(*at).as_secs() < RECENT_SECS);
        if self.recent.iter().any(|(value, _)| value == text) {
            return true;
        }
        self.recent.push((text.to_string(), now));
        false
    }

    fn handle_event(&mut self, event: Event) {
        match event {
            Event::Status(text) => self.status = text,
            Event::WatchStatus(text) => self.watch_status = text,
            Event::Bots(names) => self.bots = names,
            Event::Line(line) => self.push_entry(Entry::Note(line)),
            Event::Reply { bot, text } => {
                self.push_entry(Entry::Bot {
                    name: bot.clone(),
                    text: text.clone(),
                });
                self.status = format!("{bot} から返信");
                if self.hidden {
                    self.notify(&format!("{bot} から返信"), &text);
                }
                self.seen_recently(&text);
            }
            Event::Incoming { bot, text } => {
                if self.seen_recently(&text) {
                    return;
                }
                self.push_entry(Entry::Bot {
                    name: bot.clone(),
                    text: text.clone(),
                });
                self.status = format!("{bot} から新着");
                if self.hidden {
                    self.notify(&format!("{bot} から新着"), &text);
                }
            }
            Event::Cards(cards) => self.cards = cards,
            Event::Error(text) => {
                self.push_entry(Entry::Error(text.clone()));
                self.status = text;
            }
            Event::Done => self.busy = false,
        }
    }

    fn poll_hotkey(&mut self, ctx: &egui::Context) {
        let Some(hotkey_id) = self.hotkey.as_ref().map(|hotkey| hotkey.id) else {
            return;
        };
        while let Ok(event) = global_hotkey::GlobalHotKeyEvent::receiver().try_recv() {
            if event.id == hotkey_id
                && matches!(event.state, global_hotkey::HotKeyState::Pressed)
            {
                if self.hidden {
                    self.show(ctx);
                } else {
                    self.hide(ctx);
                }
            }
        }
    }

    fn center_once(&mut self, ctx: &egui::Context) {
        if self.centered {
            return;
        }
        let monitor = ctx.input(|input| input.viewport().monitor_size);
        let Some(monitor) = monitor else {
            return;
        };
        let position = egui::pos2(
            ((monitor.x - WINDOW_SIZE[0]) / 2.0).max(0.0),
            ((monitor.y - WINDOW_SIZE[1]) / 2.0).max(0.0),
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
        self.centered = true;
    }

    fn tray_events(&mut self, ctx: &egui::Context) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        enum TrayAction {
            Show,
            Quit,
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let mut actions: Vec<TrayAction> = Vec::new();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(tray) = &self.tray {
            while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                if event.id == tray.show_id {
                    actions.push(TrayAction::Show);
                } else if event.id == tray.quit_id {
                    actions.push(TrayAction::Quit);
                }
            }
            while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
                if matches!(event, tray_icon::TrayIconEvent::DoubleClick { .. }) {
                    actions.push(TrayAction::Show);
                }
            }
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        for action in actions {
            match action {
                TrayAction::Show => self.show(ctx),
                TrayAction::Quit => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        let _ = ctx;
    }

    fn toggle_autostart(&mut self, enabled: bool) {
        self.autostart = enabled;
        self.status = match crate::autostart::apply(enabled) {
            Ok(()) => {
                if let Ok(mut config) = crate::config::load() {
                    config.autostart = Some(enabled);
                    let _ = crate::config::save(&config);
                }
                if enabled {
                    "自動起動を ON にしました".to_string()
                } else {
                    "自動起動を OFF にしました".to_string()
                }
            }
            Err(error) => format!("自動起動を変更できません: {error}"),
        };
    }
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.center_once(ctx);
        self.poll_hotkey(ctx);
        self.tray_events(ctx);
        while let Ok(event) = self.worker_rx.try_recv() {
            self.handle_event(event);
        }

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.hide(ctx);
        }
        if ctx.input(|input| {
            (input.modifiers.command || input.modifiers.ctrl) && input.key_pressed(egui::Key::Q)
        }) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let mut submit = false;
        let mut autostart_change: Option<bool> = None;
        let mut pending: Vec<Request> = Vec::new();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("win-dev");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(hotkey_label(&self.hotkey)).small());
                });
            });
            ui.add_space(6.0);

            // ↑/↓ の履歴は入力欄が空か履歴編集中のときだけ動かす。
            if ui.input(|input| input.key_pressed(egui::Key::ArrowUp)) && !self.busy {
                if let Some(text) = self.history.previous() {
                    self.input = text;
                    self.focus_input = true;
                }
            }
            if ui.input(|input| input.key_pressed(egui::Key::ArrowDown)) && !self.busy {
                if let Some(text) = self.history.next() {
                    self.input = text;
                    self.focus_input = true;
                }
            }

            let response = ui.add_sized(
                [ui.available_width(), 42.0],
                egui::TextEdit::singleline(&mut self.input)
                    .hint_text("指示を入力（@Bot名 / status / pair で QR ペアリング）")
                    .font(egui::FontId::proportional(20.0)),
            );
            let nothing_focused = ui.ctx().memory(|memory| memory.focused().is_none());
            if self.focus_input || nothing_focused {
                response.request_focus();
                self.focus_input = false;
            }
            if ui.input(|input| input.key_pressed(egui::Key::Enter))
                && !self.busy
                && !self.input.trim().is_empty()
            {
                submit = true;
            }

            if let Some(prefix) = launcher::mention_prefix(&self.input) {
                let candidates: Vec<String> = launcher::mention_candidates(&self.bots, prefix)
                    .into_iter()
                    .cloned()
                    .collect();
                if !candidates.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for name in candidates {
                            if ui.button(format!("@{name}")).clicked() {
                                self.input = format!("@{name} ");
                                self.focus_input = true;
                            }
                        }
                    });
                }
            }

            self.cards_ui(ui, &mut pending);

            ui.add_space(6.0);
            ui.separator();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for entry in &self.entries {
                        match entry {
                            Entry::Note(line) => {
                                ui.label(RichText::new(line).small().weak());
                            }
                            Entry::Error(line) => {
                                ui.label(
                                    RichText::new(line)
                                        .color(Color32::from_rgb(240, 120, 120)),
                                );
                            }
                            Entry::Bot { name, text } => {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("[{name}]"))
                                        .color(Color32::from_rgb(130, 190, 255))
                                        .strong(),
                                );
                                render_markdown(ui, text);
                                ui.add_space(2.0);
                            }
                        }
                    }
                });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.status).small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut autostart = self.autostart;
                    if ui
                        .checkbox(&mut autostart, RichText::new("ログイン時に起動").small())
                        .changed()
                    {
                        autostart_change = Some(autostart);
                    }
                });
            });
            if !self.watch_status.is_empty() {
                ui.label(RichText::new(&self.watch_status).small().weak());
            }
        });

        if let Some(enabled) = autostart_change {
            self.toggle_autostart(enabled);
        }
        for request in pending {
            self.busy = true;
            let _ = self.worker_tx.send(request);
        }

        if submit {
            self.submit();
        }

        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

impl LauncherApp {
    /// 回答待ちカード（質問・show_view）の一覧と操作。
    fn cards_ui(&mut self, ui: &mut egui::Ui, pending: &mut Vec<Request>) {
        if self.cards.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!("回答待ち（{}）", self.cards.len()))
                .strong()
                .color(Color32::from_rgb(255, 190, 90)),
        );
        // 借用を分けるため、カードは一時的に取り出す。
        let cards = std::mem::take(&mut self.cards);
        egui::ScrollArea::vertical()
            .id_salt("cards")
            .max_height(360.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for question in &cards.questions {
                    let edit = self
                        .edits
                        .entry(format!("q:{}", question.id))
                        .or_insert_with(|| CardEdit::for_question(question));
                    question_ui(ui, question, edit, pending);
                }
                for view in &cards.views {
                    let edit = self
                        .edits
                        .entry(format!("v:{}", view.id))
                        .or_insert_with(|| CardEdit::for_view(view));
                    view_ui(ui, view, edit, pending);
                }
            });
        // 消えたカードの編集状態は捨てる。
        let alive: Vec<String> = cards
            .questions
            .iter()
            .map(|q| format!("q:{}", q.id))
            .chain(cards.views.iter().map(|v| format!("v:{}", v.id)))
            .collect();
        self.edits.retain(|key, _| alive.contains(key));
        self.cards = cards;
    }
}

/// カード 1 枚分の編集状態（入力値・フォーム・選択）。カード id ごとに保持する。
#[derive(Default)]
struct CardEdit {
    inputs: cards::InputValues,
    fields: BTreeMap<String, String>,
    selected: Vec<String>,
    custom: String,
}

impl CardEdit {
    fn for_question(_question: &QuestionCard) -> Self {
        Self::default()
    }

    fn for_view(view: &ViewCard) -> Self {
        let inputs = view
            .inputs
            .iter()
            .map(|input| (input.id().to_string(), input.default_value()))
            .collect();
        let fields = view
            .form
            .as_ref()
            .map(|form| {
                form.fields
                    .iter()
                    .map(|field| (field.id.clone(), field.value.clone()))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            inputs,
            fields,
            selected: Vec::new(),
            custom: String::new(),
        }
    }
}

fn question_ui(
    ui: &mut egui::Ui,
    question: &QuestionCard,
    edit: &mut CardEdit,
    pending: &mut Vec<Request>,
) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(format!("{}: {}", question.bot, question.question)).strong());
        if let Some(detail) = &question.detail {
            ui.label(RichText::new(detail).small().weak());
        }
        ui.horizontal_wrapped(|ui| {
            for option in &question.options {
                if question.multi_select {
                    let selected = edit.selected.iter().any(|label| label == &option.label);
                    let label = if selected {
                        format!("✔ {}", option.label)
                    } else {
                        format!("　{}", option.label)
                    };
                    let button = ui.button(label);
                    let pressed = button.clicked();
                    if let Some(description) = &option.description {
                        button.on_hover_text(description);
                    }
                    if pressed {
                        if selected {
                            edit.selected.retain(|label| label != &option.label);
                        } else {
                            edit.selected.push(option.label.clone());
                        }
                    }
                } else {
                    let button = ui.button(&option.label);
                    let clicked = button.clicked();
                    if let Some(description) = &option.description {
                        button.on_hover_text(description);
                    }
                    if clicked {
                        pending.push(Request::AnswerQuestion {
                            session_id: question.session_id.clone(),
                            question_id: question.id.clone(),
                            selected: vec![option.label.clone()],
                            custom: String::new(),
                        });
                    }
                }
            }
            if question.multi_select {
                if ui.button("選択したものを送信").clicked() && !edit.selected.is_empty() {
                    pending.push(Request::AnswerQuestion {
                        session_id: question.session_id.clone(),
                        question_id: question.id.clone(),
                        selected: edit.selected.clone(),
                        custom: String::new(),
                    });
                }
            }
        });
        if question.allow_custom {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut edit.custom)
                        .hint_text("自由記述で答える")
                        .desired_width(300.0),
                );
                if ui.button("自由記述で送信").clicked() && !edit.custom.trim().is_empty() {
                    pending.push(Request::AnswerQuestion {
                        session_id: question.session_id.clone(),
                        question_id: question.id.clone(),
                        selected: Vec::new(),
                        custom: edit.custom.clone(),
                    });
                }
            });
        }
    });
}

fn view_ui(ui: &mut egui::Ui, view: &ViewCard, edit: &mut CardEdit, pending: &mut Vec<Request>) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(format!("{}: {}", view.bot, view.title)).strong());
        for note in &view.notes {
            ui.label(RichText::new(note).small());
        }

        if !view.inputs.is_empty() {
            ui.add_space(2.0);
            for input in &view.inputs {
                input_ui(ui, input, edit);
            }
        }

        if let Some(form) = &view.form {
            form_ui(ui, view, form, edit, pending);
        }

        ui.horizontal_wrapped(|ui| {
            for action in &view.actions {
                if ui.button(&action.label).clicked() {
                    pending.push(Request::AnswerView {
                        session_id: view.session_id.clone(),
                        view_id: view.id.clone(),
                        action: action.action.clone(),
                        values: cards::build_action_values(action, &edit.inputs),
                    });
                }
            }
        });
    });
}

fn form_ui(
    ui: &mut egui::Ui,
    view: &ViewCard,
    form: &FormSpec,
    edit: &mut CardEdit,
    pending: &mut Vec<Request>,
) {
    for field in &form.fields {
        if field.read_only {
            ui.label(
                RichText::new(format!("{}: {}", field.label, field.value))
                    .small()
                    .weak(),
            );
            continue;
        }
        ui.label(RichText::new(&field.label).small());
        let buffer = edit.fields.entry(field.id.clone()).or_default();
        if field.multiline {
            ui.add(
                egui::TextEdit::multiline(buffer)
                    .hint_text(field.placeholder.clone().unwrap_or_default())
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
        } else {
            ui.add(
                egui::TextEdit::singleline(buffer)
                    .hint_text(field.placeholder.clone().unwrap_or_default())
                    .desired_width(300.0),
            );
        }
    }
    ui.horizontal(|ui| {
        if ui.button(&form.submit_label).clicked() {
            pending.push(Request::AnswerView {
                session_id: view.session_id.clone(),
                view_id: view.id.clone(),
                action: form.action.clone(),
                values: cards::build_form_values(form, &edit.fields, &edit.inputs),
            });
        }
        if ui.button(&form.cancel_label).clicked() {
            pending.push(Request::AnswerView {
                session_id: view.session_id.clone(),
                view_id: view.id.clone(),
                action: form.action.clone(),
                values: cards::build_form_cancel(&edit.inputs),
            });
        }
    });
}

fn input_ui(ui: &mut egui::Ui, input: &InputSpec, edit: &mut CardEdit) {
    let id = input.id().to_string();
    match input {
        InputSpec::Slider {
            label,
            min,
            max,
            step,
            unit,
            ..
        } => {
            let mut value = edit
                .inputs
                .get(&id)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(*min);
            let mut slider = egui::Slider::new(&mut value, *min..=*max).text(label.clone());
            if let Some(step) = step {
                slider = slider.step_by(*step);
            }
            if let Some(unit) = unit {
                slider = slider.suffix(format!(" {unit}"));
            }
            if ui.add(slider).changed() {
                edit.inputs.insert(id, serde_json::json!(value));
            }
        }
        InputSpec::Number {
            label,
            min,
            max,
            step,
            unit,
            ..
        } => {
            let mut value = edit
                .inputs
                .get(&id)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0);
            ui.horizontal(|ui| {
                ui.label(label);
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
                    edit.inputs.insert(id, serde_json::json!(value));
                }
            });
        }
        InputSpec::Choice {
            label, options, ..
        } => {
            let current = edit
                .inputs
                .get(&id)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string();
            let shown = options
                .iter()
                .find(|option| option.value == current)
                .map(|option| option.label.clone())
                .unwrap_or_else(|| current.clone());
            ui.horizontal(|ui| {
                ui.label(label);
                egui::ComboBox::from_id_salt(format!("choice:{id}"))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for option in options {
                            let picked = option.value == current;
                            if ui.selectable_label(picked, &option.label).clicked() {
                                edit.inputs
                                    .insert(id.clone(), serde_json::json!(option.value));
                            }
                        }
                    });
            });
        }
        InputSpec::Toggle { label, .. } => {
            let mut value = edit
                .inputs
                .get(&id)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            if ui.checkbox(&mut value, label).changed() {
                edit.inputs.insert(id, serde_json::json!(value));
            }
        }
    }
}

fn render_markdown(ui: &mut egui::Ui, text: &str) {
    for block in markdown::parse(text) {
        match block {
            markdown::Block::Heading { level, text } => {
                let size = match level {
                    1 => 20.0,
                    2 => 18.0,
                    _ => 16.0,
                };
                ui.label(RichText::new(text).size(size).strong());
            }
            markdown::Block::Bullet { depth, text } => {
                ui.horizontal(|ui| {
                    ui.add_space(depth as f32 * 14.0 + 4.0);
                    ui.label("•");
                    render_inline(ui, &text);
                });
            }
            markdown::Block::Numbered { number, text } => {
                ui.horizontal(|ui| {
                    ui.label(format!("{number}."));
                    render_inline(ui, &text);
                });
            }
            markdown::Block::Code { lang, text } => {
                if !lang.is_empty() {
                    ui.label(RichText::new(lang).small().weak());
                }
                egui::Frame::none()
                    .fill(Color32::from_rgb(30, 32, 38))
                    .inner_margin(egui::Margin::same(6.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(text).monospace().size(14.0),
                            )
                            .wrap_mode(egui::TextWrapMode::Wrap),
                        );
                    });
            }
            markdown::Block::Quote(text) => {
                ui.label(RichText::new(text).italics().weak());
            }
            markdown::Block::Paragraph(text) => {
                ui.horizontal_wrapped(|ui| render_inline(ui, &text));
            }
        }
    }
}

fn render_inline(ui: &mut egui::Ui, text: &str) {
    for part in markdown::inline(text) {
        match part {
            markdown::Inline::Text(value) => {
                ui.label(value);
            }
            markdown::Inline::Code(value) => {
                ui.code(value);
            }
            markdown::Inline::Bold(value) => {
                ui.label(RichText::new(value).strong());
            }
            markdown::Inline::Link { label, url } => {
                ui.label(
                    RichText::new(label)
                        .underline()
                        .color(Color32::from_rgb(120, 170, 255)),
                )
                .on_hover_text(url);
            }
        }
    }
}

fn hotkey_label(hotkey: &Option<Hotkey>) -> String {
    if hotkey.is_some() {
        "Alt+Space".to_string()
    } else {
        "ホットキー無効".to_string()
    }
}

fn install_hotkey() -> (Option<Hotkey>, Option<String>) {
    let spec = crate::config::load()
        .ok()
        .and_then(|config| config.hotkey)
        .unwrap_or_else(|| DEFAULT_HOTKEY.to_string());
    let (modifiers, key) = match launcher::parse_hotkey(&spec) {
        Ok(parsed) => parsed,
        Err(error) => return (None, Some(format!("{error}"))),
    };
    let code_name = launcher::key_code_name(&key);
    let code: global_hotkey::hotkey::Code = match code_name.parse() {
        Ok(code) => code,
        Err(_) => return (None, Some(format!("unknown key: {key}"))),
    };
    let mut hotkey_modifiers = global_hotkey::hotkey::Modifiers::empty();
    if modifiers.alt {
        hotkey_modifiers |= global_hotkey::hotkey::Modifiers::ALT;
    }
    if modifiers.ctrl {
        hotkey_modifiers |= global_hotkey::hotkey::Modifiers::CONTROL;
    }
    if modifiers.shift {
        hotkey_modifiers |= global_hotkey::hotkey::Modifiers::SHIFT;
    }
    if modifiers.super_key {
        hotkey_modifiers |= global_hotkey::hotkey::Modifiers::SUPER;
    }
    let hotkey = global_hotkey::hotkey::HotKey::new(Some(hotkey_modifiers), code);
    match global_hotkey::GlobalHotKeyManager::new() {
        Ok(manager) => {
            let id = hotkey.id();
            match manager.register(hotkey) {
                Ok(()) => (
                    Some(Hotkey {
                        _manager: manager,
                        id,
                    }),
                    None,
                ),
                Err(error) => (None, Some(format!("{error}"))),
            }
        }
        Err(error) => (None, Some(format!("{error}"))),
    }
}

fn install_fonts(ctx: &egui::Context) {
    const CANDIDATES: &[&str] = &[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJKjp-Regular.otf",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
        "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
        "C:\\Windows\\Fonts\\meiryo.ttc",
        "C:\\Windows\\Fonts\\msgothic.ttc",
        "C:\\Windows\\Fonts\\YuGothM.ttc",
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/Library/Fonts/Arial Unicode.ttf",
    ];
    let Some(bytes) = CANDIDATES.iter().find_map(|path| std::fs::read(path).ok()) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("jp".to_owned(), egui::FontData::from_owned(bytes).into());
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.insert(0, "jp".to_owned());
    }
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        family.push("jp".to_owned());
    }
    ctx.set_fonts(fonts);
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod tray {
    use tray_icon::menu::{Menu, MenuId, MenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub struct Tray {
        pub _icon: TrayIcon,
        pub show_id: MenuId,
        pub quit_id: MenuId,
    }

    pub fn create() -> Option<Tray> {
        let menu = Menu::new();
        let show = MenuItem::new("表示", true, None);
        let quit = MenuItem::new("終了", true, None);
        menu.append(&show).ok()?;
        menu.append(&quit).ok()?;
        let icon = Icon::from_rgba(icon_rgba(), 32, 32).ok()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("win-dev")
            .with_icon(icon)
            .build()
            .ok()?;
        Some(Tray {
            _icon: tray,
            show_id: show.id().clone(),
            quit_id: quit.id().clone(),
        })
    }

    /// 32x32 の簡易アイコン（青地に白の「>」）。
    fn icon_rgba() -> Vec<u8> {
        let mut rgba = Vec::with_capacity(32 * 32 * 4);
        for y in 0..32u32 {
            for x in 0..32u32 {
                let chevron = (x >= 9 && x <= 11 && (5..=26).contains(&y))
                    || (x >= 12 && x <= 16 && ((y >= 8 && y <= 15) || (y >= 16 && y <= 23)));
                if chevron {
                    rgba.extend_from_slice(&[255, 255, 255, 255]);
                } else {
                    rgba.extend_from_slice(&[40, 90, 200, 255]);
                }
            }
        }
        rgba
    }
}
