//! Bot からの質問カード（ask_user）と show_view のカードを、`state` の JSON から読む。
//!
//! ホスト側の形は channel.js / tools.js:
//! - `state.questions` = { sessionId: { id, question, detail?, options:[{label,description?}],
//!   multiSelect, allowCustom?, askedAt } }
//! - `state.views`     = { sessionId: { id, title, view, askedAt } }
//! - 回答は `answer-question` {sessionId, questionId, answer:{selected:[label], custom?}} と
//!   `view-reply` {sessionId, viewId, action:<component id>, values}
//!
//! `view-reply` の values は本体 client（client.js の WidgetView）と同じ形にする:
//! - options:  {selected:[label]}
//! - confirm:  {confirmed:bool}
//! - submit:   {}
//! - form:     {fields:{id:text}} / キャンセルは {canceled:true}
//! - 入力（slider/number/choice/toggle）があれば、どの action でも {inputs:{id:value}} を足す。

use serde_json::{json, Value};
use std::collections::BTreeMap;

pub type InputValues = BTreeMap<String, Value>;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionItem {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionCard {
    pub session_id: String,
    pub id: String,
    pub bot: String,
    pub question: String,
    pub detail: Option<String>,
    pub options: Vec<OptionItem>,
    pub multi_select: bool,
    pub allow_custom: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardAction {
    pub label: String,
    /// ホストに送る `action`（コンポーネントの id）。
    pub action: String,
    /// action 自身の値（inputs を足す前）。
    pub values: Value,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceOption {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InputSpec {
    Slider {
        id: String,
        label: String,
        min: f64,
        max: f64,
        step: Option<f64>,
        value: f64,
        unit: Option<String>,
    },
    Number {
        id: String,
        label: String,
        min: Option<f64>,
        max: Option<f64>,
        step: Option<f64>,
        value: f64,
        unit: Option<String>,
    },
    Choice {
        id: String,
        label: String,
        options: Vec<ChoiceOption>,
        value: String,
    },
    Toggle {
        id: String,
        label: String,
        value: bool,
    },
}

impl InputSpec {
    pub fn id(&self) -> &str {
        match self {
            InputSpec::Slider { id, .. }
            | InputSpec::Number { id, .. }
            | InputSpec::Choice { id, .. }
            | InputSpec::Toggle { id, .. } => id,
        }
    }

    /// 入力の初期値（本体 client の inputDefault と同じ規則）。
    pub fn default_value(&self) -> Value {
        match self {
            InputSpec::Slider { value, .. } | InputSpec::Number { value, .. } => json!(value),
            InputSpec::Choice { value, .. } => json!(value),
            InputSpec::Toggle { value, .. } => json!(value),
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormField {
    pub id: String,
    pub label: String,
    pub placeholder: Option<String>,
    pub value: String,
    pub multiline: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormSpec {
    /// フォームのコンポーネント id（`action` に載せる）。
    pub action: String,
    pub submit_label: String,
    pub cancel_label: String,
    pub fields: Vec<FormField>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewCard {
    pub session_id: String,
    pub id: String,
    pub bot: String,
    pub title: String,
    pub notes: Vec<String>,
    pub actions: Vec<CardAction>,
    pub inputs: Vec<InputSpec>,
    pub form: Option<FormSpec>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cards {
    pub questions: Vec<QuestionCard>,
    pub views: Vec<ViewCard>,
}

impl Cards {
    pub fn is_empty(&self) -> bool {
        self.questions.is_empty() && self.views.is_empty()
    }

    pub fn len(&self) -> usize {
        self.questions.len() + self.views.len()
    }
}

/// `state` の値から回答待ちカードを集める。並びは発生順。
pub fn parse(state: &Value) -> Cards {
    let bot_of = |session_id: &str| -> String {
        state
            .get("bots")
            .and_then(Value::as_array)
            .and_then(|bots| {
                bots.iter()
                    .find(|bot| bot.get("sessionId").and_then(Value::as_str) == Some(session_id))
            })
            .and_then(|bot| bot.get("name").and_then(Value::as_str))
            .unwrap_or("Bot")
            .to_string()
    };

    let mut cards = Cards::default();
    if let Some(map) = state.get("questions").and_then(Value::as_object) {
        let mut items: Vec<(&String, &Value)> = map.iter().collect();
        items.sort_by_key(|(_, card)| card.get("askedAt").and_then(Value::as_i64).unwrap_or(0));
        for (session_id, card) in items {
            let Some(id) = card.get("id").and_then(Value::as_str) else {
                continue;
            };
            let options = card
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|option| {
                            let label = option.get("label").and_then(Value::as_str)?;
                            Some(OptionItem {
                                label: label.to_string(),
                                description: option
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .map(str::to_string),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            cards.questions.push(QuestionCard {
                session_id: session_id.clone(),
                id: id.to_string(),
                bot: bot_of(session_id),
                question: card
                    .get("question")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                detail: card
                    .get("detail")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                options,
                multi_select: card.get("multiSelect").and_then(Value::as_bool) == Some(true),
                allow_custom: card.get("allowCustom").and_then(Value::as_bool) == Some(true),
            });
        }
    }

    if let Some(map) = state.get("views").and_then(Value::as_object) {
        let mut items: Vec<(&String, &Value)> = map.iter().collect();
        items.sort_by_key(|(_, card)| card.get("askedAt").and_then(Value::as_i64).unwrap_or(0));
        for (session_id, card) in items {
            let Some(id) = card.get("id").and_then(Value::as_str) else {
                continue;
            };
            let mut parsed = ViewCard {
                session_id: session_id.clone(),
                id: id.to_string(),
                bot: bot_of(session_id),
                title: card
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("カード")
                    .to_string(),
                notes: Vec::new(),
                actions: Vec::new(),
                inputs: Vec::new(),
                form: None,
            };
            if let Some(view) = card.get("view") {
                walk(view, &mut parsed);
            }
            cards.views.push(parsed);
        }
    }
    cards
}

fn walk(node: &Value, card: &mut ViewCard) {
    let Some(kind) = node.get("type").and_then(Value::as_str) else {
        return;
    };
    match kind {
        "stack" | "row" => {
            if let Some(children) = node.get("children").and_then(Value::as_array) {
                for child in children {
                    walk(child, card);
                }
            }
        }
        "text" | "callout" => {
            if let Some(text) = node.get("text").and_then(Value::as_str) {
                if !text.trim().is_empty() {
                    card.notes.push(text.trim().to_string());
                }
            }
        }
        "metric" => {
            let label = node.get("label").and_then(Value::as_str).unwrap_or("");
            let value = scalar_text(node.get("value").unwrap_or(&Value::Null));
            card.notes.push(format!("{label}: {value}"));
        }
        "progress" => {
            let label = node.get("label").and_then(Value::as_str).unwrap_or("progress");
            let percent = node.get("percent").and_then(Value::as_f64);
            card.notes.push(match percent {
                Some(percent) => format!("{label}: {percent:.0}%"),
                None => label.to_string(),
            });
        }
        "table" => {
            let rows = node
                .get("rows")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or(0);
            card.notes.push(format!("表（{rows} 行）"));
        }
        "chart" => {
            let caption = node
                .get("caption")
                .and_then(Value::as_str)
                .unwrap_or("グラフ");
            card.notes.push(caption.to_string());
        }
        "sources" => {
            if let Some(items) = node.get("items").and_then(Value::as_array) {
                for item in items {
                    if let Some(label) = item.get("label").and_then(Value::as_str) {
                        card.notes.push(label.to_string());
                    }
                }
            }
        }
        "html" => {
            if let Some(summary) = node.get("summary").and_then(Value::as_str) {
                card.notes.push(summary.to_string());
            }
        }
        "options" => {
            if let Some(id) = node.get("id").and_then(Value::as_str) {
                if let Some(options) = node.get("options").and_then(Value::as_array) {
                    for option in options {
                        let Some(label) = option.get("label").and_then(Value::as_str) else {
                            continue;
                        };
                        card.actions.push(CardAction {
                            label: label.to_string(),
                            action: id.to_string(),
                            values: json!({ "selected": [label] }),
                        });
                    }
                }
            }
        }
        "confirm" => {
            if let Some(id) = node.get("id").and_then(Value::as_str) {
                let yes = node
                    .get("confirmLabel")
                    .and_then(Value::as_str)
                    .unwrap_or("はい");
                let no = node
                    .get("cancelLabel")
                    .and_then(Value::as_str)
                    .unwrap_or("いいえ");
                card.actions.push(CardAction {
                    label: yes.to_string(),
                    action: id.to_string(),
                    values: json!({ "confirmed": true }),
                });
                card.actions.push(CardAction {
                    label: no.to_string(),
                    action: id.to_string(),
                    values: json!({ "confirmed": false }),
                });
            }
        }
        "submit" => {
            if let Some(id) = node.get("id").and_then(Value::as_str) {
                let label = node.get("label").and_then(Value::as_str).unwrap_or("送信");
                card.actions.push(CardAction {
                    label: label.to_string(),
                    action: id.to_string(),
                    values: json!({}),
                });
            }
        }
        "form" => {
            if let Some(id) = node.get("id").and_then(Value::as_str) {
                let fields = node
                    .get("fields")
                    .and_then(Value::as_array)
                    .map(|fields| {
                        fields
                            .iter()
                            .filter_map(|field| {
                                let field_id = field.get("id").and_then(Value::as_str)?;
                                Some(FormField {
                                    id: field_id.to_string(),
                                    label: field
                                        .get("label")
                                        .and_then(Value::as_str)
                                        .filter(|label| !label.is_empty())
                                        .unwrap_or(field_id)
                                        .to_string(),
                                    placeholder: field
                                        .get("placeholder")
                                        .and_then(Value::as_str)
                                        .map(str::to_string),
                                    value: field
                                        .get("value")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string(),
                                    multiline: field.get("multiline").and_then(Value::as_bool)
                                        == Some(true),
                                    read_only: field.get("readOnly").and_then(Value::as_bool)
                                        == Some(true),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                card.form = Some(FormSpec {
                    action: id.to_string(),
                    submit_label: node
                        .get("submitLabel")
                        .and_then(Value::as_str)
                        .unwrap_or("送信")
                        .to_string(),
                    cancel_label: node
                        .get("cancelLabel")
                        .and_then(Value::as_str)
                        .unwrap_or("キャンセル")
                        .to_string(),
                    fields,
                });
            }
        }
        "slider" | "number" => {
            if let Some(spec) = number_input(kind, node) {
                card.inputs.push(spec);
            }
        }
        "choice" => {
            if let Some(id) = node.get("id").and_then(Value::as_str) {
                let options: Vec<ChoiceOption> = node
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|options| {
                        options
                            .iter()
                            .filter_map(|option| {
                                let label = option
                                    .get("label")
                                    .and_then(Value::as_str)
                                    .or_else(|| option.get("value").and_then(Value::as_str))?;
                                Some(ChoiceOption {
                                    label: label.to_string(),
                                    value: option
                                        .get("value")
                                        .and_then(Value::as_str)
                                        .unwrap_or(label)
                                        .to_string(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let value = node
                    .get("value")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| options.first().map(|option| option.value.clone()))
                    .unwrap_or_default();
                card.inputs.push(InputSpec::Choice {
                    id: id.to_string(),
                    label: node
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string(),
                    options,
                    value,
                });
            }
        }
        "toggle" => {
            if let Some(id) = node.get("id").and_then(Value::as_str) {
                card.inputs.push(InputSpec::Toggle {
                    id: id.to_string(),
                    label: node
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string(),
                    value: node.get("value").and_then(Value::as_bool) == Some(true),
                });
            }
        }
        _ => {}
    }
}

fn number_input(kind: &str, node: &Value) -> Option<InputSpec> {
    let id = node.get("id").and_then(Value::as_str)?.to_string();
    let label = node
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or(&id)
        .to_string();
    let min = node.get("min").and_then(Value::as_f64);
    let max = node.get("max").and_then(Value::as_f64);
    let step = node.get("step").and_then(Value::as_f64);
    let unit = node.get("unit").and_then(Value::as_str).map(str::to_string);
    let value = node
        .get("value")
        .and_then(Value::as_f64)
        .or(min)
        .unwrap_or(0.0);
    Some(if kind == "slider" {
        InputSpec::Slider {
            id,
            label,
            min: min.unwrap_or(0.0),
            max: max.unwrap_or(100.0),
            step,
            value,
            unit,
        }
    } else {
        InputSpec::Number {
            id,
            label,
            min,
            max,
            step,
            value,
            unit,
        }
    })
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Object(map) if map.contains_key("=") => "（計算値）".to_string(),
        _ => "-".to_string(),
    }
}

/// `inputs` を values に足す（本体 client の `submit(action, extra)` と同じ）。
fn with_inputs(mut values: Value, inputs: &InputValues) -> Value {
    if !inputs.is_empty() {
        values["inputs"] = json!(inputs);
    }
    values
}

/// options / confirm / submit の送信値。
pub fn build_action_values(action: &CardAction, inputs: &InputValues) -> Value {
    with_inputs(action.values.clone(), inputs)
}

/// form の送信値。
pub fn build_form_values(
    form: &FormSpec,
    fields: &BTreeMap<String, String>,
    inputs: &InputValues,
) -> Value {
    let mut sent = serde_json::Map::new();
    for field in &form.fields {
        let value = if field.read_only {
            field.value.clone()
        } else {
            fields.get(&field.id).cloned().unwrap_or_default()
        };
        sent.insert(field.id.clone(), Value::String(value));
    }
    with_inputs(json!({ "fields": sent }), inputs)
}

/// form のキャンセル値。
pub fn build_form_cancel(inputs: &InputValues) -> Value {
    with_inputs(json!({ "canceled": true }), inputs)
}

/// `answer-question` に載せる answer（multiSelect は selected に複数、allowCustom は custom）。
pub fn question_answer(selected: &[String], custom: &str) -> Value {
    let mut answer = json!({ "selected": selected });
    let custom = custom.trim();
    if !custom.is_empty() {
        answer["custom"] = Value::String(custom.to_string());
    }
    answer
}

/// 表示用の短いラベル（1 行に収める）。
#[allow(dead_code)] // 第 4 段の一覧表示で使う
pub fn one_line(text: &str, max_chars: usize) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string();
    if line.chars().count() <= max_chars {
        return line;
    }
    let mut out: String = line.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state() -> Value {
        json!({
            "bots": [
                { "id": "bot-main", "name": "総指揮", "sessionId": "sess-main" },
                { "id": "bot-pilot", "name": "pilot", "sessionId": "sess-pilot" }
            ],
            "questions": {
                "sess-main": {
                    "id": "q-1",
                    "question": "どの方式で進めますか？",
                    "detail": "あとから変更できます",
                    "options": [
                        { "label": "A案", "description": "速い" },
                        { "label": "B案" }
                    ],
                    "multiSelect": true,
                    "allowCustom": true,
                    "askedAt": 100
                }
            },
            "views": {
                "sess-pilot": {
                    "id": "v-1",
                    "title": "デプロイ確認",
                    "askedAt": 200,
                    "view": {
                        "type": "stack",
                        "children": [
                            { "type": "text", "text": "本番に反映してよいですか？" },
                            { "type": "confirm", "id": "confirm-deploy", "confirmLabel": "反映する", "cancelLabel": "やめる" }
                        ]
                    }
                }
            }
        })
    }

    #[test]
    fn parses_questions_and_views() {
        let cards = parse(&sample_state());
        assert_eq!(cards.len(), 2);
        let question = &cards.questions[0];
        assert_eq!(question.bot, "総指揮");
        assert!(question.multi_select);
        assert!(question.allow_custom);
        assert_eq!(question.options.len(), 2);

        let view = &cards.views[0];
        assert_eq!(view.bot, "pilot");
        assert_eq!(view.notes, vec!["本番に反映してよいですか？".to_string()]);
        assert_eq!(view.actions[0].values, json!({ "confirmed": true }));
        assert!(view.form.is_none());
        assert!(view.inputs.is_empty());
    }

    #[test]
    fn options_and_submit_become_actions() {
        let state = json!({
            "bots": [{ "id": "b", "name": "総指揮", "sessionId": "s" }],
            "views": {
                "s": {
                    "id": "v", "title": "選択", "askedAt": 1,
                    "view": { "type": "stack", "children": [
                        { "type": "options", "id": "o1", "multi": true, "options": [
                            { "label": "赤" }, { "label": "青" }
                        ]},
                        { "type": "submit", "id": "s1", "label": "決定" }
                    ]}
                }
            }
        });
        let cards = parse(&state);
        let actions = &cards.views[0].actions;
        assert_eq!(actions.len(), 3);
        assert_eq!(actions[0].values, json!({ "selected": ["赤"] }));
        assert_eq!(actions[2].action, "s1");
        assert_eq!(actions[2].label, "決定");
    }

    #[test]
    fn parses_form_and_inputs() {
        let state = json!({
            "bots": [{ "id": "b", "name": "総指揮", "sessionId": "s" }],
            "views": {
                "s": {
                    "id": "v", "title": "入力", "askedAt": 1,
                    "view": { "type": "stack", "children": [
                        { "type": "slider", "id": "ratio", "label": "比率", "min": 0, "max": 10, "value": 3 },
                        { "type": "number", "id": "count", "label": "件数", "min": 1, "max": 9 },
                        { "type": "choice", "id": "mode", "label": "方式", "options": [
                            { "label": "速い", "value": "fast" }, { "label": "丁寧", "value": "slow" }
                        ]},
                        { "type": "toggle", "id": "dry", "label": "dry-run" },
                        { "type": "form", "id": "f1", "submitLabel": "送る", "cancelLabel": "戻る", "fields": [
                            { "id": "name", "label": "名前", "placeholder": "例: api", "value": "api" },
                            { "id": "memo", "label": "メモ", "multiline": true },
                            { "id": "fixed", "label": "固定", "value": "x", "readOnly": true }
                        ]},
                        { "type": "submit", "id": "s1", "label": "実行" }
                    ]}
                }
            }
        });
        let cards = parse(&state);
        let view = &cards.views[0];

        assert_eq!(view.inputs.len(), 4);
        assert_eq!(view.inputs[0].id(), "ratio");
        assert_eq!(view.inputs[0].default_value(), json!(3.0));
        // number の既定は min。
        assert_eq!(view.inputs[1].default_value(), json!(1.0));
        // choice の既定は先頭の value。
        assert_eq!(view.inputs[2].default_value(), json!("fast"));
        assert_eq!(view.inputs[3].default_value(), json!(false));

        let form = view.form.as_ref().expect("form");
        assert_eq!(form.action, "f1");
        assert_eq!(form.submit_label, "送る");
        assert_eq!(form.cancel_label, "戻る");
        assert_eq!(form.fields.len(), 3);
        assert_eq!(form.fields[0].placeholder.as_deref(), Some("例: api"));
        assert_eq!(form.fields[1].multiline, true);
        assert_eq!(form.fields[2].read_only, true);

        assert_eq!(view.actions.len(), 1);
        assert_eq!(view.actions[0].label, "実行");
    }

    #[test]
    fn payloads_match_the_client() {
        // 入力の現在値（GUI が編集した想定）。
        let mut inputs = InputValues::new();
        inputs.insert("ratio".into(), json!(7.0));
        inputs.insert("mode".into(), json!("slow"));
        inputs.insert("dry".into(), json!(true));

        // options / confirm / submit: 自身の値 + inputs
        let cards = parse(&sample_state());
        let confirm = &cards.views[0].actions[0];
        assert_eq!(
            build_action_values(confirm, &inputs),
            json!({ "confirmed": true, "inputs": { "dry": true, "mode": "slow", "ratio": 7.0 } })
        );

        // form: {fields} + inputs
        let state = json!({
            "bots": [],
            "views": { "s": { "id": "v", "title": "f", "askedAt": 1,
                "view": { "type": "form", "id": "f1", "fields": [
                    { "id": "name", "label": "名前", "value": "api" },
                    { "id": "memo", "label": "メモ" },
                    { "id": "fixed", "label": "固定", "value": "x", "readOnly": true }
                ]}
            }}
        });
        let cards = parse(&state);
        let form = cards.views[0].form.as_ref().unwrap();
        let mut fields = BTreeMap::new();
        fields.insert("name".to_string(), "web".to_string());
        fields.insert("memo".to_string(), "備考".to_string());
        assert_eq!(
            build_form_values(form, &fields, &InputValues::new()),
            json!({ "fields": { "name": "web", "memo": "備考", "fixed": "x" } })
        );
        // 入力があれば inputs も付く。
        assert_eq!(
            build_form_values(form, &fields, &inputs),
            json!({ "fields": { "name": "web", "memo": "備考", "fixed": "x" },
                    "inputs": { "dry": true, "mode": "slow", "ratio": 7.0 } })
        );
        // キャンセル。
        assert_eq!(
            build_form_cancel(&InputValues::new()),
            json!({ "canceled": true })
        );
    }

    #[test]
    fn multiselect_question_payload() {
        assert_eq!(
            question_answer(&["A案".to_string(), "B案".to_string()], ""),
            json!({ "selected": ["A案", "B案"] })
        );
        assert_eq!(
            question_answer(&["A案".to_string()], "  その他  "),
            json!({ "selected": ["A案"], "custom": "その他" })
        );
        assert_eq!(
            question_answer(&[], "自由記述"),
            json!({ "selected": [], "custom": "自由記述" })
        );
    }

    #[test]
    fn one_line_shortens() {
        assert_eq!(one_line("hello\nworld", 10), "hello");
        assert_eq!(one_line("abcdefghij", 5), "abcd…");
    }
}
