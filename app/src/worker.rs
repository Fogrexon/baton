//! GUI の裏で通信するワーカースレッド。
//!
//! GUI スレッドは描画だけを行い、接続・送信・返信待ち・カード回答・常駐監視はここで行う。
//! 進捗は `Event` で GUI に流す。
//!
//! リレーは同じ端末 ID で 2 本目が来ると 1 本目を切る（`replaced`）。
//! そのため接続は 1 本を共有し（`Session`）、監視と操作が同じトンネルを使う。

use crate::bot::{self, BotClient, BotSummary};
use crate::cards::Cards;
use crate::config;
use crate::launcher::Action;
use crate::uri;
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const REPLY_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug)]
pub enum Request {
    /// 入力 1 行の実行。
    Action(Action),
    /// Bot 一覧と回答待ちカードを取り直す。
    Refresh,
    /// ask_user の回答。
    AnswerQuestion {
        session_id: String,
        question_id: String,
        selected: Vec<String>,
        custom: String,
    },
    /// show_view の回答。
    AnswerView {
        session_id: String,
        view_id: String,
        action: String,
        values: Value,
    },
}

#[derive(Debug, serde::Serialize)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum Event {
    /// 画面下の状態行。
    Status(String),
    /// 常駐監視の状態（画面下に小さく出す）。
    WatchStatus(String),
    /// 補完候補（Bot 名）。
    Bots(Vec<String>),
    /// 結果リストに 1 行足す。
    Line(String),
    /// 返信が来た。
    Reply { bot: String, text: String },
    /// 監視中に見つけた Bot の新着（自分が送っていない発言）。
    Incoming { bot: String, text: String },
    /// 回答待ちカードの一覧（毎回まるごと置き換える）。
    Cards(Cards),
    /// エラー。
    Error(String),
    /// 一連の処理が終わった。
    Done,
}

pub struct Worker {
    pub tx: Sender<Request>,
    pub rx: Receiver<Event>,
}

/// ホストへの 1 本の接続を使い回す。切れたら次の `get` で張り直す。
pub struct Session {
    client: Mutex<Option<Arc<BotClient>>>,
}

impl Session {
    pub fn new() -> Self {
        Self {
            client: Mutex::new(None),
        }
    }

    pub async fn get(&self, tx: &Sender<Event>, quiet: bool) -> Option<Arc<BotClient>> {
        let mut guard = self.client.lock().await;
        if let Some(client) = guard.as_ref() {
            return Some(client.clone());
        }
        let config = match config::load() {
            Ok(config) => config,
            Err(error) => {
                if !quiet {
                    let _ = tx.send(Event::Error(format!("設定を読めません: {error}")));
                }
                return None;
            }
        };
        if config.host.is_none() {
            if !quiet {
                let _ = tx.send(Event::Error(
                    "未ペアリングです。`pair` で QR を読むか `pair <dsbot://...>` を実行してください"
                        .into(),
                ));
            }
            return None;
        }
        if !quiet {
            let _ = tx.send(Event::Status("接続しています…".into()));
        }
        match BotClient::connect(&config, None, CONNECT_TIMEOUT).await {
            Ok(client) => {
                let client = Arc::new(client);
                *guard = Some(client.clone());
                Some(client)
            }
            Err(error) => {
                if !quiet {
                    let _ = tx.send(Event::Error(format!("接続に失敗しました: {error}")));
                }
                None
            }
        }
    }

    /// 接続を捨てる（次の `get` で張り直す）。
    pub async fn reset(&self) {
        let mut guard = self.client.lock().await;
        *guard = None;
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

/// ワーカースレッドを起動する。GUI 終了時にチャネルが切れるとスレッドも終わる。
pub fn spawn() -> Worker {
    let (req_tx, req_rx) = channel::<Request>();
    let (evt_tx, evt_rx) = channel::<Event>();

    std::thread::Builder::new()
        .name("baton-worker".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = evt_tx.send(Event::Error(format!(
                        "cannot start the network thread: {error}"
                    )));
                    return;
                }
            };
            let session = Arc::new(Session::new());
            runtime.spawn(crate::watcher::watch_loop(
                Arc::clone(&session),
                evt_tx.clone(),
            ));
            while let Ok(request) = req_rx.recv() {
                let tx = evt_tx.clone();
                let session = Arc::clone(&session);
                runtime.spawn(async move {
                    handle(request, &session, &tx).await;
                    let _ = tx.send(Event::Done);
                });
            }
            runtime.shutdown_timeout(Duration::from_secs(2));
        })
        .expect("spawn the worker thread");

    Worker {
        tx: req_tx,
        rx: evt_rx,
    }
}

async fn handle(request: Request, session: &Session, tx: &Sender<Event>) {
    match request {
        Request::Action(action) => match action {
            Action::Empty => {}
            Action::Pair { uri } => pair(uri, session, tx).await,
            Action::Status => status(session, tx).await,
            Action::Send { target, text } => send(target, text, session, tx).await,
        },
        Request::Refresh => refresh(session, tx).await,
        Request::AnswerQuestion {
            session_id,
            question_id,
            selected,
            custom,
        } => answer_question(session, session_id, question_id, selected, custom, tx).await,
        Request::AnswerView {
            session_id,
            view_id,
            action,
            values,
        } => answer_view(session, session_id, view_id, action, values, tx).await,
    }
}

async fn refresh(session: &Session, tx: &Sender<Event>) {
    let Some(client) = session.get(tx, false).await else {
        return;
    };
    match client.state().await {
        Ok(state) => {
            let bots = BotClient::bots(&state);
            let _ = tx.send(Event::Bots(
                bots.iter().map(|bot| bot.name.clone()).collect(),
            ));
            let _ = tx.send(Event::Cards(crate::cards::parse(&state)));
            let _ = tx.send(Event::Status(format!("接続 OK（{} Bot）", bots.len())));
        }
        Err(error) => {
            session.reset().await;
            let _ = tx.send(Event::Status(format!("state 取得失敗: {error}")));
        }
    }
}

async fn status(session: &Session, tx: &Sender<Event>) {
    let Some(client) = session.get(tx, false).await else {
        return;
    };
    let stored = config::load().unwrap_or_default();
    match client.state().await {
        Ok(state) => {
            let bots = BotClient::bots(&state);
            let host = stored
                .host
                .as_ref()
                .map(|host| host.device_id.as_str())
                .unwrap_or("-");
            let revision = state
                .get("revision")
                .and_then(Value::as_u64)
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".into());
            let _ = tx.send(Event::Line(format!(
                "host: {}  revision: {}",
                host, revision
            )));
            let _ = tx.send(Event::Line(format!("bots ({}):", bots.len())));
            for bot in &bots {
                let _ = tx.send(Event::Line(format!(
                    "{} {} ({}){}",
                    if bot.busy { "●" } else { "−" },
                    bot.name,
                    bot.id,
                    bot.model
                        .as_deref()
                        .map(|model| format!("  model={model}"))
                        .unwrap_or_default()
                )));
            }
            let _ = tx.send(Event::Bots(
                bots.iter().map(|bot| bot.name.clone()).collect(),
            ));
            let _ = tx.send(Event::Cards(crate::cards::parse(&state)));
            let _ = tx.send(Event::Status(format!("接続 OK（{} Bot）", bots.len())));
        }
        Err(error) => {
            session.reset().await;
            let _ = tx.send(Event::Error(format!("state を取れません: {error}")));
        }
    }
}

/// 送信先の決定だけを行う（送信そのものはしない）。
pub fn resolve_target(target: Option<String>, default_bot: Option<String>) -> Option<String> {
    target
        .filter(|name| !name.trim().is_empty())
        .or_else(|| default_bot.filter(|name| !name.trim().is_empty()))
}

async fn send(target: Option<String>, text: String, session: &Session, tx: &Sender<Event>) {
    if text.trim().is_empty() {
        let _ = tx.send(Event::Error("指示文がありません".into()));
        return;
    }
    let Some(client) = session.get(tx, false).await else {
        return;
    };
    let state = match client.state().await {
        Ok(state) => state,
        Err(error) => {
            session.reset().await;
            let _ = tx.send(Event::Error(format!("state を取れません: {error}")));
            return;
        }
    };
    let bots = BotClient::bots(&state);
    // 既定の送信先: 指定があればそれ、無ければ設定の `default_bot`。
    // どちらも無いときは送らない（どこかへ勝手に送らない）。
    let Some(wanted) = resolve_target(target, config::load().ok().and_then(|config| config.default_bot))
    else {
        let _ = tx.send(Event::Error(crate::lang::t("app.send.no_target").to_string()));
        return;
    };
    let Some(bot) = BotClient::find_bot(&bots, &wanted) else {
        let names: Vec<&str> = bots.iter().map(|bot| bot.name.as_str()).collect();
        let _ = tx.send(Event::Error(format!(
            "{} という Bot はいません（{}）",
            wanted,
            names.join(", ")
        )));
        return;
    };
    let bot = BotSummary {
        id: bot.id.clone(),
        name: bot.name.clone(),
        session_id: bot.session_id.clone(),
        model: bot.model.clone(),
        busy: bot.busy,
    };
    let baseline = match client.chat(&bot.id, None).await {
        Ok(page) => bot::item_count(&page),
        Err(_) => 0,
    };
    let _ = tx.send(Event::Line(format!("→ {}: {}", bot.name, text)));
    let _ = tx.send(Event::Status(format!("送信中 → {}", bot.name)));
    if let Err(error) = client.send(&bot.session_id, &text).await {
        session.reset().await;
        let _ = tx.send(Event::Error(format!("送信に失敗しました: {error}")));
        return;
    }
    let _ = tx.send(Event::Status(format!(
        "{} の返信を待っています…",
        bot.name
    )));
    match bot::wait_for_reply(&client, &bot, baseline, REPLY_TIMEOUT).await {
        Ok(reply) => {
            let _ = tx.send(Event::Reply {
                bot: bot.name.clone(),
                text: reply,
            });
        }
        Err(error) => {
            let _ = tx.send(Event::Error(format!("返信が来ませんでした: {error}")));
        }
    }
}

async fn pair(source: Option<String>, session: &Session, tx: &Sender<Event>) {
    let text = match source {
        Some(text) if text.starts_with("dsbot:") => text,
        _ => {
            let _ = tx.send(Event::Status(
                "クリップボードの QR を読み取っています…".into(),
            ));
            match crate::qr::uri_from_clipboard() {
                Ok(text) => {
                    let _ = tx.send(Event::Line(
                        "QR から URI を読み取りました（code は伏せます）".to_string(),
                    ));
                    text
                }
                Err(error) => {
                    let _ = tx.send(Event::Error(format!("QR を読めません: {error}")));
                    return;
                }
            }
        }
    };
    let offer = match uri::parse_pairing_uri(&text) {
        Ok(offer) => offer,
        Err(error) => {
            let _ = tx.send(Event::Error(format!(
                "ペアリング URI が不正です: {error}"
            )));
            return;
        }
    };
    let mut stored = match config::load() {
        Ok(config) => config,
        Err(error) => {
            let _ = tx.send(Event::Error(format!("設定を読めません: {error}")));
            return;
        }
    };
    if let Err(error) = config::ensure_identity(&mut stored) {
        let _ = tx.send(Event::Error(format!("端末鍵を作れません: {error}")));
        return;
    }
    let host = config::HostInfo {
        server: offer.server.clone(),
        device_id: offer.host_device_id.clone(),
        identity_key: offer.host_key.clone(),
        name: offer.name.clone(),
    };
    let mut trial = stored.clone();
    trial.host = Some(host.clone());
    trial.paired_at = None;

    // 既存のトンネルは同じ端末 ID なので、ペアリング中は譲る。
    session.reset().await;
    let _ = tx.send(Event::Status("ペアリングしています…".into()));
    let result = BotClient::connect(&trial, Some(&offer.code), CONNECT_TIMEOUT).await;
    let client = match result {
        Ok(client) => client,
        Err(error) => {
            let text = format!("{error}");
            session.reset().await;
            if crate::messages::is_timeout(&text) {
                // 期限切れ・使用済みコードだと DS Bot は拒否フレームを返さず黙って切る。
                let _ = tx.send(Event::Error(crate::messages::describe(&text, true)));
            } else {
                let hint = if text.contains("NOT_PAIRED") {
                    "（コードが違うか、5 分の有効期限が切れています。QR を出し直してください）"
                } else {
                    ""
                };
                let _ = tx.send(Event::Error(format!(
                    "ペアリングに失敗しました: {text}{hint}"
                )));
            }
            return;
        }
    };
    match client.state().await {
        Ok(state) => {
            let bots = BotClient::bots(&state);
            if let Err(error) = config::mark_paired(&mut stored, host.clone()) {
                let _ = tx.send(Event::Error(format!("保存に失敗しました: {error}")));
                return;
            }
            let _ = tx.send(Event::Line(format!("paired: {}", host.name)));
            let _ = tx.send(Event::Line(format!("host: {}", host.device_id)));
            let _ = tx.send(Event::Bots(
                bots.iter().map(|bot| bot.name.clone()).collect(),
            ));
            let _ = tx.send(Event::Cards(crate::cards::parse(&state)));
            let _ = tx.send(Event::Status(format!(
                "ペアリング完了（{} Bot）",
                bots.len()
            )));
        }
        Err(error) => {
            let _ = tx.send(Event::Error(format!(
                "ハンドシェイク後に state が取れません: {error}"
            )));
        }
    }
    // 新しいホスト設定で張り直す。
    session.reset().await;
}

async fn answer_question(
    session: &Session,
    session_id: String,
    question_id: String,
    selected: Vec<String>,
    custom: String,
    tx: &Sender<Event>,
) {
    let Some(client) = session.get(tx, false).await else {
        return;
    };
    let answer = crate::cards::question_answer(&selected, &custom);
    let _ = tx.send(Event::Status("回答を送っています…".into()));
    match client
        .bot(
            "answer-question",
            json!({
                "sessionId": session_id,
                "questionId": question_id,
                "answer": answer,
            }),
        )
        .await
    {
        Ok(_) => {
            let _ = tx.send(Event::Line("回答を送信しました".to_string()));
        }
        Err(error) => {
            session.reset().await;
            let _ = tx.send(Event::Error(format!("回答に失敗しました: {error}")));
        }
    }
    refresh_cards(session, tx).await;
}

async fn answer_view(
    session: &Session,
    session_id: String,
    view_id: String,
    action: String,
    values: Value,
    tx: &Sender<Event>,
) {
    let Some(client) = session.get(tx, false).await else {
        return;
    };
    let _ = tx.send(Event::Status("カードに回答しています…".into()));
    match client
        .bot(
            "view-reply",
            json!({
                "sessionId": session_id,
                "viewId": view_id,
                "action": action,
                "values": values,
            }),
        )
        .await
    {
        Ok(_) => {
            let _ = tx.send(Event::Line("カードに回答しました".to_string()));
        }
        Err(error) => {
            session.reset().await;
            let _ = tx.send(Event::Error(format!("回答に失敗しました: {error}")));
        }
    }
    refresh_cards(session, tx).await;
}

async fn refresh_cards(session: &Session, tx: &Sender<Event>) {
    if let Some(client) = session.get(tx, true).await {
        if let Ok(state) = client.state().await {
            let _ = tx.send(Event::Cards(crate::cards::parse(&state)));
        }
    }
}

#[cfg(test)]
mod target_tests {
    use super::resolve_target;

    #[test]
    fn explicit_target_wins() {
        assert_eq!(
            resolve_target(Some("秘書".into()), Some("総務".into())),
            Some("秘書".into())
        );
    }

    #[test]
    fn falls_back_to_the_saved_default() {
        assert_eq!(
            resolve_target(None, Some("秘書".into())),
            Some("秘書".into())
        );
        assert_eq!(resolve_target(Some("  ".into()), Some("秘書".into())), Some("秘書".into()));
    }

    #[test]
    fn no_target_and_no_default_means_no_send() {
        assert_eq!(resolve_target(None, None), None);
        assert_eq!(resolve_target(Some("".into()), Some("".into())), None);
    }
}
