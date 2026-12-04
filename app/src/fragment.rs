//! 大きい平文の分割・再組立て（link.js の `SecureMessageCodec` と同じ形式）。
//!
//! ヘッダ 17 バイト: magic `DSBF`(4) / version(1) / messageId(u32 BE) /
//! index(u16 BE) / total(u16 BE) / totalBytes(u32 BE)。

use anyhow::{bail, Result};
use std::collections::HashMap;

pub const CHUNK_BYTES: usize = 48 * 1024;
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
pub const HEADER_BYTES: usize = 17;
pub const MAGIC: [u8; 4] = [0x44, 0x53, 0x42, 0x46]; // "DSBF"
pub const VERSION: u8 = 1;
const MAX_IN_FLIGHT: usize = 8;

pub struct SecureMessageCodec {
    next_message_id: u32,
    assemblies: HashMap<u32, Assembly>,
}

struct Assembly {
    total: u16,
    total_bytes: u32,
    received_bytes: usize,
    received_chunks: usize,
    chunks: Vec<u8>,
}

impl Default for SecureMessageCodec {
    fn default() -> Self {
        Self::new()
    }
}

impl SecureMessageCodec {
    pub fn new() -> Self {
        Self {
            next_message_id: 1,
            assemblies: HashMap::new(),
        }
    }

    /// 平文をフレーム列にする。CHUNK_BYTES 以下ならそのまま 1 フレーム。
    pub fn encode(&mut self, message: &[u8]) -> Result<Vec<Vec<u8>>> {
        if message.len() > MAX_MESSAGE_BYTES {
            bail!("secure message exceeds the reassembly limit");
        }
        if message.len() <= CHUNK_BYTES {
            return Ok(vec![message.to_vec()]);
        }
        let message_id = self.next_message_id;
        self.next_message_id = if message_id == u32::MAX { 1 } else { message_id + 1 };
        let total = message.len().div_ceil(CHUNK_BYTES);
        if total > u16::MAX as usize {
            bail!("secure message needs too many fragments");
        }
        let mut frames = Vec::with_capacity(total);
        for index in 0..total {
            let start = index * CHUNK_BYTES;
            let end = (start + CHUNK_BYTES).min(message.len());
            let mut frame = Vec::with_capacity(HEADER_BYTES + (end - start));
            frame.extend_from_slice(&MAGIC);
            frame.push(VERSION);
            frame.extend_from_slice(&message_id.to_be_bytes());
            frame.extend_from_slice(&(index as u16).to_be_bytes());
            frame.extend_from_slice(&(total as u16).to_be_bytes());
            frame.extend_from_slice(&(message.len() as u32).to_be_bytes());
            frame.extend_from_slice(&message[start..end]);
            frames.push(frame);
        }
        Ok(frames)
    }

    /// フレームを受け取り、分割されていれば組み立てる。完成前は `None`。
    pub fn decode(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>> {
        if !is_fragment(frame) {
            return Ok(Some(frame.to_vec()));
        }
        if frame.len() < HEADER_BYTES || frame[4] != VERSION {
            bail!("secure fragment header is invalid");
        }
        let message_id = u32::from_be_bytes([frame[5], frame[6], frame[7], frame[8]]);
        let index = u16::from_be_bytes([frame[9], frame[10]]);
        let total = u16::from_be_bytes([frame[11], frame[12]]);
        let total_bytes = u32::from_be_bytes([frame[13], frame[14], frame[15], frame[16]]);
        let total_bytes_usize = total_bytes as usize;
        if message_id == 0
            || total < 2
            || index >= total
            || total_bytes_usize <= CHUNK_BYTES
            || total_bytes_usize > MAX_MESSAGE_BYTES
            || total as usize != total_bytes_usize.div_ceil(CHUNK_BYTES)
        {
            bail!("secure fragment metadata is invalid");
        }
        let expected = CHUNK_BYTES.min(total_bytes_usize - index as usize * CHUNK_BYTES);
        let chunk = &frame[HEADER_BYTES..];
        if chunk.len() != expected {
            bail!("secure fragment length is invalid");
        }
        if !self.assemblies.contains_key(&message_id) {
            if index != 0 || self.assemblies.len() >= MAX_IN_FLIGHT {
                bail!("secure fragment sequence is invalid");
            }
            self.assemblies.insert(
                message_id,
                Assembly {
                    total,
                    total_bytes,
                    received_bytes: 0,
                    received_chunks: 0,
                    chunks: Vec::with_capacity(total_bytes_usize),
                },
            );
        }
        let assembly = self.assemblies.get_mut(&message_id).expect("just inserted");
        if assembly.total != total
            || assembly.total_bytes != total_bytes
            || assembly.received_chunks != index as usize
        {
            self.assemblies.remove(&message_id);
            bail!("secure fragment sequence is invalid");
        }
        assembly.chunks.extend_from_slice(chunk);
        assembly.received_bytes += chunk.len();
        assembly.received_chunks += 1;
        if assembly.received_chunks < total as usize {
            return Ok(None);
        }
        let assembly = self.assemblies.remove(&message_id).expect("present");
        if assembly.received_bytes != total_bytes_usize {
            bail!("secure message length is invalid");
        }
        Ok(Some(assembly.chunks))
    }

    #[allow(dead_code)] // 第 2 段の GUI が接続を使い回すときに呼ぶ
    pub fn reset(&mut self) {
        self.next_message_id = 1;
        self.assemblies.clear();
    }
}

pub fn is_fragment(frame: &[u8]) -> bool {
    frame.len() >= MAGIC.len() && frame[..MAGIC.len()] == MAGIC
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn small_message_is_single_frame() {
        let mut codec = SecureMessageCodec::new();
        let frames = codec.encode(b"hello").unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0], b"hello");
    }

    #[test]
    fn fragment_fixed_vectors_from_link_js() {
        // link.js: 100000 バイト（i % 251）を encode した結果。
        let mut big = vec![0u8; 100_000];
        for (i, byte) in big.iter_mut().enumerate() {
            *byte = (i % 251) as u8;
        }
        let mut codec = SecureMessageCodec::new();
        let frames = codec.encode(&big).unwrap();
        assert_eq!(frames.len(), 3, "link.js と同じ 3 分割");
        assert_eq!(frames[0].len(), 49169);
        assert_eq!(frames[2].len(), 1713);
        assert_eq!(
            hex(&frames[0][..32]),
            "44534246010000000100000003000186a0000102030405060708090a0b0c0d0e"
        );
        assert_eq!(
            hex(&frames[2][..HEADER_BYTES]),
            "44534246010000000100020003000186a0"
        );

        let mut decoder = SecureMessageCodec::new();
        let mut out = None;
        for frame in &frames {
            if let Some(done) = decoder.decode(frame).unwrap() {
                out = Some(done);
            }
        }
        assert_eq!(out.unwrap(), big);
    }

    #[test]
    fn rejects_out_of_order_fragments() {
        let mut big = vec![7u8; CHUNK_BYTES * 2 + 10];
        big[0] = 1;
        let mut codec = SecureMessageCodec::new();
        let frames = codec.encode(&big).unwrap();
        let mut decoder = SecureMessageCodec::new();
        assert!(decoder.decode(&frames[1]).is_err());
    }

    #[test]
    fn rejects_truncated_chunk() {
        let mut codec = SecureMessageCodec::new();
        let frames = codec.encode(&vec![3u8; CHUNK_BYTES + 5]).unwrap();
        let mut decoder = SecureMessageCodec::new();
        let mut short = frames[0].clone();
        short.pop();
        assert!(decoder.decode(&short).is_err());
    }
}
