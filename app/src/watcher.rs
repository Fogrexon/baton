//! 常駐監視。
//!
//! - 回答待ちカード（質問・show_view）と Bot 一覧は **`watch_bot` の設定に関係なく常に** 定期取得する。
//!   カードは「起動後にホストが出したもの」も出る必要があるので、ここが唯一の更新経路になる。
//! - `watch_bot` は **着信通知（トースト）の対象を絞るためだけ** に使う。未設定なら通知しない。
//!
//! 接続は worker の `Session` と共有する（リレーは同じ端末 ID の 2 本目で 1 本目を切るため）。
//! `state` と `chat` を定期的に読み、差分だけ通知する。

use crate::bot::BotClient;
use crate::cards::{self, Cards};
use crate::config;
use crate::lang;
use crate::worker::{Event, Session};
use serde_json::Value;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_secs(10);
const RECONNECT_DELAY: Duration = Duration::from_secs(15);

/// 1 周回で何を取るか。カード（`state`）は `watch_bot` に関係なく常に取る。
#[derive(Debug, Clone, PartialEq, Eq)]
struct PollPlan {
    /// 回答待ちカードと Bot 一覧（`state`）。常に true。
    fetch_cards: bool,
    /// 着信通知の対象。未設定なら通知しない（取得もしない）。
    notify_bot: Option<String>,
}

fn poll_plan(watch_bot: Option<String>) -> PollPlan {
    PollPlan {
        fetch_cards: true,
        notify_bot: watch_bot,
    }
}

pub async fn watch_loop(session: Arc<Session>, tx: Sender<Event>) {
    loop {
        if config::load().ok().and_then(|config| config.host).is_none() {
            let _ = tx.send(Event::WatchStatus(lang::t("watch.unpaired").into()));
            tokio::time::sleep(RECONNECT_DELAY).await;
            continue;
        }
        let Some(client) = session.get(&tx, true).await else {
            let _ = tx.send(Event::WatchStatus(lang::t("watch.connecting").into()));
            tokio::time::sleep(RECONNECT_DELAY).await;
            continue;
        };
        let _ = watch_once(&client, &tx).await;
        let _ = tx.send(Event::WatchStatus(lang::t("watch.reconnect").into()));
        session.reset().await;
        tokio::time::sleep(RECONNECT_DELAY).await;
    }
}

/// 通知の基準（前回見たときの、監視対象 Bot の chat 件数）。
struct Baseline {
    bot: String,
    items: usize,
}

enum Status {
    Unset,
    Waiting(String),
    NotFound(String),
}

impl Status {
    fn text(&self) -> String {
        match self {
            Status::Unset => lang::t("watch.unset").into(),
            Status::Waiting(bot) => lang::tf("watch.waiting", &[bot]),
            Status::NotFound(bot) => lang::tf("watch.not_found", &[bot]),
        }
    }
}

async fn watch_once(client: &BotClient, tx: &Sender<Event>) -> anyhow::Result<()> {
    let state = client.state().await?;
    let mut last_cards = Some(card_signature(&cards::parse(&state)));
    let mut last_bots = Some(bots_signature(&state));
    // 最初の 1 回は基準を作るだけで通知しない（過去分を掘り返さない）。
    let _ = tx.send(Event::Cards(cards::parse(&state)));
    let _ = tx.send(Event::Bots(
        BotClient::bots(&state)
            .iter()
            .map(|bot| bot.name.clone())
            .collect(),
    ));

    let mut baseline: Option<Baseline> = None;
    let mut last_plan = Some(poll_plan(
        config::load().ok().and_then(|config| config.watch_bot),
    ));
    let mut last_status = String::new();
    // 監視の状態は起動直後に出す（最初の周回を待たない）。
    if let Some(plan) = last_plan.clone() {
        emit_status(&mut last_status, &status_for(&plan, &state), tx);
    }

    loop {
        tokio::time::sleep(POLL_INTERVAL).await;
        let state = client.state().await?;
        // 設定は毎周回読み直す（設定画面で監視 Bot を変えたら再起動なしで追従する）。
        let plan = poll_plan(config::load().ok().and_then(|config| config.watch_bot));
        if plan.fetch_cards {
            // カードと Bot 一覧は watch_bot に関係なく毎周回取得し、変わったときだけ流す。
            let cards = cards::parse(&state);
            let signature = card_signature(&cards);
            if last_cards.as_deref() != Some(signature.as_str()) {
                last_cards = Some(signature);
                let _ = tx.send(Event::Cards(cards));
            }
            let signature = bots_signature(&state);
            if last_bots.as_deref() != Some(signature.as_str()) {
                last_bots = Some(signature);
                let _ = tx.send(Event::Bots(
                    BotClient::bots(&state)
                        .iter()
                        .map(|bot| bot.name.clone())
                        .collect(),
                ));
            }
        }

        if last_plan.as_ref() != Some(&plan) {
            // 対象が変わったら基準を取り直す（切替直後に過去分を通知しない）。
            baseline = None;
            last_plan = Some(plan.clone());
        }
        let status = status_for(&plan, &state);
        emit_status(&mut last_status, &status, tx);
        if !matches!(status, Status::Waiting(_)) {
            baseline = None;
            continue;
        }
        let Some(name) = plan.notify_bot.clone() else {
            continue;
        };
        let bots = BotClient::bots(&state);
        let Some(bot) = BotClient::find_bot(&bots, &name) else {
            continue;
        };

        // chat の失敗は接続断とは限らないので、通知だけ諦めて次周回に回す
        // （接続そのものは毎周回の state 取得で判定する）。
        let page = match client.chat(&bot.id, None).await {
            Ok(page) => page,
            Err(_) => {
                baseline = None;
                continue;
            }
        };
        let items = page
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        match baseline.as_mut() {
            Some(known) if known.bot == bot.name => {
                if items.len() < known.items {
                    known.items = items.len();
                }
                if items.len() > known.items {
                    for text in incoming_texts(&items[known.items..]) {
                        let _ = tx.send(Event::Incoming {
                            bot: bot.name.clone(),
                            text,
                        });
                    }
                    known.items = items.len();
                }
            }
            _ => {
                baseline = Some(Baseline {
                    bot: bot.name.clone(),
                    items: items.len(),
                });
            }
        }
    }
}

/// いまの設定と state から、画面に出す監視の状態を決める。
fn status_for(plan: &PollPlan, state: &Value) -> Status {
    match &plan.notify_bot {
        None => Status::Unset,
        Some(name) => match BotClient::find_bot(&BotClient::bots(state), name) {
            Some(bot) => Status::Waiting(bot.name.clone()),
            None => Status::NotFound(name.clone()),
        },
    }
}

/// 状態行（監視の状態）は変わったときだけ流す。
fn emit_status(last: &mut String, status: &Status, tx: &Sender<Event>) {
    let text = status.text();
    if *last != text {
        *last = text.clone();
        let _ = tx.send(Event::WatchStatus(text));
    }
}

/// 新着のうち、Bot の発言で中身のあるものだけを通知用に切り出す。
fn incoming_texts(items: &[Value]) -> Vec<String> {
    let mut texts = Vec::new();
    for item in items {
        if item.get("kind").and_then(Value::as_str) != Some("bot") {
            continue;
        }
        let Some(text) = item.get("text").and_then(Value::as_str) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        texts.push(text.to_string());
    }
    texts
}

/// カードの集合が変わったかだけを見るための署名。
fn card_signature(cards: &Cards) -> String {
    let mut parts: Vec<String> = Vec::new();
    for question in &cards.questions {
        parts.push(format!("q:{}:{}", question.session_id, question.id));
    }
    for view in &cards.views {
        parts.push(format!("v:{}:{}", view.session_id, view.id));
    }
    parts.join("|")
}

/// Bot 一覧が変わったかだけを見るための署名。
fn bots_signature(state: &Value) -> String {
    BotClient::bots(state)
        .iter()
        .map(|bot| bot.name.clone())
        .collect::<Vec<_>>()
        .join("|")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cards_are_polled_even_when_no_watch_bot_is_set() {
        // 通知対象が未設定でも、カード（state）の取得は止めない。
        // ここが false になると「起動後にホストが出した回答待ちカードが永久に出ない」退行になる。
        assert!(poll_plan(None).fetch_cards);
        assert!(poll_plan(Some("総指揮".into())).fetch_cards);
    }

    #[test]
    fn notifications_still_follow_the_watch_bot() {
        assert_eq!(poll_plan(None).notify_bot, None);
        assert_eq!(
            poll_plan(Some("総指揮".into())).notify_bot.as_deref(),
            Some("総指揮")
        );
    }

    #[test]
    fn incoming_texts_only_picks_bot_messages_with_body() {
        let items = vec![
            json!({"kind": "user", "text": "こちらから"}),
            json!({"kind": "bot", "text": "返事です"}),
            json!({"kind": "bot", "text": "   "}),
            json!({"kind": "bot"}),
        ];
        assert_eq!(incoming_texts(&items), vec!["返事です".to_string()]);
    }
}
