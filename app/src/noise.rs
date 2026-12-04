//! Noise IK（X25519 / ChaChaPoly / SHA256）の薄いラッパ。link.js の `NoiseIkSession` と同じ手順。
//!
//! 暗号は自作せず snow に任せる。role は本クライアント = initiator。

use anyhow::{bail, Context, Result};
use base64::Engine;
use snow::{Builder, HandshakeState, TransportState};

use crate::util::B64;

pub const NOISE_PARAMS: &str = "Noise_IK_25519_ChaChaPoly_SHA256";

pub struct NoiseSession {
    handshake: Option<HandshakeState>,
    transport: Option<TransportState>,
    expected_remote: Vec<u8>,
}

impl NoiseSession {
    pub fn initiator(
        local_private: &[u8],
        remote_public: &[u8],
        prologue: &[u8],
    ) -> Result<Self> {
        if local_private.len() != 32 {
            bail!("INVALID_KEY: local private key must be 32 bytes");
        }
        if remote_public.len() != 32 {
            bail!("INVALID_KEY: remote public key must be 32 bytes");
        }
        let params = NOISE_PARAMS
            .parse()
            .map_err(|_| anyhow::anyhow!("the Noise suite is unknown"))?;
        let handshake = Builder::new(params)
            .local_private_key(local_private)
            .remote_public_key(remote_public)
            .prologue(prologue)
            .build_initiator()
            .context("build the Noise initiator")?;
        Ok(Self {
            handshake: Some(handshake),
            transport: None,
            expected_remote: remote_public.to_vec(),
        })
    }

    pub fn is_complete(&self) -> bool {
        self.transport.is_some()
    }

    pub fn write_handshake(&mut self, payload: &[u8]) -> Result<Vec<u8>> {
        let handshake = self
            .handshake
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("NOISE_ALREADY_READY"))?;
        let mut buffer = vec![0u8; payload.len() + 1280];
        let written = handshake
            .write_message(payload, &mut buffer)
            .context("write Noise handshake")?;
        buffer.truncate(written);
        Ok(buffer)
    }

    pub fn read_handshake(&mut self, message: &[u8]) -> Result<Vec<u8>> {
        let handshake = self
            .handshake
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("NOISE_ALREADY_READY"))?;
        let mut buffer = vec![0u8; message.len() + 1280];
        let written = handshake
            .read_message(message, &mut buffer)
            .context("read Noise handshake")?;
        buffer.truncate(written);
        if handshake.is_handshake_finished() {
            let remote = handshake
                .get_remote_static()
                .ok_or_else(|| anyhow::anyhow!("NOISE_NOT_READY"))?
                .to_vec();
            if remote != self.expected_remote {
                self.handshake = None;
                bail!("PEER_IDENTITY_MISMATCH: the peer key does not match the paired key");
            }
            let finished = self.handshake.take().expect("handshake present");
            self.transport = Some(
                finished
                    .into_transport_mode()
                    .context("switch the Noise session to transport mode")?,
            );
        }
        Ok(buffer)
    }

    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let transport = self
            .transport
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("NOISE_NOT_READY"))?;
        let mut buffer = vec![0u8; plaintext.len() + 64];
        let written = transport
            .write_message(plaintext, &mut buffer)
            .context("encrypt")?;
        buffer.truncate(written);
        Ok(buffer)
    }

    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>> {
        let transport = self
            .transport
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("NOISE_NOT_READY"))?;
        let mut buffer = vec![0u8; ciphertext.len() + 64];
        let written = transport
            .read_message(ciphertext, &mut buffer)
            .context("decrypt")?;
        buffer.truncate(written);
        Ok(buffer)
    }
}

/// 新しい端末鍵ペア（base64url の秘密鍵・公開鍵）。
pub fn generate_identity() -> Result<(String, String)> {
    let params = NOISE_PARAMS
        .parse()
        .map_err(|_| anyhow::anyhow!("the Noise suite is unknown"))?;
    let keypair = Builder::new(params)
        .generate_keypair()
        .context("generate an X25519 keypair")?;
    Ok((B64.encode(&keypair.private), B64.encode(&keypair.public)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// initiator と responder をこのモジュール自身で往復させ、平文が戻ることを確認する。
    #[test]
    fn handshake_and_transport_roundtrip() {
        let params = NOISE_PARAMS.parse().unwrap();
        let builder = Builder::new(params);
        let host = builder.generate_keypair().unwrap();
        let phone = builder.generate_keypair().unwrap();
        let prologue = crate::util::noise_prologue("conn-1", "d-HOST", "d-CLIENT");

        let mut initiator =
            NoiseSession::initiator(&phone.private, &host.public, &prologue).unwrap();
        let responder_params = NOISE_PARAMS.parse().unwrap();
        let mut responder = Builder::new(responder_params)
            .local_private_key(&host.private)
            .prologue(&prologue)
            .build_responder()
            .unwrap();

        let msg1 = initiator.write_handshake(b"hello-from-phone").unwrap();
        let mut buf = vec![0u8; msg1.len() + 1280];
        let n = responder.read_message(&msg1, &mut buf).unwrap();
        assert_eq!(&buf[..n], b"hello-from-phone");
        let msg2 = {
            let mut out = vec![0u8; 1280];
            let n = responder.write_message(b"hello-from-host", &mut out).unwrap();
            out.truncate(n);
            out
        };
        let got = initiator.read_handshake(&msg2).unwrap();
        assert_eq!(got, b"hello-from-host");
        assert!(initiator.is_complete());

        let mut host_transport = responder.into_transport_mode().unwrap();
        let cipher = initiator.encrypt(b"secret payload").unwrap();
        let mut buf = vec![0u8; cipher.len() + 64];
        let n = host_transport.read_message(&cipher, &mut buf).unwrap();
        assert_eq!(&buf[..n], b"secret payload");
    }

    #[test]
    fn rejects_wrong_remote_key() {
        let params = NOISE_PARAMS.parse().unwrap();
        let builder = Builder::new(params);
        let host = builder.generate_keypair().unwrap();
        let other = builder.generate_keypair().unwrap();
        let phone = builder.generate_keypair().unwrap();
        let prologue = crate::util::noise_prologue("c", "d-H", "d-C");
        let mut initiator = NoiseSession::initiator(&phone.private, &other.public, &prologue).unwrap();

        let mut responder = Builder::new(NOISE_PARAMS.parse().unwrap())
            .local_private_key(&host.private)
            .prologue(&prologue)
            .build_responder()
            .unwrap();
        let msg1 = initiator.write_handshake(b"").unwrap();
        // 相手の静的鍵を取り違えていると、IK の 1 通目を responder が復号できずに落ちる。
        let mut buf = vec![0u8; 2048];
        assert!(responder.read_message(&msg1, &mut buf).is_err());
    }
}
