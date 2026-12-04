//! DS Bot の 1 本のトンネル（Noise + RPC）と、その上の `bot` RPC。
//!
//! ホストは method `bot` だけを受け付け、params は `{endpoint, payload}`。
//! endpoint は 'state' / 'send' / 'chat' など（ホスト側 channel.js と同じ名前）。

use anyhow::{bail, Context, Result};
use base64::Engine;
use serde_json::{json, Value};
use std::time::Duration;

use crate::config::{Config, HostInfo};
use crate::error::RemoteError;
use crate::link::{Link, LinkOptions};
use crate::rpc::RpcClient;
use crate::util::B64;

pub struct BotClient {
    rpc: RpcClient,
    pub remote_hello: Value,
    #[allow(dead_code)] // 接続情報の表示用
    pub host: HostInfo,
    #[allow(dead_code)]
    pub device_id: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotSummary {
    pub id: String,
    pub name: String,
    pub session_id: String,
    pub model: Option<String>,
    pub busy: bool,
}

impl BotClient {
    /// ペアリング済みホストへ接続する。`pairing_code` があれば新規端末として handshake hello に載せる。
    pub async fn connect(
        config: &Config,
        pairing_code: Option<&str>,
        timeout: Duration,
    ) -> Result<Self> {
        let identity = config
            .identity
            .as_ref()
            .context("this device has no identity key yet")?;
        let host = config
            .host
            .as_ref()
            .context("this device is not paired. Run `win-dev pair <dsbot://...>` first")?;
        let private_key = B64.decode(&identity.private_key).context("the private key is invalid")?;
        let host_key = B64.decode(&host.identity_key).context("the host key is invalid")?;

        let options = LinkOptions {
            url: host.server.clone(),
            device_id: identity.device_id.clone(),
            identity_key: identity.public_key.clone(),
            access_token: String::new(),
            target_device_id: host.device_id.clone(),
            handshake_timeout: Duration::from_secs(10),
        };

        let mut hello = json!({ "name": crate::config::peer_name(identity) });
        if let Some(code) = pairing_code {
            hello["pairingCode"] = Value::String(code.to_string());
        }

        let link = Link::connect(&options, &private_key, &host_key, hello).await?;
        let remote_hello = link.remote_hello.clone();
        let device_id = identity.device_id.clone();
        let rpc = RpcClient::spawn(link).with_timeout(timeout);
        Ok(Self {
            rpc,
            remote_hello,
            host: host.clone(),
            device_id,
        })
    }

    /// `bot` RPC。`{ok:true,value}` なら value、`{ok:false,error}` なら code 付きエラー。
    pub async fn bot(&self, endpoint: &str, payload: Value) -> Result<Value> {
        let answer = self
            .rpc
            .call("bot", json!({ "endpoint": endpoint, "payload": payload }))
            .await?;
        if answer.get("ok").and_then(Value::as_bool) == Some(true) {
            return Ok(answer.get("value").cloned().unwrap_or(Value::Null));
        }
        let error = answer.get("error");
        let code = error
            .and_then(|value| value.get("code"))
            .and_then(Value::as_str)
            .unwrap_or("HOST_ERROR");
        let message = error
            .and_then(|value| value.get("message"))
            .and_then(Value::as_str)
            .unwrap_or(code);
        Err(anyhow::Error::new(RemoteError::new(code, message)))
    }

    pub async fn state(&self) -> Result<Value> {
        self.bot("state", json!({})).await
    }

    pub fn bots(state: &Value) -> Vec<BotSummary> {
        let busy = busy_bots(state);
        let empty = Vec::new();
        let bots = state
            .get("bots")
            .and_then(Value::as_array)
            .unwrap_or(&empty);
        bots.iter()
            .filter_map(|bot| {
                let id = bot.get("id").and_then(Value::as_str)?;
                Some(BotSummary {
                    id: id.to_string(),
                    name: bot
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("(no name)")
                        .to_string(),
                    session_id: bot
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    model: bot
                        .get("model")
                        .or_else(|| bot.get("appliedModel"))
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    busy: busy.iter().any(|value| value == id),
                })
            })
            .collect()
    }

    /// Bot 名から Bot を探す（完全一致 → 大文字小文字を無視した一致）。
    pub fn find_bot<'a>(bots: &'a [BotSummary], name: &str) -> Option<&'a BotSummary> {
        bots.iter()
            .find(|bot| bot.name == name)
            .or_else(|| bots.iter().find(|bot| bot.name.eq_ignore_ascii_case(name)))
    }

    /// 会話ページを取る（ホストの 'chat' endpoint）。
    pub async fn chat(&self, bot_id: &str, before_seq: Option<u64>) -> Result<Value> {
        let payload = match before_seq {
            Some(seq) => json!({ "botId": bot_id, "cursor": { "beforeSeq": seq } }),
            None => json!({ "botId": bot_id }),
        };
        self.bot("chat", payload).await
    }

    pub async fn send(&self, session_id: &str, text: &str) -> Result<Value> {
        self.bot(
            "send",
            json!({ "sessionId": session_id, "text": text, "mode": "queue" }),
        )
        .await
    }

    pub fn abort(&self) {
        self.rpc.abort();
    }
}

impl Drop for BotClient {
    fn drop(&mut self) {
        self.abort();
    }
}

/// `state.value.work.bots` から「いま動いている Bot」の id を拾う。
fn busy_bots(state: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(work) = state.get("work").and_then(Value::as_object) else {
        return out;
    };
    let Some(bots) = work.get("bots").and_then(Value::as_object) else {
        return out;
    };
    for (id, value) in bots {
        let running = value
            .get("turn")
            .map(|turn| !turn.is_null())
            .or_else(|| value.get("running").and_then(Value::as_bool))
            .unwrap_or(false);
        if running {
            out.push(id.clone());
        }
    }
    out
}

/// チャットページの items から、Bot の返信テキストを取る。
#[allow(dead_code)]
pub fn reply_texts(page: &Value) -> Vec<String> {
    page.get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("kind").and_then(Value::as_str) == Some("bot"))
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn item_count(page: &Value) -> usize {
    page.get("items")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0)
}

/// 送信後に出てくる新しい返信を待つ。
pub async fn wait_for_reply(
    client: &BotClient,
    bot: &BotSummary,
    baseline: usize,
    timeout: Duration,
) -> Result<String> {
    let started = std::time::Instant::now();
    let mut last: Option<String> = None;
    let mut stable = 0;
    loop {
        if started.elapsed() > timeout {
            bail!("no reply within {}s", timeout.as_secs());
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
        let page = client.chat(&bot.id, None).await?;
        let items = page
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if items.len() > baseline {
            let fresh: Vec<&Value> = items[baseline..].iter().collect();
            let text: Vec<&str> = fresh
                .iter()
                .filter(|item| item.get("kind").and_then(Value::as_str) == Some("bot"))
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .collect();
            if !text.is_empty() {
                let joined = text.join("\n\n");
                if last.as_deref() == Some(joined.as_str()) {
                    stable += 1;
                    if stable >= 2 {
                        return Ok(joined);
                    }
                } else {
                    last = Some(joined);
                    stable = 0;
                }
            }
        }
    }
}
