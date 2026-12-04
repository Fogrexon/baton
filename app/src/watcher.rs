//! 常駐監視: 指定 Bot の新着発言と、回答待ちカード（質問・show_view）を拾って GUI に流す。
//!
//! 接続は worker の `Session` と共有する（リレーは同じ端末 ID の 2 本目で 1 本目を切るため）。
//! `state` と `chat` を定期的に読み、差分だけ通知する。

use crate::bot::{self, BotClient};
use crate::cards::{self, Cards};
use crate::config;
use crate::launcher::DEFAULT_BOT;
use crate::worker::{Event, Session};
use serde_json::Value;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_secs(10);
const RECONNECT_DELAY: Duration = Duration::from_secs(15);

pub async fn watch_loop(session: Arc<Session>, tx: Sender<Event>) {
    loop {
        if config::load().ok().and_then(|config| config.host).is_none() {
            let _ = tx.send(Event::WatchStatus("監視: 未ペアリング".into()));
            tokio::time::sleep(RECONNECT_DELAY).await;
            continue;
        }
        let Some(client) = session.get(&tx, true).await else {
            let _ = tx.send(Event::WatchStatus("監視: 接続待ち".into()));
            tokio::time::sleep(RECONNECT_DELAY).await;
            continue;
        };
        let watch_bot = config::load()
            .ok()
            .and_then(|config| config.watch_bot)
            .unwrap_or_else(|| DEFAULT_BOT.to_string());
        let _ = tx.send(Event::WatchStatus(format!(
            "監視: {watch_bot} の新着を待っています"
        )));
        let _ = watch_once(&client, &watch_bot, &tx).await;
        let _ = tx.send(Event::WatchStatus(
            "監視: 接続が切れたので張り直します".into(),
        ));
        session.reset().await;
        tokio::time::sleep(RECONNECT_DELAY).await;
    }
}

async fn watch_once(client: &BotClient, watch_bot: &str, tx: &Sender<Event>) -> anyhow::Result<()> {
    // 最初の 1 回は基準を作るだけで通知しない（過去分を掘り返さない）。
    let state = client.state().await?;
    let cards = cards::parse(&state);
    let mut known_cards = card_signature(&cards);
    let _ = tx.send(Event::Cards(cards));
    let bots = BotClient::bots(&state);
    let Some(bot) = BotClient::find_bot(&bots, watch_bot) else {
        let _ = tx.send(Event::WatchStatus(format!(
            "監視: {watch_bot} が見つかりません"
        )));
        return Ok(());
    };
    let mut baseline = match client.chat(&bot.id, None).await {
        Ok(page) => bot::item_count(&page),
        Err(_) => 0,
    };

    loop {
        tokio::time::sleep(POLL_INTERVAL).await;
        let state = client.state().await?;
        let cards = cards::parse(&state);
        let signature = card_signature(&cards);
        if signature != known_cards {
            known_cards = signature;
            let _ = tx.send(Event::Cards(cards));
        }

        // 監視対象の Bot の新着（自分が送った分も含む。送信直後の重複は GUI 側で抑える）。
        let page = client.chat(&bot.id, None).await?;
        let items = page
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if items.len() < baseline {
            baseline = items.len();
        }
        if items.len() > baseline {
            for item in &items[baseline..] {
                if item.get("kind").and_then(Value::as_str) != Some("bot") {
                    continue;
                }
                let Some(text) = item.get("text").and_then(Value::as_str) else {
                    continue;
                };
                if text.trim().is_empty() {
                    continue;
                }
                let _ = tx.send(Event::Incoming {
                    bot: bot.name.clone(),
                    text: text.to_string(),
                });
            }
            baseline = items.len();
        }
    }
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
