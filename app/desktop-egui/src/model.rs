//! 画面の状態と、描画から独立した判断。
//!
//! ここには egui を触らない純粋な処理だけを置く（テストはこの層で書く）。
//! v0.6.1 の仕様をそのまま持つ: **既定の送信先は無い**。送信先は `@Bot名` か
//! 一覧の「送信先にする」で選び、`config.default_bot` に保存する。

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use baton::cards::{CardAction, Cards, FormSpec, InputSpec, QuestionCard, ViewCard};
use serde_json::Value;

use crate::i18n;

/// 最近の返信（DS Bot から届いた本文）。Markdown として描画する。
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub id: u64,
    pub bot: String,
    pub text: String,
    pub at: SystemTime,
}

/// push 遷移で開いている詳細。`None` はコマンドパレット。
#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    Question(QuestionCard),
    View(ViewCard),
    Reply(Reply),
}

impl Detail {
    /// data-testid 相当の識別子（egui のウィジェット id に使う）。
    pub fn key(&self) -> String {
        match self {
            Detail::Question(card) => format!("detail:question:{}", card.id),
            Detail::View(card) => format!("detail:view:{}", card.id),
            Detail::Reply(reply) => format!("detail:reply:{}", reply.id),
        }
    }

    pub fn bot(&self) -> &str {
        match self {
            Detail::Question(card) => &card.bot,
            Detail::View(card) => &card.bot,
            Detail::Reply(reply) => &reply.bot,
        }
    }

    /// パンくずの 2 つ目（Bot 名の隣）。
    pub fn crumb(&self) -> String {
        match self {
            Detail::Question(card) => card.question.clone(),
            Detail::View(card) => card.title.clone(),
            Detail::Reply(_) => i18n::t("detail.reply").to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Send,
    Card,
    Reply,
    Bot,
    Action,
}

impl RowKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RowKind::Send => "send",
            RowKind::Card => "card",
            RowKind::Reply => "reply",
            RowKind::Bot => "bot",
            RowKind::Action => "action",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Send,
    Bots,
    Questions,
    Replies,
    Output,
    Actions,
}

impl Group {
    pub fn as_str(self) -> &'static str {
        match self {
            Group::Send => "send",
            Group::Bots => "bots",
            Group::Questions => "questions",
            Group::Replies => "replies",
            Group::Output => "output",
            Group::Actions => "actions",
        }
    }

    pub fn heading(self, card_count: usize) -> String {
        match self {
            Group::Send => i18n::t("app.group.send").to_string(),
            Group::Bots => i18n::t("app.group.bots").to_string(),
            Group::Questions => {
                i18n::tf("app.group.questions", &[("count", &card_count.to_string())])
            }
            Group::Replies => i18n::t("app.group.replies").to_string(),
            Group::Output => i18n::t("app.group.output").to_string(),
            Group::Actions => i18n::t("app.group.actions").to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Accent,
    Warn,
    Good,
    Muted,
}

/// 一覧の 1 行。`id` は data-testid 相当（`cmd-row` + kind + id）。
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub id: String,
    pub group: Group,
    pub title: String,
    pub subtitle: String,
    /// アバターに出す 1 文字の元（Bot 名）。
    pub avatar: String,
    pub badge: Option<String>,
    pub badge_tone: Tone,
    /// 選んだときに既定の送信先（`default_bot`）へ保存するか。
    /// `@` の候補から選ぶのは「今回だけ」なので false。
    pub persist_target: bool,
}

impl Row {
    /// egui のウィジェット id に使う一意な名前。
    pub fn widget_key(&self) -> String {
        format!("cmd-row:{:?}:{}", self.kind, self.id)
    }
}

/// 一覧を作るための入力（状態の写し）。
pub struct RowInput<'a> {
    pub input: &'a str,
    pub target: Option<&'a str>,
    pub cards: &'a Cards,
    pub replies: &'a [Reply],
    pub bots: &'a [String],
}

/// 入力欄の先頭が `@` のときの補完プレフィックス。
pub fn mention_prefix(input: &str) -> Option<&str> {
    baton::launcher::mention_prefix(input)
}

/// 設定を開くショートカットの表示。macOS は `⌘ ,`、それ以外は `Ctrl+,`。
///
/// Windows のフォントに `⌘`（U+2318）が無く、豆腐（別の字）で描かれるため分ける。
/// キーの受け付けは `ui::handle_keys`（Ctrl/Cmd + カンマ）。
pub fn settings_shortcut() -> String {
    if cfg!(target_os = "macos") {
        "⌘ ,".to_string()
    } else {
        "Ctrl+,".to_string()
    }
}

/// 一覧の行を組み立てる（`App.tsx` の並びと同じ）。
pub fn rows_for(state: &RowInput) -> Vec<Row> {
    let mut rows = Vec::new();
    let card_count = state.cards.len();

    if let Some(prefix) = mention_prefix(state.input) {
        let names = baton::launcher::mention_candidates(state.bots, prefix);
        for name in names {
            rows.push(Row {
                kind: RowKind::Bot,
                id: name.clone(),
                group: Group::Bots,
                title: name.clone(),
                subtitle: i18n::t("app.bot.send_to").to_string(),
                avatar: name.clone(),
                badge: (state.target == Some(name.as_str()))
                    .then(|| i18n::t("app.bot.selected").to_string()),
                badge_tone: Tone::Good,
                // `@` の候補は今回だけの宛先（保存しない）。
                persist_target: false,
            });
        }
        return rows;
    }

    let text = state.input.trim();
    if !text.is_empty() {
        // 表示する宛先は、実際に送る宛先と同じ値（v0.6.3）。
        let plan = plan_send(state.target, state.input);
        rows.push(Row {
            kind: RowKind::Send,
            id: "send".to_string(),
            group: Group::Send,
            title: match &plan.target {
                Some(target) => i18n::tf("app.send.title", &[("target", target)]),
                None => i18n::t("app.send.title.none").to_string(),
            },
            subtitle: state.input.to_string(),
            avatar: plan.target.clone().unwrap_or_else(|| "B".to_string()),
            badge: Some("Enter".to_string()),
            badge_tone: Tone::Accent,
            persist_target: false,
        });
    }

    if card_count > 0 {
        for question in &state.cards.questions {
            let mut subtitle = format!(
                "{}・{}",
                question.bot,
                i18n::t(if question.multi_select {
                    "app.card.multi"
                } else {
                    "app.card.single"
                })
            );
            if question.allow_custom {
                subtitle.push('・');
                subtitle.push_str(i18n::t("app.card.custom"));
            }
            rows.push(Row {
                kind: RowKind::Card,
                id: question.id.clone(),
                group: Group::Questions,
                title: question.question.clone(),
                subtitle,
                avatar: question.bot.clone(),
                badge: Some(i18n::t("app.card.question").to_string()),
                badge_tone: Tone::Warn,
                persist_target: false,
            });
        }
        for view in &state.cards.views {
            rows.push(Row {
                kind: RowKind::Card,
                id: view.id.clone(),
                group: Group::Questions,
                title: view.title.clone(),
                avatar: view.bot.clone(),
                subtitle: format!(
                    "{}・{}",
                    view.bot,
                    i18n::t(if view.form.is_some() {
                        "app.card.form"
                    } else {
                        "app.card.confirm"
                    })
                ),
                badge: Some(i18n::t("app.card.card").to_string()),
                badge_tone: Tone::Warn,
                persist_target: false,
            });
        }
    }

    for reply in state.replies {
        rows.push(Row {
            kind: RowKind::Reply,
            id: reply.id.to_string(),
            group: Group::Replies,
            title: summary(&reply.text),
            subtitle: format!("{}・{}", reply.bot, time_of(reply.at)),
            avatar: reply.bot.clone(),
            badge: None,
            badge_tone: Tone::Muted,
            persist_target: false,
        });
    }

    for name in state.bots {
        rows.push(Row {
            kind: RowKind::Bot,
            id: name.clone(),
            group: Group::Bots,
            title: name.clone(),
            subtitle: i18n::t("app.bot.make_target").to_string(),
            avatar: name.clone(),
            badge: (state.target == Some(name.as_str()))
                .then(|| i18n::t("app.bot.selected").to_string()),
            badge_tone: Tone::Good,
            // 一覧の「送信先にする」= 既定の送信先として保存する。
            persist_target: true,
        });
    }

    for (id, title_key, sub_key) in [
        ("status", "app.action.status.title", "app.action.status.sub"),
        ("pair", "app.action.pair.title", "app.action.pair.sub"),
        ("update", "app.action.update.title", "app.action.update.sub"),
        (
            "settings",
            "app.action.settings.title",
            "app.action.settings.sub",
        ),
        ("quit", "app.action.quit.title", "app.action.quit.sub"),
    ] {
        // アバターは題名の頭文字（記号の「•」は小さな点にしか見えず、円の上に寄る）。
        let title = i18n::t(title_key).to_string();
        let avatar = title
            .chars()
            .next()
            .map(|ch| ch.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string());
        rows.push(Row {
            kind: RowKind::Action,
            id: id.to_string(),
            group: Group::Actions,
            title,
            subtitle: i18n::t(sub_key).to_string(),
            avatar,
            badge: (id == "settings").then(settings_shortcut),
            badge_tone: Tone::Muted,
            persist_target: false,
        });
    }

    rows
}

/// ↑↓ の移動（両端で折り返す。cmdk と同じ）。
pub fn move_selection(len: usize, current: Option<usize>, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let current = current.unwrap_or(0).min(len - 1);
    let next = (current as isize + delta).rem_euclid(len as isize);
    Some(next as usize)
}

/// `pair` / `status` / `update`（本文の先頭がこれらの語のとき）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendCommand {
    Pair,
    Status,
    Update,
}

impl SendCommand {
    pub fn as_str(self) -> &'static str {
        match self {
            SendCommand::Pair => "pair",
            SendCommand::Status => "status",
            SendCommand::Update => "update",
        }
    }
}

/// 実際に送る 1 行（Tauri 版 v0.6.3 の `planSend()` と同じ責務）。
#[derive(Clone, Debug, PartialEq)]
pub struct SendPlan {
    /// 実際に送る宛先（送信行の表示と同じ値）。
    pub target: Option<String>,
    /// 宛先として消費したあとの本文（`@Bot名` を含まない）。
    pub body: String,
    /// バックエンドへ渡す 1 行（コマンドなら本文そのもの）。
    pub input: String,
    /// コマンドとして扱うならその名前。
    pub command: Option<SendCommand>,
}

/// `@` を除いた本文がコマンドか（`@bob status` は status）。
pub fn command_of(body: &str) -> Option<SendCommand> {
    let trimmed = body.trim();
    for (word, command) in [
        ("pair", SendCommand::Pair),
        ("status", SendCommand::Status),
        ("update", SendCommand::Update),
    ] {
        if trimmed == word
            || trimmed
                .strip_prefix(word)
                .is_some_and(|rest| rest.starts_with(char::is_whitespace))
        {
            return Some(command);
        }
    }
    None
}

/// 宛先を書いた `@Bot名`（空白で終わるものだけ。`@Bot名` 単体は宛先にしない）。
fn mentioned_name(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('@')?;
    let name = rest.split(char::is_whitespace).next()?;
    (!name.is_empty() && name.len() != rest.len()).then_some(name)
}

/// 送信先が決まる文か（決まらない素の文は送らずに案内する）。
///
/// 本文が `@Bot名` で始まる文は、送信先を選んでいなくても送れる。
pub fn decide_send(target: Option<&str>, text: &str) -> bool {
    if target.is_some_and(|value| !value.trim().is_empty()) {
        return true;
    }
    let trimmed = text.trim();
    if command_of(trimmed).is_some() {
        return true;
    }
    match trimmed.strip_prefix('@') {
        Some(rest) => rest
            .split(char::is_whitespace)
            .next()
            .is_some_and(|name| !name.is_empty()),
        None => false,
    }
}

/// 実際に送る 1 行を組み立てる（v0.6.3）。
///
/// 既定の送信先があるときに `@bob hello` を打つと、以前は `@alice @bob hello` の
/// ように二重に付いていた（ホストは alice を宛先に取り、本文に `@bob` が残った）。
/// 本文が `@Bot名 ` で始まるときは、そちらを宛先にして本文からは取り除く。
pub fn plan_send(target: Option<&str>, text: &str) -> SendPlan {
    // 先頭の空白だけ落とす（末尾の空白は本文の一部なので触らない）。
    let head = text.trim_start();
    let mentioned = mentioned_name(head);
    let body = match mentioned {
        // `@` + 名前のあとの 1 文字（空白）を落としてから、先頭の空白を落とす。
        Some(name) => head[1 + name.len()..].trim_start().to_string(),
        None => text.to_string(),
    };
    let effective = mentioned
        .map(str::to_string)
        .or_else(|| {
            target
                .filter(|value| !value.trim().is_empty())
                .map(str::to_string)
        });
    let command = command_of(&body);
    let input = match command {
        // コマンドは宛先を付けない（バックエンドが操作として解釈する）。
        Some(_) => body.trim().to_string(),
        None => match &effective {
            Some(target) => format!("@{target} {body}"),
            None => body.clone(),
        },
    };
    SendPlan {
        target: effective,
        body,
        input,
        command,
    }
}

/// 本文の 1 行目を一覧用に短くする。
pub fn summary(text: &str) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let cleaned = first.trim_start_matches('#').trim();
    truncate(cleaned, 80)
}

/// 文字数ではなく「表示幅」ではなく、単純に文字数で切る（日本語は 1 文字 1 単位）。
pub fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// 届いてからの経過時間（`HH:MM` の代わり。ロケール非依存で 3 言語に出せる）。
pub fn time_of(at: SystemTime) -> String {
    elapsed_label(at, SystemTime::now())
}

pub fn elapsed_label(at: SystemTime, now: SystemTime) -> String {
    let elapsed = now.duration_since(at).unwrap_or(Duration::ZERO);
    let minutes = elapsed.as_secs() / 60;
    if minutes < 1 {
        i18n::t("time.now").to_string()
    } else if minutes < 60 {
        i18n::tf("time.minutes", &[("count", &minutes.to_string())])
    } else {
        i18n::tf("time.hours", &[("count", &(minutes / 60).to_string())])
    }
}

/// アバターの 1 文字（Bot 名の先頭。英字は大文字）。
pub fn avatar_text(name: &str) -> String {
    name.chars()
        .next()
        .map(|ch| ch.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string())
}

/* ---------------- 回答カードの状態 ---------------- */

/// 質問カードの選択状態。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestionState {
    pub selected: Vec<String>,
    pub custom: String,
}

impl QuestionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn toggle(&mut self, label: &str) {
        if let Some(index) = self.selected.iter().position(|item| item == label) {
            self.selected.remove(index);
        } else {
            self.selected.push(label.to_string());
        }
    }

    /// 固定アクションバーの主操作（multiSelect / allowCustom のときだけ）。
    pub fn submit_label(&self, card: &QuestionCard) -> Option<String> {
        if card.multi_select {
            Some(i18n::tf(
                "detail.submit.multi",
                &[("count", &self.selected.len().to_string())],
            ))
        } else if card.allow_custom {
            Some(i18n::t("detail.submit.free").to_string())
        } else {
            None
        }
    }

    pub fn can_submit(&self, card: &QuestionCard) -> bool {
        (card.multi_select && !self.selected.is_empty())
            || (card.allow_custom && !self.custom.trim().is_empty())
    }

    /// 送る内容。送れないときは `None`。
    pub fn answer(&self, card: &QuestionCard) -> Option<(Vec<String>, String)> {
        if card.multi_select || card.allow_custom {
            if !self.can_submit(card) {
                return None;
            }
            return Some((self.selected.clone(), self.custom.trim().to_string()));
        }
        None
    }
}

/// show_view の入力状態（inputs + form の値）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewState {
    pub inputs: BTreeMap<String, Value>,
    pub fields: BTreeMap<String, String>,
}

impl ViewState {
    pub fn new(card: &ViewCard) -> Self {
        let mut state = Self::default();
        for spec in &card.inputs {
            state
                .inputs
                .insert(spec.id().to_string(), spec.default_value());
        }
        if let Some(form) = &card.form {
            for field in &form.fields {
                state.fields.insert(field.id.clone(), field.value.clone());
            }
        }
        state
    }

    /// `view-reply` の values。入力があれば `inputs` を足す。
    pub fn payload(&self, values: Value) -> Value {
        if self.inputs.is_empty() {
            return values;
        }
        let mut object = match values {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        object.insert(
            "inputs".to_string(),
            Value::Object(self.inputs.clone().into_iter().collect()),
        );
        Value::Object(object)
    }

    /// form の送信値（readOnly はカードの初期値を使う）。
    pub fn form_values(&self, form: &FormSpec) -> Value {
        let mut object = serde_json::Map::new();
        for field in &form.fields {
            let value = if field.read_only {
                field.value.clone()
            } else {
                self.fields.get(&field.id).cloned().unwrap_or_default()
            };
            object.insert(field.id.clone(), Value::String(value));
        }
        Value::Object(object)
    }

    pub fn set_input(&mut self, id: &str, value: Value) {
        self.inputs.insert(id.to_string(), value);
    }
}

/// 固定アクションバーの主操作（form か、最初のボタン）。
#[derive(Clone, Debug, PartialEq)]
pub enum Primary {
    Form(FormSpec),
    Button(CardAction),
}

impl Primary {
    pub fn label(&self) -> String {
        match self {
            Primary::Form(form) => form.submit_label.clone(),
            Primary::Button(action) => action.label.clone(),
        }
    }
}

/// show_view の主操作。
pub fn view_primary(card: &ViewCard) -> Option<Primary> {
    if let Some(form) = &card.form {
        return Some(Primary::Form(form.clone()));
    }
    card.actions.first().cloned().map(Primary::Button)
}

/// 入力ウィジェットの見出し（カードの仕様から）。
pub fn input_label(spec: &InputSpec) -> &str {
    match spec {
        InputSpec::Slider { label, .. }
        | InputSpec::Number { label, .. }
        | InputSpec::Choice { label, .. }
        | InputSpec::Toggle { label, .. } => label,
    }
}

/// スライダーの目盛り（`egui::Slider` は整数・小数の両方を扱える）。
pub fn slider_bounds(spec: &InputSpec) -> Option<(f64, f64, f64)> {
    match spec {
        InputSpec::Slider {
            min, max, step, ..
        } => Some((*min, *max, step.unwrap_or(1.0))),
        _ => None,
    }
}

/* ---------------- @Bot名 の Tab 補完（v0.6.2 と同じ挙動） ---------------- */

/// Tab で候補を巡回しているあいだの状態。
#[derive(Clone, Debug, PartialEq)]
pub struct MentionCycle {
    pub base: String,
    pub index: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MentionCompletion {
    pub value: String,
    pub cycle: Option<MentionCycle>,
    /// 1 件に確定したときの Bot 名（`default_bot` に保存する）。
    pub save_default_bot: Option<String>,
}

/// 入力に書かれた送信先（`@名 文` の `名`）。
pub fn mention_target(input: &str) -> Option<&str> {
    let rest = input.strip_prefix('@')?;
    let name = rest.split(char::is_whitespace).next()?;
    if name.is_empty() || name.len() == rest.len() {
        return None;
    }
    Some(name)
}

/// 候補（部分一致。Tauri 版の一覧と同じ規則）。
pub fn mention_candidates<'a>(bots: &'a [String], prefix: &str) -> Vec<&'a String> {
    let needle = prefix.trim().to_lowercase();
    bots.iter()
        .filter(|name| name.to_lowercase().contains(&needle))
        .collect()
}

fn common_prefix(names: &[&String]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    let mut prefix: Vec<char> = first.chars().collect();
    for name in names.iter().skip(1) {
        let other: Vec<char> = name.chars().collect();
        let keep = prefix
            .iter()
            .zip(other.iter())
            .take_while(|(a, b)| a.to_lowercase().to_string() == b.to_lowercase().to_string())
            .count();
        prefix.truncate(keep);
    }
    prefix.into_iter().collect()
}

/// Tab を押したときの結果。`None` なら「何もしない」（既定の Tab を奪わない）。
pub fn complete_mention(
    input: &str,
    bots: &[String],
    cycle: Option<&MentionCycle>,
) -> Option<MentionCompletion> {
    let prefix = match cycle {
        Some(cycle) => cycle.base.as_str(),
        None => mention_prefix(input)?,
    };
    let candidates = mention_candidates(bots, prefix);
    if candidates.is_empty() {
        return None;
    }
    if candidates.len() == 1 {
        let name = candidates[0].clone();
        return Some(MentionCompletion {
            value: format!("@{name} "),
            cycle: None,
            save_default_bot: Some(name),
        });
    }
    if let Some(cycle) = cycle {
        let index = (cycle.index + 1) % candidates.len();
        return Some(MentionCompletion {
            value: format!("@{}", candidates[index]),
            cycle: Some(MentionCycle {
                base: cycle.base.clone(),
                index,
            }),
            save_default_bot: None,
        });
    }
    let common = common_prefix(&candidates);
    if common.chars().count() > prefix.chars().count() {
        return Some(MentionCompletion {
            value: format!("@{common}"),
            cycle: None,
            save_default_bot: None,
        });
    }
    Some(MentionCompletion {
        value: format!("@{}", candidates[0]),
        cycle: Some(MentionCycle {
            base: prefix.to_string(),
            index: 0,
        }),
        save_default_bot: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use baton::cards::OptionItem;

    fn question(multi: bool, custom: bool) -> QuestionCard {
        QuestionCard {
            session_id: "sess".into(),
            id: "q-1".into(),
            bot: "秘書".into(),
            question: "どちらにしますか".into(),
            detail: None,
            options: vec![
                OptionItem {
                    label: "はい".into(),
                    description: None,
                },
                OptionItem {
                    label: "いいえ".into(),
                    description: None,
                },
            ],
            multi_select: multi,
            allow_custom: custom,
        }
    }

    fn view_with_form() -> ViewCard {
        ViewCard {
            session_id: "sess".into(),
            id: "v-1".into(),
            bot: "秘書".into(),
            title: "フォーム".into(),
            notes: vec![],
            actions: vec![],
            inputs: vec![],
            form: Some(FormSpec {
                action: "form-1".into(),
                submit_label: "送信".into(),
                cancel_label: "キャンセル".into(),
                fields: vec![baton::cards::FormField {
                    id: "name".into(),
                    label: "お名前".into(),
                    placeholder: None,
                    value: String::new(),
                    multiline: false,
                    read_only: false,
                }],
            }),
        }
    }

    fn reply(id: u64, text: &str) -> Reply {
        Reply {
            id,
            bot: "秘書".into(),
            text: text.into(),
            at: SystemTime::now(),
        }
    }

    fn rows(input: &str, target: Option<&str>, cards: &Cards, replies: &[Reply]) -> Vec<Row> {
        rows_for(&RowInput {
            input,
            target,
            cards,
            replies,
            bots: &["秘書".to_string(), "総指揮".to_string()],
        })
    }

    #[test]
    fn cards_are_listed_without_a_watch_bot_setting() {
        // カードはワーカーが watch_bot に関係なく流してくる。ここでは
        // 「カードが来たら必ず一覧に載る」ことを固定する（既定の送信先は無関係）。
        let mut cards = Cards::default();
        cards.questions.push(question(false, false));
        let rows = rows("", None, &cards, &[]);
        assert!(rows
            .iter()
            .any(|row| row.kind == RowKind::Card && row.id == "q-1"));
    }

    #[test]
    fn mention_mode_lists_only_bots() {
        let all = rows("@", None, &Cards::default(), &[]);
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|row| row.kind == RowKind::Bot));
        // 候補は前方一致を優先する。
        let filtered = rows("@秘", None, &Cards::default(), &[]);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "秘書");
    }

    #[test]
    fn plain_text_shows_the_send_row_and_keeps_the_command_rows() {
        let rows = rows("こんにちは", Some("秘書"), &Cards::default(), &[]);
        let first = &rows[0];
        assert_eq!(first.kind, RowKind::Send);
        assert_eq!(first.subtitle, "こんにちは");
        assert!(first.title.contains("秘書"), "{}", first.title);
        assert!(rows.iter().any(|row| row.kind == RowKind::Action));
    }

    #[test]
    fn replies_are_listed_below_cards() {
        let cards = Cards::default();
        let rows = rows("", None, &cards, &[reply(1, "# 見出し\n本文")]);
        let row = rows.iter().find(|row| row.kind == RowKind::Reply).unwrap();
        assert_eq!(row.title, "見出し");
        assert!(!row.title.contains('#'));
    }

    #[test]
    fn selection_wraps_at_both_ends() {
        assert_eq!(move_selection(3, Some(0), -1), Some(2));
        assert_eq!(move_selection(3, Some(2), 1), Some(0));
        assert_eq!(move_selection(3, None, 1), Some(1));
        assert_eq!(move_selection(0, None, 1), None);
    }

    fn plan_of(target: Option<&str>, text: &str) -> SendPlan {
        plan_send(target, text)
    }

    #[test]
    fn the_mention_in_the_text_wins_over_the_default_target() {
        // 既定 alice + `@bob hello` → 宛先 bob・本文 hello（以前は @alice @bob hello）。
        assert_eq!(
            plan_of(Some("alice"), "@bob hello"),
            SendPlan {
                target: Some("bob".into()),
                body: "hello".into(),
                input: "@bob hello".into(),
                command: None,
            }
        );
    }

    #[test]
    fn tab_completion_behaves_like_a_typed_mention() {
        let completion = complete_mention("@b", &["bob".to_string(), "alice".to_string()], None)
            .expect("completion");
        assert_eq!(completion.value, "@bob ");
        let value = format!("{}hello", completion.value);
        assert_eq!(plan_of(Some("alice"), &value).target.as_deref(), Some("bob"));
        assert_eq!(plan_of(Some("alice"), &value).input, "@bob hello");
    }

    #[test]
    fn the_mention_works_without_a_default_target() {
        assert_eq!(
            plan_of(None, "@bob hello"),
            SendPlan {
                target: Some("bob".into()),
                body: "hello".into(),
                input: "@bob hello".into(),
                command: None,
            }
        );
    }

    #[test]
    fn plain_text_uses_the_selected_target() {
        assert_eq!(
            plan_of(Some("alice"), "hello"),
            SendPlan {
                target: Some("alice".into()),
                body: "hello".into(),
                input: "@alice hello".into(),
                command: None,
            }
        );
    }

    #[test]
    fn the_body_never_keeps_the_mention() {
        let plan = plan_of(Some("alice"), "@bob  hello");
        assert_eq!(plan.body, "hello");
        assert_eq!(plan.input, "@bob hello");
        // 本文が空でも宛先は bob（`@bob ` のまま送る）。
        assert_eq!(
            plan_of(Some("alice"), "@bob "),
            SendPlan {
                target: Some("bob".into()),
                body: String::new(),
                input: "@bob ".into(),
                command: None,
            }
        );
    }

    #[test]
    fn a_command_after_the_mention_is_that_command() {
        // `@bob status` は status（宛先は bob）。`@` は付けて送らない。
        assert_eq!(
            plan_of(Some("alice"), "@bob status"),
            SendPlan {
                target: Some("bob".into()),
                body: "status".into(),
                input: "status".into(),
                command: Some(SendCommand::Status),
            }
        );
        assert_eq!(plan_of(None, "@bob status").command, Some(SendCommand::Status));
        assert_eq!(
            plan_of(Some("alice"), "@bob pair dsbot://pair?x=1"),
            SendPlan {
                target: Some("bob".into()),
                body: "pair dsbot://pair?x=1".into(),
                input: "pair dsbot://pair?x=1".into(),
                command: Some(SendCommand::Pair),
            }
        );
        assert_eq!(plan_of(Some("alice"), "@bob update").command, Some(SendCommand::Update));
        // 文中の語はコマンドにしない。
        assert_eq!(plan_of(Some("alice"), "@bob please update later").command, None);
        assert_eq!(plan_of(Some("alice"), "hello status").command, None);
    }

    #[test]
    fn commands_need_a_word_boundary() {
        assert_eq!(command_of("status"), Some(SendCommand::Status));
        assert_eq!(command_of("  pair dsbot://x"), Some(SendCommand::Pair));
        assert_eq!(command_of("update now"), Some(SendCommand::Update));
        assert_eq!(command_of("pairing"), None);
        assert_eq!(command_of("updatex"), None);
    }

    #[test]
    fn a_bare_at_or_at_with_space_is_plain_text() {
        // `@ こんにちは` は宛先にならない（空白が先に来る）。
        assert_eq!(
            plan_of(Some("alice"), "@ こんにちは"),
            SendPlan {
                target: Some("alice".into()),
                body: "@ こんにちは".into(),
                input: "@alice @ こんにちは".into(),
                command: None,
            }
        );
        assert_eq!(plan_of(None, "@ こんにちは").target, None);
        assert!(!decide_send(None, "@ こんにちは"));
        assert!(!decide_send(None, "   "));
    }

    #[test]
    fn decide_send_matches_the_v063_rules() {
        assert!(decide_send(Some("秘書"), "今日の予定"));
        assert!(!decide_send(None, "今日の予定"));
        // コマンドは送信先が要らない（`@` を除いた本文で判定）。
        for text in ["status", "pair dsbot://pair?x=1", "update", "@bob status"] {
            assert!(decide_send(None, text), "{text}");
        }
        // コマンドで始まらない文は素の文。
        assert!(!decide_send(None, "please update later"));
        // Tab 補完で `@Bot名 ` まで確定した入力も、そのまま送れる。
        assert!(decide_send(None, "@総指揮 今日の予定"));
        assert!(decide_send(None, "@秘书 你好"));
        // `@` 単体・`@ 文` は宛先にならない。
        assert!(!decide_send(None, "@"));
        assert!(!decide_send(None, "@ こんにちは"));
    }

    #[test]
    fn the_send_row_shows_the_same_target_it_will_send_to() {
        // 既定 alice + `@bob hello` の送信行は bob（v0.6.3）。
        let cards = Cards::default();
        let rows = rows("@bob hello", Some("alice"), &cards, &[]);
        let send = rows.iter().find(|row| row.kind == RowKind::Send).unwrap();
        assert!(send.title.contains("bob"), "{}", send.title);
        assert!(!send.title.contains("alice"), "{}", send.title);
    }

    #[test]
    fn single_choice_questions_submit_nothing_from_the_bar() {
        let card = question(false, false);
        let mut state = QuestionState::new();
        assert!(state.submit_label(&card).is_none());
        state.toggle("はい");
        assert!(state.answer(&card).is_none());
    }

    #[test]
    fn multi_select_needs_at_least_one_answer() {
        let card = question(true, false);
        let mut state = QuestionState::new();
        assert!(!state.can_submit(&card));
        assert!(state
            .submit_label(&card)
            .unwrap()
            .contains('0'));
        state.toggle("はい");
        state.toggle("いいえ");
        assert_eq!(
            state.answer(&card),
            Some((vec!["はい".into(), "いいえ".into()], String::new()))
        );
        state.toggle("はい");
        assert_eq!(state.answer(&card), Some((vec!["いいえ".into()], String::new())));
    }

    #[test]
    fn custom_text_counts_as_an_answer() {
        let card = question(false, true);
        let mut state = QuestionState::new();
        assert!(!state.can_submit(&card));
        state.custom = "  自分で書く  ".into();
        assert!(state.can_submit(&card));
        assert_eq!(
            state.answer(&card),
            Some((Vec::new(), "自分で書く".to_string()))
        );
    }

    #[test]
    fn form_values_use_the_typed_text_and_keep_read_only() {
        let mut card = view_with_form();
        if let Some(form) = card.form.as_mut() {
            form.fields.push(baton::cards::FormField {
                id: "fixed".into(),
                label: "固定".into(),
                placeholder: None,
                value: "そのまま".into(),
                multiline: false,
                read_only: true,
            });
        }
        let mut state = ViewState::new(&card);
        state.fields.insert("name".into(), "e2e から入力".into());
        let values = state.form_values(card.form.as_ref().unwrap());
        assert_eq!(values["name"], "e2e から入力");
        assert_eq!(values["fixed"], "そのまま");
    }

    #[test]
    fn inputs_are_merged_into_any_view_reply() {
        let card = ViewCard {
            inputs: vec![InputSpec::Toggle {
                id: "notify".into(),
                label: "通知".into(),
                value: true,
            }],
            ..view_with_form()
        };
        let state = ViewState::new(&card);
        let payload = state.payload(json!({ "confirmed": true }));
        assert_eq!(payload["confirmed"], true);
        assert_eq!(payload["inputs"]["notify"], true);
    }

    #[test]
    fn the_primary_action_is_the_first_button() {
        let card = ViewCard {
            form: None,
            actions: vec![CardAction {
                label: "はい".into(),
                action: "confirm-1".into(),
                values: json!({ "confirmed": true }),
            }],
            ..view_with_form()
        };
        let primary = view_primary(&card).unwrap();
        assert_eq!(primary.label(), "はい");
        assert_eq!(
            primary,
            Primary::Button(CardAction {
                label: "はい".into(),
                action: "confirm-1".into(),
                values: json!({ "confirmed": true }),
            })
        );
    }

    #[test]
    fn tab_confirms_a_single_candidate_and_saves_it() {
        let bots = vec!["総指揮".to_string(), "秘書".to_string(), "pilot".to_string()];
        let result = complete_mention("@秘", &bots, None).unwrap();
        assert_eq!(result.value, "@秘書 ");
        assert_eq!(result.save_default_bot.as_deref(), Some("秘書"));
        assert!(result.cycle.is_none());
    }

    #[test]
    fn tab_extends_to_the_common_prefix_then_cycles() {
        let bots = vec!["総指揮".to_string(), "総務".to_string()];
        let first = complete_mention("@", &bots, None).unwrap();
        assert_eq!(first.value, "@総");
        assert!(first.cycle.is_none());

        let mut cycle = None;
        let mut seen = Vec::new();
        for _ in 0..4 {
            let result = complete_mention("@総", &bots, cycle.as_ref()).unwrap();
            seen.push(result.value.clone());
            cycle = result.cycle.clone();
        }
        assert_eq!(seen, vec!["@総指揮", "@総務", "@総指揮", "@総務"]);
    }

    #[test]
    fn tab_does_nothing_without_candidates_or_a_mention() {
        let bots = vec!["総指揮".to_string()];
        assert!(complete_mention("@zzz", &bots, None).is_none());
        // `@` が無い / 本文が始まっているときは既定の Tab を奪わない。
        assert!(complete_mention("今日の予定", &bots, None).is_none());
        assert!(complete_mention("@総指揮 今日の予定", &bots, None).is_none());
    }

    #[test]
    fn mention_target_is_read_from_the_input() {
        assert_eq!(mention_target("@総指揮 今日の予定"), Some("総指揮"));
        assert_eq!(mention_target("@総指揮"), None);
        assert_eq!(mention_target("今日の予定"), None);
    }

    #[test]
    fn elapsed_time_is_readable_in_three_languages() {
        use baton::lang::{set_override, Lang};
        let _lang = crate::tests::support::lang_lock();
        let at = SystemTime::now();
        let later = at + Duration::from_secs(90);
        set_override(Some(Lang::Ja));
        assert_eq!(elapsed_label(at, later), "1 分前");
        set_override(Some(Lang::En));
        assert_eq!(elapsed_label(at, later), "1 min ago");
        set_override(Some(Lang::Zh));
        assert_eq!(elapsed_label(at, later), "1 分钟前");
        set_override(None);
    }

    #[test]
    fn summary_drops_markdown_noise_and_shortens() {
        assert_eq!(summary("\n\n  ## 見出し  \n本文"), "見出し");
        let long = "あ".repeat(120);
        let text = summary(&long);
        assert_eq!(text.chars().count(), 80);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn avatar_uses_the_first_character() {
        assert_eq!(avatar_text("総指揮"), "総");
        assert_eq!(avatar_text("pilot"), "P");
        assert_eq!(avatar_text(""), "?");
    }

    #[test]
    fn only_the_bot_list_persists_the_default_target() {
        let cards = Cards::default();
        let list = rows("", None, &cards, &[]);
        let bot = list.iter().find(|row| row.kind == RowKind::Bot).unwrap();
        assert!(bot.persist_target);
        assert!(list
            .iter()
            .filter(|row| row.kind != RowKind::Bot)
            .all(|row| !row.persist_target));

        // `@` の候補から選ぶのは今回だけ（保存しない）。
        let mentions = rows("@", None, &cards, &[]);
        assert!(!mentions.is_empty());
        assert!(mentions
            .iter()
            .all(|row| row.kind == RowKind::Bot && !row.persist_target));
    }
}
