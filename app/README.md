# app — win-dev 0.1.0（DS Bot リモートクライアント）

DS Bot をリレーサーバー経由で操作するクライアント。純正スマホアプリと同じ
リンクプロトコル（v1, Noise IK）を話し、ペアリングしたホストの任意の Bot に
指示文を送って返信を受け取る。第 1 段は通信の中身と CLI（Raycast 風 GUI は第 2 段）。

プロトコルと設計の詳細は [PROTOCOL.md](PROTOCOL.md)。

## 使い方

```sh
# 1. ペアリング（ホスト側で払い出した URI / QR）
win-dev pair "dsbot://pair?v=1&server=...&host=...&key=...&code=...&name=..."

# 2. 接続して Bot 一覧と状態
win-dev status

# 3. 指示を送って返信を待つ（既定の宛先は「総指揮」）
win-dev send "collect today's status"
win-dev send --to 秘書 --no-wait "just log this"
```

出力例:

```
$ win-dev status
connected
  host:   mock-host (d-Oi67GB_yyE6Xa5XkLe27Fg)
  server: ws://127.0.0.1:8101/***/v1/link
  revision: 7
  bots (2):
    - 総指揮 (bot-main) model=deepseek-flash
    - 秘書 (bot-secretary) model=glm-flash
```

終了コード: 0 成功 / 1 エラー / 3 返信待ちのタイムアウト。

## 構成

```
app/
├─ Cargo.toml / Cargo.lock   # bin "win-dev" 0.1.0（依存は crates.io のみ）
├─ src/
│  ├─ main.rs       # CLI（clap）: pair / status / send
│  ├─ config.rs     # 端末鍵とペアリング情報（0600, dirs）
│  ├─ uri.rs        # dsbot://pair?... の解析・生成
│  ├─ frames.rs     # 制御フレーム / RPC メッセージ
│  ├─ fragment.rs   # 48 KiB 分割・再組立て（SecureMessageCodec）
│  ├─ noise.rs      # Noise IK（snow）
│  ├─ link.rs       # リレー接続（tokio-tungstenite / rustls）
│  ├─ rpc.rs        # RPC クライアント
│  ├─ bot.rs        # `bot` RPC（state / send / chat）
│  └─ error.rs      # code 付きリモートエラー
├─ PROTOCOL.md
└─ dist/            # ビルド済み成果物（ローカル確認用、CI の配布物とは別）
```

暗号は自作せず `snow`（Noise_IK_25519_ChaChaPoly_SHA256）、WebSocket は
`tokio-tungstenite`（rustls）を使う。

## ビルド

```sh
cargo build --release --locked                                   # ホスト向け
cargo build --release --locked --target x86_64-pc-windows-gnu    # Windows(gnu)
cargo test --release                                             # 固定ベクトル含む
```

ツールチェーン: rustc 1.100.1（edition 2021, rust-version 1.80）。
CI（`.github/workflows/release.yml`）は `v*` タグで linux / windows / macos(2 arch) を
ビルドし Release に添付する。

## 0.0.x からの置換記録

- 0.0.1 の Python `hello.py` は削除した（役割終了。履歴は git の v0.0.1〜v0.0.3 タグに残る）。
- 出力は「Hello, Windows!」から CLI（`--version` / `pair` / `status` / `send`）に変わった。
- CI のスモークテストは hello 文字列の一致から `win-dev --version` の一致に変更した。

## 試験

`test/link/`（リポジトリ外・.gitignore 済み）に相互接続試験の一式がある。

- 使い捨て Pod に Node 20 + `ws` を入れ、リレー（dsh-relay と同ソース）と
  link.js の `HostLink` による模擬ホスト（state/send/chat の固定応答）を立てる。
- `win-dev pair` → `status` → `send`（短文・90 KiB の分割）→ 返信受信、
  未ペアリング鍵の `NOT_PAIRED` 拒否まで実測する。

固定ベクトル（deviceId / prologue / ペアリング URI / 制御フレーム JSON / 分割ヘッダ）は
link.js が出力した値を `cargo test` に埋め込んである。
