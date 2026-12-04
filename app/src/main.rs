//! win-dev — DS Bot をリレーサーバー経由で操作する CLI クライアント。
//!
//! DS Bot 純正スマホアプリと同じリンクプロトコル（v1, Noise IK）を話す。
//! 第 1 段は通信の中身と CLI。Raycast 風ランチャーは第 2 段で GUI にする。

mod autostart;
mod bot;
mod cards;
mod config;
mod error;
mod fragment;
mod frames;
mod gui;
mod history;
mod launcher;
mod link;
mod markdown;
mod noise;
mod qr;
mod rpc;
mod uri;
mod util;
mod watcher;
mod worker;

use anyhow::{bail, Context, Result};
use bot::{BotClient, BotSummary};
use clap::{Parser, Subcommand};
use config::HostInfo;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "win-dev",
    version,
    about = "DS Bot をリモートから操作するランチャー（GUI + CLI, relay link protocol v1）",
    long_about = "引数なしで起動すると GUI（Raycast 風ランチャー）。サブコマンド付きなら従来の CLI。"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// ペアリング URI でこの端末をホストに登録する
    Pair {
        /// dsbot://pair?... の URI（--qr / --clipboard を使うときは省略）
        uri: Option<String>,
        /// QR コード画像のパスから読み取る
        #[arg(long, value_name = "PATH")]
        qr: Option<std::path::PathBuf>,
        /// クリップボードの画像から読み取る
        #[arg(long)]
        clipboard: bool,
    },
    /// 接続して Bot 一覧と状態を表示する
    Status,
    /// OS ログイン時の自動起動（on/off/status）
    Autostart {
        /// on / off / status
        #[arg(default_value = "status")]
        action: String,
    },
    /// 指示文を送り、返信を待って表示する
    Send {
        /// 送信先の Bot 名（既定: 総指揮）
        #[arg(long, default_value = "総指揮")]
        to: String,
        /// 送信だけして返信を待たない
        #[arg(long)]
        no_wait: bool,
        /// 返信を待つ秒数
        #[arg(long, default_value_t = 300)]
        timeout: u64,
        /// 指示文（複数語は空白で連結される。`-` で始まる語は `--` の後ろに置く）
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    // rustls 0.23 はプロセス既定の暗号プロバイダを要求する。明示的に入れておく。
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cli = Cli::parse();
    match cli.command {
        Some(Command::Pair { uri, qr, clipboard }) => pair(uri, qr, clipboard).await,
        Some(Command::Autostart { action }) => autostart_command(&action),
        Some(Command::Status) => status().await,
        Some(Command::Send {
            to,
            no_wait,
            timeout,
            text,
        }) => send(&to, &text.join(" "), no_wait, Duration::from_secs(timeout)).await,
        None => gui::run(),
    }
}

async fn pair(
    uri: Option<String>,
    qr_path: Option<std::path::PathBuf>,
    clipboard: bool,
) -> Result<()> {
    let resolved = if let Some(path) = qr_path {
        println!("QR を読み取ります: {}", path.display());
        qr::uri_from_file(&path)?
    } else if clipboard {
        println!("クリップボードの QR を読み取ります");
        qr::uri_from_clipboard()?
    } else if let Some(text) = uri {
        if text.starts_with("dsbot:") {
            text
        } else {
            bail!("ペアリング URI が dsbot://pair?... ではありません: {text}");
        }
    } else {
        bail!("pair には URI、--qr <画像パス>、--clipboard のいずれかを渡してください");
    };
    let offer = uri::parse_pairing_uri(&resolved)?;
    let mut stored = config::load()?;
    config::ensure_identity(&mut stored)?;

    let host = HostInfo {
        server: offer.server.clone(),
        device_id: offer.host_device_id.clone(),
        identity_key: offer.host_key.clone(),
        name: offer.name.clone(),
    };
    // まだ保存していないホストへ、ペアリングコード付きで接続する。
    let mut trial = stored.clone();
    trial.host = Some(host.clone());
    trial.paired_at = None;

    let client = BotClient::connect(&trial, Some(&offer.code), Duration::from_secs(30))
        .await
        .with_context(|| "pairing failed")?;
    let state = client.state().await.with_context(|| {
        "the handshake finished but the host did not answer state"
    })?;
    let bots = BotClient::bots(&state);
    let remote_name = client
        .remote_hello
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(&host.name);

    config::mark_paired(&mut stored, host.clone())?;

    println!("paired");
    println!("  host:   {} ({})", remote_name, host.device_id);
    println!("  server: {}", util::mask_server(&host.server));
    println!(
        "  this device: {}",
        stored.identity.as_ref().map(|id| id.device_id.as_str()).unwrap_or("-")
    );
    println!("  bots:   {}", bots.len());
    for bot in &bots {
        println!("    - {}", bot.name);
    }
    Ok(())
}

fn autostart_command(action: &str) -> Result<()> {
    match action {
        "on" | "enable" => {
            autostart::apply(true)?;
            println!("autostart: on");
        }
        "off" | "disable" => {
            autostart::apply(false)?;
            println!("autostart: off");
        }
        "status" => {
            let enabled = autostart::is_enabled()?;
            println!("autostart: {}", if enabled { "on" } else { "off" });
        }
        other => anyhow::bail!("autostart には on / off / status のいずれかを渡してください: {other}"),
    }
    Ok(())
}

async fn status() -> Result<()> {
    let stored = config::load()?;
    if stored.host.is_none() {
        bail!("this device is not paired. Run `win-dev pair <dsbot://...>` first");
    }
    let host = stored.host.as_ref().expect("checked above");
    let client = BotClient::connect(&stored, None, Duration::from_secs(30)).await?;
    let state = client.state().await?;
    let bots = BotClient::bots(&state);

    let remote_name = client
        .remote_hello
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(if host.name.is_empty() { "-" } else { &host.name });
    println!("connected");
    println!("  host:   {} ({})", remote_name, host.device_id);
    println!("  server: {}", util::mask_server(&host.server));
    println!(
        "  revision: {}",
        state.get("revision").and_then(|v| v.as_u64()).map(|v| v.to_string()).unwrap_or_else(|| "-".into())
    );
    println!("  bots ({}):", bots.len());
    for bot in &bots {
        println!(
            "    {} {} ({}){}{}",
            if bot.busy { "*" } else { "-" },
            bot.name,
            bot.id,
            bot.model
                .as_deref()
                .map(|model| format!(" model={model}"))
                .unwrap_or_default(),
            if bot.busy { " busy" } else { "" }
        );
    }
    Ok(())
}

async fn send(to: &str, text: &str, no_wait: bool, timeout: Duration) -> Result<()> {
    if text.trim().is_empty() {
        bail!("nothing to send");
    }
    let stored = config::load()?;
    if stored.host.is_none() {
        bail!("this device is not paired. Run `win-dev pair <dsbot://...>` first");
    }
    let client = BotClient::connect(&stored, None, Duration::from_secs(30)).await?;
    let state = client.state().await?;
    let bots = BotClient::bots(&state);
    let bot = resolve_bot(&bots, to)?;

    // 送信前の会話位置を控えておく（返信の検出に使う）。
    let baseline = match client.chat(&bot.id, None).await {
        Ok(page) => bot::item_count(&page),
        Err(_) => 0,
    };

    client.send(&bot.session_id, text).await?;
    println!("sent to {} ({})", bot.name, bot.id);

    if no_wait {
        return Ok(());
    }
    match bot::wait_for_reply(&client, bot, baseline, timeout).await {
        Ok(reply) => {
            println!("--- reply ---");
            println!("{reply}");
            Ok(())
        }
        Err(error) => {
            eprintln!("warning: {error}");
            std::process::exit(3);
        }
    }
}

fn resolve_bot<'a>(bots: &'a [BotSummary], name: &str) -> Result<&'a BotSummary> {
    if let Some(bot) = BotClient::find_bot(bots, name) {
        return Ok(bot);
    }
    if let Some(bot) = bots.iter().find(|bot| bot.id == name || bot.session_id == name) {
        return Ok(bot);
    }
    let names: Vec<&str> = bots.iter().map(|bot| bot.name.as_str()).collect();
    bail!(
        "no Bot named {name}. Available: {}",
        if names.is_empty() {
            "(none)".to_string()
        } else {
            names.join(", ")
        }
    );
}
