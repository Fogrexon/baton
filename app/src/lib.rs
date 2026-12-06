//! Baton — DS Bot をリレーサーバー経由で操作するランチャー。
//!
//! プロトコル（リンク v1 / Noise IK / RPC）と、その上の処理（ペアリング・送信・
//! 回答カード・履歴・設定・QR）をまとめたライブラリ。CLI と Tauri の GUI が共有する。

pub mod autostart;
pub mod bot;
pub mod cards;
pub mod cli;
#[cfg(windows)]
pub mod clipboard_win;
pub mod config;
pub mod dib;
pub mod error;
pub mod fragment;
pub mod frames;
pub mod history;
pub mod lang;
pub mod launcher;
pub mod link;
pub mod markdown;
pub mod messages;
pub mod noise;
pub mod qr;
pub mod rpc;
pub mod uri;
pub mod util;
pub mod watcher;
pub mod worker;

/// rustls 0.23 が要求するプロセス既定の暗号プロバイダを入れる（二重呼び出しは無視）。
pub fn install_crypto_provider() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}
