//! 制御フレーム（`{v,id,type,timestamp,payload}`）と RPC メッセージの符号化。
//!
//! link.js の `encodeControlFrame` / `decodeControlFrame` / `encodeMessage` と同じ形。
//! 文字列は UTF-8 の JSON テキストで、WebSocket ではテキストフレームとして送る。

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_CONTROL_FRAME_BYTES: usize = 64 * 1024;
pub const MAX_RELAY_FRAME_BYTES: usize = 1024 * 1024;
pub const RELAY_CAPABILITY: &str = "transport.relay";

pub const CONTROL_TYPES: &[&str] = &[
    "hello",
    "hello.ack",
    "connect.request",
    "connect.incoming",
    "connect.accepted",
    "connect.rejected",
    "secure.handshake",
    "relay",
    "ping",
    "pong",
    "error",
];

pub const MESSAGE_TYPES: &[&str] = &["rpc.request", "rpc.response", "rpc.error", "event"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Envelope {
    pub v: u32,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub timestamp: u64,
    pub payload: Value,
}

impl Envelope {
    pub fn new(kind: &str, payload: Value) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            id: crate::util::random_id(),
            kind: kind.to_string(),
            timestamp: crate::util::now_ms(),
            payload,
        }
    }

    /// 制御フレームを JSON 文字列にし、種別ごとの上限を検査する。
    pub fn encode_control(&self, max_bytes: usize) -> Result<String> {
        if !CONTROL_TYPES.contains(&self.kind.as_str()) {
            bail!("unknown control frame type: {}", self.kind);
        }
        let text = serde_json::to_string(self)?;
        let limit = if self.kind == "relay" {
            MAX_RELAY_FRAME_BYTES.min(max_bytes)
        } else {
            MAX_CONTROL_FRAME_BYTES.min(max_bytes)
        };
        if text.len() > limit {
            bail!("{} frame exceeds its limit ({} > {})", self.kind, text.len(), limit);
        }
        Ok(text)
    }

    pub fn decode_control(text: &str, max_bytes: usize) -> Result<Self> {
        if text.len() > MAX_RELAY_FRAME_BYTES {
            bail!("control frame exceeds the relay frame limit");
        }
        let value: Envelope = serde_json::from_str(text)
            .map_err(|e| anyhow::anyhow!("control frame is invalid: {e}"))?;
        if !CONTROL_TYPES.contains(&value.kind.as_str()) {
            bail!("control frame type is invalid: {}", value.kind);
        }
        let limit = if value.kind == "relay" {
            MAX_RELAY_FRAME_BYTES.min(max_bytes)
        } else {
            MAX_CONTROL_FRAME_BYTES.min(max_bytes)
        };
        if text.len() > limit {
            bail!("{} frame exceeds its limit", value.kind);
        }
        value.check_envelope()?;
        Ok(value)
    }

    /// RPC メッセージ（rpc.request 等）も同じ封筒を使う。
    pub fn encode_message(&self) -> Result<Vec<u8>> {
        if !MESSAGE_TYPES.contains(&self.kind.as_str()) {
            bail!("unknown message type: {}", self.kind);
        }
        Ok(serde_json::to_vec(self)?)
    }

    pub fn decode_message(data: &[u8]) -> Result<Self> {
        let value: Envelope = serde_json::from_slice(data)
            .map_err(|e| anyhow::anyhow!("remote message is invalid: {e}"))?;
        if !MESSAGE_TYPES.contains(&value.kind.as_str()) {
            bail!("remote message type is invalid: {}", value.kind);
        }
        value.check_envelope()?;
        Ok(value)
    }

    fn check_envelope(&self) -> Result<()> {
        if self.v != PROTOCOL_VERSION {
            bail!("unsupported protocol version: {}", self.v);
        }
        if self.id.is_empty() {
            bail!("envelope id is empty");
        }
        if !self.payload.is_object() {
            bail!("envelope payload must be an object");
        }
        Ok(())
    }
}

pub fn rpc_request(method: &str, params: Value) -> Envelope {
    Envelope::new(
        "rpc.request",
        serde_json::json!({ "method": method, "params": params }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // link.js の encodeControlFrame が出した値（固定 id / timestamp）。
    const FIXED_JSON: &str = r#"{"v":1,"id":"fixed-id","type":"relay","timestamp":1700000000000,"payload":{"connectionId":"c1","targetDeviceId":"d-X","counter":3,"ciphertext":"AAAA"}}"#;

    #[test]
    fn control_frame_fixed_vector() {
        let frame = Envelope {
            v: 1,
            id: "fixed-id".into(),
            kind: "relay".into(),
            timestamp: 1_700_000_000_000,
            payload: serde_json::json!({
                "connectionId": "c1",
                "targetDeviceId": "d-X",
                "counter": 3,
                "ciphertext": "AAAA"
            }),
        };
        let encoded = frame.encode_control(MAX_RELAY_FRAME_BYTES).unwrap();
        assert_eq!(encoded, FIXED_JSON);
        let decoded = Envelope::decode_control(FIXED_JSON, MAX_RELAY_FRAME_BYTES).unwrap();
        assert_eq!(decoded, frame);
    }

    #[test]
    fn control_frame_rejects_unknown_type() {
        let bad = r#"{"v":1,"id":"x","type":"nope","timestamp":1,"payload":{}}"#;
        assert!(Envelope::decode_control(bad, MAX_CONTROL_FRAME_BYTES).is_err());
    }

    #[test]
    fn control_frame_rejects_bad_version() {
        let bad = r#"{"v":2,"id":"x","type":"ping","timestamp":1,"payload":{}}"#;
        assert!(Envelope::decode_control(bad, MAX_CONTROL_FRAME_BYTES).is_err());
    }

    #[test]
    fn control_frame_rejects_huge() {
        let big = serde_json::json!({ "text": "x".repeat(MAX_CONTROL_FRAME_BYTES) });
        let frame = Envelope::new("ping", big);
        assert!(frame.encode_control(MAX_CONTROL_FRAME_BYTES).is_err());
    }

    #[test]
    fn message_roundtrip() {
        let msg = rpc_request("bot", serde_json::json!({"endpoint": "state"}));
        let bytes = msg.encode_message().unwrap();
        let back = Envelope::decode_message(&bytes).unwrap();
        assert_eq!(back.kind, "rpc.request");
        assert_eq!(back.payload["method"], "bot");
    }
}
