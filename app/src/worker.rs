//! GUI の裏で通信するワーカースレッド。
//!
//! GUI スレッドは描画だけを行い、接続・送信・返信待ちはここで 1 件ずつ処理する。
//! 進捗は `Event` で GUI に流す。

use crate::bot::{self, BotClient, BotSummary};
use crate::config;
use crate::launcher::{Action, DEFAULT_BOT};
use crate::uri;
use serde_json::Value;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const REPLY_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug)]
pub enum Request {
    /// 入力 1 行の実行。
    Action(Action),
    /// Bot 一覧だけ取り直す（補完候補用）。
    Refresh,
}

#[derive(Debug)]
pub enum Event {
    /// 画面下の状態行。
    Status(String),
    /// 補完候補（Bot 名）。
    Bots(Vec<String>),
    /// 結果リストに 1 行足す。
    Line(String),
    /// 返信が来た。
    Reply { bot: String, text: String },
    /// エラー。
    Error(String),
    /// 一連の処理が終わった。
    Done,
}

pub struct Worker {
    pub tx: Sender<Request>,
    pub rx: Receiver<Event>,
}

/// ワーカースレッドを起動する。GUI 終了時にチャネルが切れるとスレッドも終わる。
pub fn spawn() -> Worker {
    let (req_tx, req_rx) = channel::<Request>();
    let (evt_tx, evt_rx) = channel::<Event>();

    std::thread::Builder::new()
        .name("win-dev-worker".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = evt_tx.send(Event::Error(format!("cannot start the network thread: {error}")));
                    return;
                }
            };
            while let Ok(request) = req_rx.recv() {
                let tx = evt_tx.clone();
                runtime.block_on(async move {
                    match request {
                        Request::Action(action) => run_action(action, &tx).await,
                        Request::Refresh => refresh(&tx).await,
                    }
                    let _ = tx.send(Event::Done);
                });
            }
        })
        .expect("spawn the worker thread");

    Worker {
        tx: req_tx,
        rx: evt_rx,
    }
}

async fn refresh(tx: &Sender<Event>) {
    let stored = match config::load() {
        Ok(config) => config,
        Err(error) => {
            let _ = tx.send(Event::Status(format!("設定を読めません: {error}")));
            return;
        }
    };
    if stored.host.is_none() {
        let _ = tx.send(Event::Status("未ペアリング（pair <dsbot://...>）".into()));
        return;
    }
    match BotClient::connect(&stored, None, CONNECT_TIMEOUT).await {
        Ok(client) => match client.state().await {
            Ok(state) => {
                let bots = BotClient::bots(&state);
                let _ = tx.send(Event::Bots(bots.iter().map(|bot| bot.name.clone()).collect()));
                let _ = tx.send(Event::Status(format!("接続 OK（{} Bot）", bots.len())));
            }
            Err(error) => {
                let _ = tx.send(Event::Status(format!("state 取得失敗: {error}")));
            }
        },
        Err(error) => {
            let _ = tx.send(Event::Status(format!("未接続: {error}")));
        }
    }
}

async fn run_action(action: Action, tx: &Sender<Event>) {
    match action {
        Action::Empty => {}
        Action::Pair { uri } => pair(uri, tx).await,
        Action::Status => status(tx).await,
        Action::Send { target, text } => send(target, text, tx).await,
    }
}

async fn connect(tx: &Sender<Event>, pairing_code: Option<&str>) -> Option<(config::Config, BotClient)> {
    let stored = match config::load() {
        Ok(config) => config,
        Err(error) => {
            let _ = tx.send(Event::Error(format!("設定を読めません: {error}")));
            return None;
        }
    };
    if stored.host.is_none() && pairing_code.is_none() {
        let _ = tx.send(Event::Error(
            "未ペアリングです。`pair <dsbot://...>` を実行してください".into(),
        ));
        return None;
    }
    let _ = tx.send(Event::Status("接続しています…".into()));
    match BotClient::connect(&stored, pairing_code, CONNECT_TIMEOUT).await {
        Ok(client) => Some((stored, client)),
        Err(error) => {
            let _ = tx.send(Event::Error(format!("接続に失敗しました: {error}")));
            None
        }
    }
}

async fn status(tx: &Sender<Event>) {
    let Some((stored, client)) = connect(tx, None).await else {
        return;
    };
    match client.state().await {
        Ok(state) => {
            let bots = BotClient::bots(&state);
            let host = stored.host.as_ref().map(|host| host.device_id.as_str()).unwrap_or("-");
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
            let _ = tx.send(Event::Bots(bots.iter().map(|bot| bot.name.clone()).collect()));
            let _ = tx.send(Event::Status(format!("接続 OK（{} Bot）", bots.len())));
        }
        Err(error) => {
            let _ = tx.send(Event::Error(format!("state を取れません: {error}")));
        }
    }
}

async fn send(target: Option<String>, text: String, tx: &Sender<Event>) {
    if text.trim().is_empty() {
        let _ = tx.send(Event::Error("指示文がありません".into()));
        return;
    }
    let Some((_stored, client)) = connect(tx, None).await else {
        return;
    };
    let state = match client.state().await {
        Ok(state) => state,
        Err(error) => {
            let _ = tx.send(Event::Error(format!("state を取れません: {error}")));
            return;
        }
    };
    let bots = BotClient::bots(&state);
    let wanted = target.unwrap_or_else(|| DEFAULT_BOT.to_string());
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
        let _ = tx.send(Event::Error(format!("送信に失敗しました: {error}")));
        return;
    }
    let _ = tx.send(Event::Status(format!("{} の返信を待っています…", bot.name)));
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

async fn pair(source: Option<String>, tx: &Sender<Event>) {
    let text = match source {
        Some(text) if text.starts_with("dsbot:") => text,
        _ => {
            let _ = tx.send(Event::Status("クリップボードの QR を読み取っています…".into()));
            match crate::qr::uri_from_clipboard() {
                Ok(text) => {
                    let _ = tx.send(Event::Line(format!("QR から URI を読み取りました（code は伏せます）")));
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
            let _ = tx.send(Event::Error(format!("ペアリング URI が不正です: {error}")));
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

    let _ = tx.send(Event::Status("ペアリングしています…".into()));
    let client = match BotClient::connect(&trial, Some(&offer.code), CONNECT_TIMEOUT).await {
        Ok(client) => client,
        Err(error) => {
            let text = format!("{error}");
            let hint = if text.contains("NOT_PAIRED") {
                "（コードが違うか、5 分の有効期限が切れています。QR を出し直してください）"
            } else {
                ""
            };
            let _ = tx.send(Event::Error(format!("ペアリングに失敗しました: {text}{hint}")));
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
            let _ = tx.send(Event::Bots(bots.iter().map(|bot| bot.name.clone()).collect()));
            let _ = tx.send(Event::Status(format!("ペアリング完了（{} Bot）", bots.len())));
        }
        Err(error) => {
            let _ = tx.send(Event::Error(format!(
                "ハンドシェイク後に state が取れません: {error}"
            )));
        }
    }
}
