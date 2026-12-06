//! CLI（pair / status / send / autostart）。GUI と同じライブラリを使う。

use anyhow::{bail, Context, Result};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use std::time::Duration;

use crate::bot::{self, BotClient, BotSummary};
use crate::config::{self, HostInfo};
use crate::util;
use crate::{autostart, lang, qr, uri};

#[derive(Parser)]
#[command(
    name = "baton",
    version,
    about = "DS Bot をリモートから操作するランチャー（GUI + CLI, relay link protocol v1）",
    long_about = "サブコマンド付きで起動すると CLI。引数なしはデスクトップ版（baton-desktop）が GUI を開きます。"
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
    /// 新しい版があるかを確認する（CLI 自身は自己更新しない）
    Update {
        /// 確認だけする（既定）
        #[arg(long, default_value_t = true)]
        check: bool,
    },
    /// 指示文を送り、返信を待って表示する
    Send {
        /// 送信先の Bot 名（必須）
        #[arg(long)]
        to: Option<String>,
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

/// --help を言語に合わせる。ja は derive の文言をそのまま使う。
fn localized_command() -> clap::Command {
    let mut command = Cli::command();
    if lang::current() == lang::Lang::Ja {
        return command;
    }
    command = command
        .about(lang::t("cli.about"))
        .long_about(lang::t("cli.long_about"));
    let names: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();
    for name in names {
        let about = match name.as_str() {
            "pair" => lang::t("cli.pair.about"),
            "status" => lang::t("cli.status.about"),
            "autostart" => lang::t("cli.autostart.about"),
            "update" => lang::t("cli.update.about"),
            "send" => lang::t("cli.send.about"),
            _ => continue,
        };
        let args: &[(&str, &str)] = match name.as_str() {
            "pair" => &[
                ("uri", "cli.pair.uri"),
                ("qr", "cli.pair.qr"),
                ("clipboard", "cli.pair.clipboard"),
            ],
            "autostart" => &[("action", "cli.autostart.action")],
            "update" => &[("check", "cli.update.check")],
            "send" => &[
                ("to", "cli.send.to"),
                ("no_wait", "cli.send.no_wait"),
                ("timeout", "cli.send.timeout"),
                ("text", "cli.send.text"),
            ],
            _ => &[],
        };
        if let Some(sub) = command.find_subcommand_mut(&name) {
            let mut updated = sub.clone().about(about);
            for (arg, key) in args {
                updated = updated.mut_arg(*arg, |arg| arg.help(lang::t(key)));
            }
            *sub = updated;
        }
    }
    command
}

fn parse_cli() -> Cli {
    let matches = localized_command().get_matches();
    Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit())
}

/// CLI を実行する。サブコマンドが無いときは `false` を返す（呼び出し側が GUI を開く）。
pub async fn run() -> Result<bool> {
    let cli = parse_cli();
    match cli.command {
        None => Ok(false),
        Some(Command::Pair { uri, qr, clipboard }) => {
            pair(uri, qr, clipboard).await?;
            Ok(true)
        }
        Some(Command::Autostart { action }) => {
            autostart_command(&action)?;
            Ok(true)
        }
        Some(Command::Status) => {
            status().await?;
            Ok(true)
        }
        Some(Command::Update { check: _ }) => {
            update_check().await?;
            Ok(true)
        }
        Some(Command::Send {
            to,
            no_wait,
            timeout,
            text,
        }) => {
            let Some(to) = to else {
                bail!("{}", lang::t("cli.send.to_required"));
            };
            send(&to, &text.join(" "), no_wait, Duration::from_secs(timeout)).await?;
            Ok(true)
        }
    }
}

pub async fn pair(uri: Option<String>, qr_path: Option<std::path::PathBuf>, clipboard: bool) -> Result<()> {
    let resolved = if let Some(path) = qr_path {
        println!("{}", lang::tf("cli.qr_reading", &[&path.display().to_string()]));
        qr::uri_from_file(&path)?
    } else if clipboard {
        println!("{}", lang::t("cli.clipboard_reading"));
        qr::uri_from_clipboard()?
    } else if let Some(text) = uri {
        if text.starts_with("dsbot:") {
            text
        } else {
            bail!("{}", lang::tf("cli.bad_uri", &[&text]));
        }
    } else {
        bail!("{}", lang::t("cli.pair_usage"));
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

    let client = match BotClient::connect(&trial, Some(&offer.code), Duration::from_secs(30)).await {
        Ok(client) => client,
        Err(error) => {
            // 期限切れ・使用済みコードでは DS Bot が拒否を返さずトンネルを切るため、
            // 「時間切れ」を分かりやすい案内に置き換える。
            let text = format!("{error:#}");
            if crate::messages::is_timeout(&text) {
                crate::messages::print_pairing_timeout();
                bail!("pairing failed (no answer from DS Bot)");
            }
            return Err(error).with_context(|| "pairing failed");
        }
    };
    let state = client
        .state()
        .await
        .with_context(|| "the handshake finished but the host did not answer state")?;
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
        stored
            .identity
            .as_ref()
            .map(|id| id.device_id.as_str())
            .unwrap_or("-")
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
        other => bail!("{}", lang::tf("cli.autostart_usage", &[other])),
    }
    Ok(())
}

pub async fn status() -> Result<()> {
    let stored = config::load()?;
    if stored.host.is_none() {
        bail!("{}", lang::t("cli.not_paired"));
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
        state
            .get("revision")
            .and_then(|v| v.as_u64())
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into())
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

pub async fn send(to: &str, text: &str, no_wait: bool, timeout: Duration) -> Result<()> {
    if text.trim().is_empty() {
        bail!("{}", lang::t("cli.nothing_to_send"));
    }
    let stored = config::load()?;
    if stored.host.is_none() {
        bail!("{}", lang::t("cli.not_paired"));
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

/// GitHub の latest.json を見て、新しい版があるかを表示する。
pub async fn update_check() -> Result<()> {
    let url = update_endpoint();
    println!("checking {url}");
    let text = fetch_text(&url).await?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .with_context(|| lang::t("cli.latest_json_unreadable"))?;
    let latest = value
        .get("version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("-");
    let current = env!("CARGO_PKG_VERSION");
    println!("current: {current}");
    println!("latest:  {latest}");
    if latest != current {
        println!("new version available: {latest}");
        println!("download: https://github.com/Fogrexon/baton/releases/latest");
    } else {
        println!("up to date");
    }
    Ok(())
}

/// 配信元。試験では BATON_E2E=1 と BATON_UPDATE_ENDPOINT の両方が要る。
fn update_endpoint() -> String {
    if std::env::var("BATON_E2E").ok().as_deref() == Some("1") {
        if let Ok(url) = std::env::var("BATON_UPDATE_ENDPOINT") {
            if !url.trim().is_empty() {
                return url;
            }
        }
    }
    "https://github.com/Fogrexon/baton/releases/latest/download/latest.json".to_string()
}

async fn fetch_text(url: &str) -> Result<String> {
    let url = url.to_string();
    tokio::task::spawn_blocking(move || -> Result<String> {
        let response = ureq::get(&url)
            .set("User-Agent", &format!("baton/{}", env!("CARGO_PKG_VERSION")))
            .set("Accept", "application/json")
            .call()
            .with_context(|| lang::tf("cli.fetch_failed", &[&url]))?;
        response.into_string().context(lang::t("cli.body_unreadable"))
    })
    .await
    .context(lang::t("cli.fetch_task_failed"))?
}

pub fn resolve_bot<'a>(bots: &'a [BotSummary], name: &str) -> Result<&'a BotSummary> {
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
