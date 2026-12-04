//! RPC クライアント（link.js の `RpcClient` 相当）。`rpc.request` を送り、`rpc.response` を待つ。

use anyhow::{bail, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, Mutex};
use tokio::task::JoinHandle;

use crate::error::RemoteError;
use crate::frames::{rpc_request, Envelope};
use crate::link::Link;

pub struct RpcClient {
    out: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value>>>>>,
    timeout: Duration,
    task: JoinHandle<()>,
}

impl RpcClient {
    pub fn spawn(mut link: Link) -> Self {
        let out = link.out.clone();
        let pending: Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value>>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let shared = Arc::clone(&pending);
        let task = tokio::spawn(async move {
            while let Some(plain) = link.recv().await {
                let Ok(message) = Envelope::decode_message(&plain) else {
                    continue;
                };
                match message.kind.as_str() {
                    "rpc.response" => {
                        let Some(request_id) = message.payload.get("requestId").and_then(Value::as_str)
                        else {
                            continue;
                        };
                        let result = message
                            .payload
                            .get("result")
                            .cloned()
                            .unwrap_or(Value::Null);
                        if let Some(sender) = shared.lock().await.remove(request_id) {
                            let _ = sender.send(Ok(result));
                        }
                    }
                    "rpc.error" => {
                        let Some(request_id) = message.payload.get("requestId").and_then(Value::as_str)
                        else {
                            continue;
                        };
                        let code = message
                            .payload
                            .get("code")
                            .and_then(Value::as_str)
                            .unwrap_or("HOST_ERROR");
                        let text = message
                            .payload
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or(code);
                        if let Some(sender) = shared.lock().await.remove(request_id) {
                            let _ = sender.send(Err(anyhow::Error::new(RemoteError::new(code, text))));
                        }
                    }
                    _ => {}
                }
            }
            // リンクが閉じたら待っている呼び出しを全部落とす。
            let mut waiting = shared.lock().await;
            for (_, sender) in waiting.drain() {
                let _ = sender.send(Err(anyhow::Error::new(RemoteError::new(
                    "TRANSPORT_CLOSED",
                    "the link closed before the call answered",
                ))));
            }
        });
        Self {
            out,
            pending,
            timeout: Duration::from_secs(30),
            task,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let request = rpc_request(method, params);
        let id = request.id.clone();
        let bytes = request.encode_message()?;
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id.clone(), sender);
        if self.out.send(bytes).is_err() {
            self.pending.lock().await.remove(&id);
            bail!("the link is closed");
        }
        match tokio::time::timeout(self.timeout, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => bail!("the call was dropped"),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                bail!("RPC {method} timed out after {}ms", self.timeout.as_millis())
            }
        }
    }

    pub fn abort(&self) {
        self.task.abort();
    }
}
