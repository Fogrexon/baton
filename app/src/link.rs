//! リレーへの制御接続（link.js の `RelayTransport` 相当）。
//!
//! 1. `hello` → `hello.ack`（protocol / capabilities / フレーム上限）
//! 2. `connect.request {hostDeviceId}` → `connect.accepted {connectionId}`
//! 3. `secure.handshake` step 1/2 で Noise IK を完了
//! 4. 以後は `relay {connectionId, targetDeviceId, counter, ciphertext}` の往復
//!
//! 平文は mpsc で受け渡し、暗号化・分割・カウンタ管理は 1 本のタスクが持つ。

use anyhow::{bail, Context, Result};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

use crate::error::RemoteError;
use crate::frames::{
    Envelope, MAX_CONTROL_FRAME_BYTES, MAX_RELAY_FRAME_BYTES, PROTOCOL_VERSION, RELAY_CAPABILITY,
};
use crate::fragment::SecureMessageCodec;
use crate::noise::NoiseSession;
use crate::util::{noise_prologue, B64};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

pub struct LinkOptions {
    pub url: String,
    pub device_id: String,
    pub identity_key: String,
    pub access_token: String,
    pub target_device_id: String,
    pub handshake_timeout: Duration,
}

pub struct Link {
    #[allow(dead_code)] // 接続 ID は PROTOCOL.md の説明用に保持
    pub connection_id: String,
    pub remote_hello: Value,
    pub(crate) out: mpsc::UnboundedSender<Vec<u8>>,
    incoming: mpsc::UnboundedReceiver<Vec<u8>>,
    closed: watch::Receiver<Option<String>>,
    #[allow(dead_code)]
    task: JoinHandle<()>,
}

impl Link {
    pub async fn connect(
        options: &LinkOptions,
        local_private_key: &[u8],
        remote_public_key: &[u8],
        hello: Value,
    ) -> Result<Self> {
        let (mut socket, _response) = connect_async(options.url.as_str())
            .await
            .with_context(|| "cannot reach the Server")?;

        let mut limits = Limits {
            control: MAX_CONTROL_FRAME_BYTES,
            relay: MAX_RELAY_FRAME_BYTES,
        };

        let hello_frame = json!({
            "role": "client",
            "deviceId": options.device_id,
            "identityKey": options.identity_key,
            "accessToken": options.access_token,
            "protocols": [PROTOCOL_VERSION],
            "capabilities": [RELAY_CAPABILITY],
        });
        send_control(&mut socket, "hello", hello_frame, &limits).await?;

        let ack = wait_control(&mut socket, &limits, options.handshake_timeout).await?;
        if ack.kind != "hello.ack" {
            bail!("the Server did not answer hello");
        }
        if ack.payload.get("protocol").and_then(Value::as_u64) != Some(PROTOCOL_VERSION as u64) {
            bail!("the Server chose an unsupported protocol");
        }
        let capabilities: Vec<String> = ack
            .payload
            .get("capabilities")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if !capabilities.iter().any(|item| item == RELAY_CAPABILITY) {
            bail!("the Server does not relay");
        }
        limits = Limits {
            control: frame_limit(&ack.payload, "maxControlFrameBytes", MAX_CONTROL_FRAME_BYTES),
            relay: frame_limit(&ack.payload, "maxRelayFrameBytes", MAX_RELAY_FRAME_BYTES),
        };

        send_control(
            &mut socket,
            "connect.request",
            json!({ "hostDeviceId": options.target_device_id }),
            &limits,
        )
        .await?;

        let connection_id = loop {
            let frame = wait_control(&mut socket, &limits, options.handshake_timeout).await?;
            match frame.kind.as_str() {
                "connect.accepted" => {
                    let id = frame
                        .payload
                        .get("connectionId")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .context("connect.accepted did not include a connectionId")?;
                    break id.to_string();
                }
                "connect.rejected" => return Err(rejected(&frame.payload)),
                "error" => return Err(rejected(&frame.payload)),
                "ping" => {
                    send_control(&mut socket, "pong", frame.payload, &limits).await?;
                }
                _ => {}
            }
        };

        let prologue = noise_prologue(&connection_id, &options.target_device_id, &options.device_id);
        let mut noise = NoiseSession::initiator(local_private_key, remote_public_key, &prologue)?;
        let hello_bytes = serde_json::to_vec(&hello)?;
        let step1 = noise.write_handshake(&hello_bytes)?;
        send_control(
            &mut socket,
            "secure.handshake",
            json!({
                "connectionId": connection_id,
                "targetDeviceId": options.target_device_id,
                "step": 1,
                "data": B64.encode(&step1),
            }),
            &limits,
        )
        .await?;

        let remote_hello = loop {
            let frame = wait_control(&mut socket, &limits, options.handshake_timeout).await?;
            match frame.kind.as_str() {
                "secure.handshake" => {
                    let payload = &frame.payload;
                    if payload.get("connectionId").and_then(Value::as_str) != Some(connection_id.as_str())
                    {
                        continue;
                    }
                    if payload.get("step").and_then(Value::as_u64) != Some(2) {
                        bail!("the secure handshake arrived out of order");
                    }
                    let data = payload
                        .get("data")
                        .and_then(Value::as_str)
                        .context("the secure handshake has no data")?;
                    let reply = noise.read_handshake(&B64.decode(data)?)?;
                    if !noise.is_complete() {
                        bail!("the secure handshake did not complete");
                    }
                    break decode_hello(&reply)?;
                }
                "connect.rejected" | "error" => return Err(rejected(&frame.payload)),
                "ping" => {
                    send_control(&mut socket, "pong", frame.payload, &limits).await?;
                }
                _ => {}
            }
        };

        let (mut sink, mut stream) = socket.split();
        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (in_tx, in_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (closed_tx, closed_rx) = watch::channel::<Option<String>>(None);
        let target = options.target_device_id.clone();
        let own = options.device_id.clone();
        let cid = connection_id.clone();
        let relay_limit = limits.relay;

        let task = tokio::spawn(async move {
            let mut outgoing_codec = SecureMessageCodec::new();
            let mut incoming_codec = SecureMessageCodec::new();
            let mut counter: u64 = 0;
            let mut last_counter: i64 = -1;
            let mut reason: Option<String> = None;
            loop {
                tokio::select! {
                    maybe = stream.next() => {
                        match maybe {
                            Some(Ok(Message::Text(text))) => {
                                let frame = match Envelope::decode_control(&text, relay_limit) {
                                    Ok(frame) => frame,
                                    Err(error) => { reason = Some(format!("{error}")); break; }
                                };
                                match frame.kind.as_str() {
                                    "ping" => {
                                        let reply = Envelope::new("pong", frame.payload);
                                        if let Ok(text) = reply.encode_control(relay_limit) {
                                            let _ = sink.send(Message::Text(text)).await;
                                        }
                                    }
                                    "relay" => {
                                        let payload = &frame.payload;
                                        if payload.get("connectionId").and_then(Value::as_str) != Some(cid.as_str())
                                            || payload.get("targetDeviceId").and_then(Value::as_str) != Some(own.as_str())
                                        {
                                            reason = Some("received a relay frame for an unknown connection".into());
                                            break;
                                        }
                                        let Some(value) = payload.get("counter").and_then(Value::as_i64) else {
                                            reason = Some("relay frame has no counter".into());
                                            break;
                                        };
                                        if value <= last_counter {
                                            reason = Some("relay frame out of order".into());
                                            break;
                                        }
                                        last_counter = value;
                                        let Some(text_bytes) = payload.get("ciphertext").and_then(Value::as_str) else {
                                            reason = Some("relay frame has no ciphertext".into());
                                            break;
                                        };
                                        let ciphertext = match B64.decode(text_bytes) {
                                            Ok(bytes) => bytes,
                                            Err(_) => { reason = Some("relay frame ciphertext is invalid".into()); break; }
                                        };
                                        let plain = match noise.decrypt(&ciphertext) {
                                            Ok(bytes) => bytes,
                                            Err(error) => { reason = Some(format!("cannot decrypt: {error}")); break; }
                                        };
                                        match incoming_codec.decode(&plain) {
                                            Ok(Some(message)) => { let _ = in_tx.send(message); }
                                            Ok(None) => {}
                                            Err(error) => { reason = Some(format!("{error}")); break; }
                                        }
                                    }
                                    "error" => {
                                        let code = frame.payload.get("code").and_then(Value::as_str).unwrap_or("PEER");
                                        reason = Some(code.to_string());
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                            Some(Ok(Message::Ping(payload))) => { let _ = sink.send(Message::Pong(payload)).await; }
                            Some(Ok(Message::Close(_))) | None => { reason = Some("the Server closed the connection".into()); break; }
                            Some(Ok(_)) => {}
                            Some(Err(error)) => { reason = Some(format!("the Server connection failed: {error}")); break; }
                        }
                    }
                    Some(plain) = out_rx.recv() => {
                        let frames = match outgoing_codec.encode(&plain) {
                            Ok(frames) => frames,
                            Err(error) => { reason = Some(format!("{error}")); break; }
                        };
                        let mut failed = false;
                        for fragment in frames {
                            let ciphertext = match noise.encrypt(&fragment) {
                                Ok(bytes) => bytes,
                                Err(error) => { reason = Some(format!("cannot encrypt: {error}")); failed = true; break; }
                            };
                            let frame = Envelope::new("relay", json!({
                                "connectionId": cid,
                                "targetDeviceId": target,
                                "counter": counter,
                                "ciphertext": B64.encode(&ciphertext),
                            }));
                            let Ok(text) = frame.encode_control(relay_limit) else {
                                reason = Some("relay frame exceeds its limit".into());
                                failed = true;
                                break;
                            };
                            if sink.send(Message::Text(text)).await.is_err() {
                                reason = Some("the Server connection closed".into());
                                failed = true;
                                break;
                            }
                            counter += 1;
                        }
                        if failed { break; }
                    }
                    else => { reason = Some("the link closed".into()); break; }
                }
            }
            let _ = closed_tx.send(reason);
        });

        Ok(Self {
            connection_id,
            remote_hello,
            out: out_tx,
            incoming: in_rx,
            closed: closed_rx,
            task,
        })
    }

    #[allow(dead_code)] // RpcClient が送信口を直接持つため CLI からは未使用
    pub fn send(&self, plaintext: Vec<u8>) -> Result<()> {
        self.out
            .send(plaintext)
            .map_err(|_| anyhow::anyhow!("the link is closed"))
    }

    pub async fn recv(&mut self) -> Option<Vec<u8>> {
        self.incoming.recv().await
    }

    /// リンクが閉じた理由（まだ開いている間は `None`）。
    #[allow(dead_code)]
    pub fn close_reason(&self) -> Option<String> {
        self.closed.borrow().clone()
    }

    #[allow(dead_code)]
    pub fn abort(&self) {
        self.task.abort();
    }
}

struct Limits {
    control: usize,
    relay: usize,
}

fn frame_limit(payload: &Value, key: &str, default: usize) -> usize {
    payload
        .get(key)
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
        .map(|value| (value as usize).min(default))
        .unwrap_or(default)
}

fn rejected(payload: &Value) -> anyhow::Error {
    let code = payload
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("HOST_REJECTED");
    let message = payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or(code);
    anyhow::Error::new(RemoteError::new(code, message))
}

async fn send_control(socket: &mut Socket, kind: &str, payload: Value, limits: &Limits) -> Result<()> {
    let frame = Envelope::new(kind, payload);
    let text = frame.encode_control(limits.control)?;
    socket
        .send(Message::Text(text))
        .await
        .with_context(|| "cannot send a control frame")?;
    Ok(())
}

async fn wait_control(socket: &mut Socket, limits: &Limits, wait: Duration) -> Result<Envelope> {
    loop {
        let next = timeout(wait, socket.next())
            .await
            .map_err(|_| anyhow::anyhow!("the Server did not answer in time"))?;
        match next {
            Some(Ok(Message::Text(text))) => return Envelope::decode_control(&text, limits.control),
            Some(Ok(Message::Ping(payload))) => {
                socket.send(Message::Pong(payload)).await.ok();
            }
            Some(Ok(Message::Pong(_))) | Some(Ok(Message::Frame(_))) => {}
            Some(Ok(Message::Binary(_))) => bail!("control frames must be text"),
            Some(Ok(Message::Close(_))) | None => bail!("the Server closed the connection"),
            Some(Err(error)) => bail!("the Server connection failed: {error}"),
        }
    }
}

fn decode_hello(reply: &[u8]) -> Result<Value> {
    if reply.is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_slice(reply)
        .map_err(|_| anyhow::anyhow!("the handshake hello is invalid"))?;
    if !value.is_object() {
        bail!("the handshake hello is invalid");
    }
    Ok(value)
}
