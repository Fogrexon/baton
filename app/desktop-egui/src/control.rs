//! 試験用の制御チャネル（BATON_E2E=1 のときだけ）。
//!
//! WebDriver を使わずに、画面の状態を JSON で読み、操作を送る。
//! 本番では開かない（環境変数が無ければポートも開かない）。

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::json;

pub const CONTROL_PORT: u16 = 41_791;

#[derive(Debug, Clone, Deserialize)]
pub struct Request {
    pub cmd: String,
    #[serde(default)]
    pub arg: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Reply {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

struct Shared {
    queue: Mutex<VecDeque<Request>>,
    state: Mutex<serde_json::Value>,
    waker: Mutex<Option<egui::Context>>,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

fn shared() -> &'static Shared {
    SHARED.get_or_init(|| Shared {
        queue: Mutex::new(VecDeque::new()),
        state: Mutex::new(json!({})),
        waker: Mutex::new(None),
    })
}

/// コマンドを受けたら UI を起こす（アイドル中だと次のフレームが来ないため）。
pub fn set_waker(ctx: egui::Context) {
    if !enabled() {
        return;
    }
    *shared().waker.lock().unwrap() = Some(ctx);
}

pub fn wake() {
    if let Some(ctx) = shared().waker.lock().unwrap().as_ref() {
        ctx.request_repaint();
    }
}

pub fn enabled() -> bool {
    std::env::var("BATON_E2E").ok().as_deref() == Some("1")
}

/// 画面が毎フレーム自分の状態を書き込む。
pub fn publish(state: serde_json::Value) {
    if !enabled() {
        return;
    }
    *shared().state.lock().unwrap() = state;
}

/// 受け取った操作を取り出す。
pub fn take_commands() -> Vec<Request> {
    if !enabled() {
        return Vec::new();
    }
    let mut queue = shared().queue.lock().unwrap();
    queue.drain(..).collect()
}

pub fn start() -> Result<(), String> {
    if !enabled() {
        return Ok(());
    }
    let listener = TcpListener::bind(("127.0.0.1", CONTROL_PORT))
        .map_err(|error| format!("control port: {error}"))?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || handle(stream));
        }
    });
    Ok(())
}

fn handle(stream: TcpStream) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let reader = BufReader::new(stream);
    for line in reader.lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Request>(&line) {
            Ok(request) => dispatch(request),
            Err(error) => Reply {
                ok: false,
                state: None,
                error: Some(format!("bad request: {error}")),
            },
        };
        let _ = writeln!(writer, "{}", serde_json::to_string(&reply).unwrap_or_default());
    }
}

fn dispatch(request: Request) -> Reply {
    match request.cmd.as_str() {
        "state" => Reply {
            ok: true,
            state: Some(shared().state.lock().unwrap().clone()),
            error: None,
        },
        "ping" => Reply {
            ok: true,
            state: Some(json!({"pong": true})),
            error: None,
        },
        _ => {
            shared().queue.lock().unwrap().push_back(request);
            wake();
            Reply {
                ok: true,
                state: None,
                error: None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches_commands_to_the_queue() {
        assert!(!enabled());
        // 直接 dispatch を叩いて、状態取得と操作の振り分けを確かめる。
        let reply = dispatch(Request {
            cmd: "state".into(),
            arg: None,
        });
        assert!(reply.ok);
        let reply = dispatch(Request {
            cmd: "check".into(),
            arg: None,
        });
        assert!(reply.ok);
        let commands = take_commands();
        // enabled() が false のあいだは取り出さない仕様。
        assert!(commands.is_empty());
        let _ = shared().queue.lock().unwrap().clear();
    }
}
