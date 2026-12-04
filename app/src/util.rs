//! 小さな共通ユーティリティ。base64url、deviceId、乱数 ID、時刻。

use anyhow::{bail, Result};
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

/// link.js の `toBase64Url` / `fromBase64Url` と同じ URL-safe・パディング無し。
pub const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 制御フレームの `id`。link.js は `crypto.randomUUID()`、ここでは同じ長さの hex。
pub fn random_id() -> String {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `deviceIdFor(publicKey)`: `d-` + base64url(sha256(pubkey)[..16])
pub fn device_id_for(public_key_b64: &str) -> Result<String> {
    let key = B64
        .decode(public_key_b64)
        .map_err(|_| anyhow::anyhow!("X25519 public key is not base64url"))?;
    if key.len() != 32 {
        bail!("X25519 public keys must be 32 bytes");
    }
    let digest = Sha256::digest(&key);
    Ok(format!("d-{}", B64.encode(&digest[..16])))
}

/// Noise prologue。link.js の `createNoisePrologue` とバイト一致させる。
pub fn noise_prologue(connection_id: &str, host_device_id: &str, client_device_id: &str) -> Vec<u8> {
    format!("DS-BOT-LINK\0v=1\0connection={connection_id}\0host={host_device_id}\0client={client_device_id}")
        .into_bytes()
}

/// ログに出す用にサーバ URL のパス秘密を伏せる（`/<secret>/v1/link` → `/***/v1/link`）。
pub fn mask_server(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return "<invalid url>".to_string();
    };
    let scheme = parsed.scheme();
    let host = parsed.host_str().unwrap_or("");
    let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    let segments: Vec<&str> = parsed.path_segments().map(|s| s.collect()).unwrap_or_default();
    let path = match segments.len() {
        0 => String::new(),
        1 => format!("/{}", segments[0]),
        n => {
            let tail = segments[n - 2..].join("/");
            format!("/***/{tail}")
        }
    };
    format!("{scheme}://{host}{port}{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    // 固定ベクトルは link.js（ds-bot の link.js, protocol v1）で生成した値。
    // priv = 0x01..0x20 の X25519 鍵ペア。
    const FIXED_PUB: &str = "B6N8vBQgk8i3VdwbEOhstCY3StFqqFPtC9_AsrhtHHw";
    const FIXED_DEVICE: &str = "d-qqj_9wO1CyKX9PbhNQj3JA";

    #[test]
    fn device_id_fixed_vector() {
        assert_eq!(device_id_for(FIXED_PUB).unwrap(), FIXED_DEVICE);
    }

    #[test]
    fn prologue_fixed_vector() {
        let bytes = noise_prologue("conn-abc", "d-HOST", "d-CLIENT");
        assert_eq!(
            bytes,
            b"DS-BOT-LINK\0v=1\0connection=conn-abc\0host=d-HOST\0client=d-CLIENT"
        );
        assert_eq!(
            hex(&bytes),
            "44532d424f542d4c494e4b00763d3100636f6e6e656374696f6e3d636f6e6e2d61626300686f73743d642d484f535400636c69656e743d642d434c49454e54"
        );
    }

    #[test]
    fn mask_server_hides_secret() {
        assert_eq!(
            mask_server("wss://relay.example/secret123/v1/link"),
            "wss://relay.example/***/v1/link"
        );
    }

    #[test]
    fn hex_helper() {
        assert_eq!(hex(b"\x00\xff"), "00ff");
    }

    pub fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
}
