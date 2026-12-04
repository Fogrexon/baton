//! Bot からの質問カード（ask_user）と show_view のカードを、`state` の JSON から読む。
//!
//! ホスト側の形は channel.js / tools.js:
//! - `state.questions` = { sessionId: { id, question, detail?, options:[{label,description?}],
//!   multiSelect, allowCustom?, askedAt } }
//! - `state.views`     = { sessionId: { id, title, view, askedAt } }
//! - 回答は `answer-question` {sessionId, questionId, answer:{selected:[label], custom?}} と
//!   `view-reply` {sessionId, viewId, action:<component id>, values}

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct OptionItem {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, PartialEq)]
pub struct CardAction {
    pub label: String,
    /// ホストに送る `action`（コンポーネントの id）。
    pub action: String,
    pub values: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewCard {
    pub session_id: String,
    pub id: String,
    pub bot: String,
    pub title: String,
    pub notes: Vec<String>,
    pub actions: Vec<CardAction>,
    /// フォームなど 0.3.0 では答えられないカード。
    pub unsupported: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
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

/// `state` の値から回答待ちカードを集める。並びは Bot 名 → 発生順。
pub fn parse(state: &Value) -> Cards {
    let bot_of = |session_id: &str| -> String {
        state
            .get("bots")
            .and_then(Value::as_array)
            .and_then(|bots| {
                bots.iter().find(|bot| {
                    bot.get("sessionId").and_then(Value::as_str) == Some(session_id)
                })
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
            let question = card
                .get("question")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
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
                question,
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
            let title = card
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("カード")
                .to_string();
            let mut notes = Vec::new();
            let mut actions = Vec::new();
            let mut unsupported = false;
            if let Some(view) = card.get("view") {
                walk(view, &mut notes, &mut actions, &mut unsupported);
            }
            cards.views.push(ViewCard {
                session_id: session_id.clone(),
                id: id.to_string(),
                bot: bot_of(session_id),
                title,
                notes,
                actions,
                unsupported,
            });
        }
    }
    cards
}

fn walk(node: &Value, notes: &mut Vec<String>, actions: &mut Vec<CardAction>, unsupported: &mut bool) {
    let Some(kind) = node.get("type").and_then(Value::as_str) else {
        return;
    };
    match kind {
        "stack" | "row" => {
            if let Some(children) = node.get("children").and_then(Value::as_array) {
                for child in children {
                    walk(child, notes, actions, unsupported);
                }
            }
        }
        "text" | "callout" => {
            if let Some(text) = node.get("text").and_then(Value::as_str) {
                if !text.trim().is_empty() {
                    notes.push(text.trim().to_string());
                }
            }
        }
        "metric" => {
            let label = node.get("label").and_then(Value::as_str).unwrap_or("");
            let value = scalar_text(node.get("value").unwrap_or(&Value::Null));
            notes.push(format!("{label}: {value}"));
        }
        "progress" => {
            let label = node.get("label").and_then(Value::as_str).unwrap_or("progress");
            let percent = node.get("percent").and_then(Value::as_f64);
            notes.push(match percent {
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
            notes.push(format!("表（{rows} 行）"));
        }
        "chart" => {
            let caption = node
                .get("caption")
                .and_then(Value::as_str)
                .unwrap_or("グラフ");
            notes.push(caption.to_string());
        }
        "sources" => {
            if let Some(items) = node.get("items").and_then(Value::as_array) {
                for item in items {
                    if let Some(label) = item.get("label").and_then(Value::as_str) {
                        notes.push(label.to_string());
                    }
                }
            }
        }
        "html" => {
            if let Some(summary) = node.get("summary").and_then(Value::as_str) {
                notes.push(summary.to_string());
            }
        }
        "options" => {
            if let Some(id) = node.get("id").and_then(Value::as_str) {
                if let Some(options) = node.get("options").and_then(Value::as_array) {
                    for option in options {
                        let Some(label) = option.get("label").and_then(Value::as_str) else {
                            continue;
                        };
                        actions.push(CardAction {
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
                actions.push(CardAction {
                    label: yes.to_string(),
                    action: id.to_string(),
                    values: json!({ "confirmed": true }),
                });
                actions.push(CardAction {
                    label: no.to_string(),
                    action: id.to_string(),
                    values: json!({ "confirmed": false }),
                });
            }
        }
        "submit" => {
            if let Some(id) = node.get("id").and_then(Value::as_str) {
                let label = node.get("label").and_then(Value::as_str).unwrap_or("送信");
                actions.push(CardAction {
                    label: label.to_string(),
                    action: id.to_string(),
                    values: json!({}),
                });
            }
        }
        "form" => {
            *unsupported = true;
            notes.push("フォーム形式のカードは未対応です（PC の DS Bot で回答してください）".to_string());
        }
        // 入力（slider/number/choice/toggle）はホストの既定値で送るので、ここでは何もしない。
        _ => {}
    }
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

/// `answer-question` に載せる answer。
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
                    "multiSelect": false,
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
                            { "type": "metric", "label": "対象", "value": "api" },
                            { "type": "confirm", "id": "c1", "confirmLabel": "反映する", "cancelLabel": "やめる" }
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
        assert_eq!(question.session_id, "sess-main");
        assert_eq!(question.id, "q-1");
        assert_eq!(question.options.len(), 2);
        assert_eq!(question.options[0].label, "A案");
        assert_eq!(question.options[0].description.as_deref(), Some("速い"));
        assert!(question.allow_custom);

        let view = &cards.views[0];
        assert_eq!(view.bot, "pilot");
        assert_eq!(view.title, "デプロイ確認");
        assert_eq!(
            view.notes,
            vec!["本番に反映してよいですか？".to_string(), "対象: api".to_string()]
        );
        assert_eq!(view.actions.len(), 2);
        assert_eq!(view.actions[0].label, "反映する");
        assert_eq!(view.actions[0].action, "c1");
        assert_eq!(view.actions[0].values, json!({ "confirmed": true }));
        assert_eq!(view.actions[1].values, json!({ "confirmed": false }));
        assert!(!view.unsupported);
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
        assert_eq!(actions[1].values, json!({ "selected": ["青"] }));
        assert_eq!(actions[2].action, "s1");
        assert_eq!(actions[2].label, "決定");
        assert_eq!(actions[2].values, json!({}));
    }

    #[test]
    fn form_is_marked_unsupported() {
        let state = json!({
            "bots": [],
            "views": { "s": { "id": "v", "title": "フォーム", "askedAt": 1,
                "view": { "type": "form", "id": "f", "fields": [{ "id": "a", "label": "A" }] } } }
        });
        let cards = parse(&state);
        assert!(cards.views[0].unsupported);
        assert!(cards.views[0].actions.is_empty());
    }

    #[test]
    fn question_answer_payload() {
        assert_eq!(
            question_answer(&["A案".to_string()], ""),
            json!({ "selected": ["A案"] })
        );
        assert_eq!(
            question_answer(&[], "  その他  "),
            json!({ "selected": [], "custom": "その他" })
        );
    }

    #[test]
    fn one_line_shortens() {
        assert_eq!(one_line("hello\nworld", 10), "hello");
        assert_eq!(one_line("abcdefghij", 5), "abcd…");
    }
}
