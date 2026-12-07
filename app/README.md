# app — win-dev 0.4.0（DS Bot ランチャー / Tauri v2 + React）

DS Bot をリレーサーバー経由で操作するクライアント。純正スマホアプリと同じ
リンクプロトコル（v1, Noise IK）を話し、ペアリングしたホストの任意の Bot に
指示文を送って返信を受け取る。

0.4.0 で GUI を egui から **Tauri v2 + React + TS + shadcn/ui** に載せ替えた。
Rust 側はライブラリ（`src/lib.rs`）に切り出し、CLI（`win-dev`）とデスクトップ（`desktop/`）が共有する。

プロトコルと設計の詳細は [PROTOCOL.md](PROTOCOL.md)。

## GUI（0.7.0 から egui。以下は 0.4.0 / Tauri 版の記録）

> GUI は v0.7.0 で **egui + eframe（Rust only）** に載せ替えた。現在の GUI は
> [app/desktop-egui](../desktop-egui/) で、ビルドは `cargo build` だけ（Tauri / npm は不要）。
> 以下の節は Tauri 版（〜v0.6.3）の記録。

```
win-dev-desktop    # GUI（常駐。グローバルホットキーで窓を出し入れ）
```

- フロント: `desktop/ui`（Vite + React + TypeScript + Tailwind + shadcn 風プリミティブ）
- ホットキー・トレイ・通知・自動起動・クリップボード・多重起動防止・ウィンドウ状態は
  Tauri 公式 plugin を使う
- ビルド（Tauri 版・〜v0.6.3）: `cd desktop/ui && npm ci && cd .. && npx tauri build`（`tauri.conf.json`）

- 既定のホットキーは **Alt+Space**。`~/.config/win-dev/config.json` の `hotkey` で変更できる
  （例 `"hotkey": "Ctrl+Shift+K"`。修飾キー + 1 キー）。
- 表示: 画面中央の 720x480 の窓（1 行入力＋結果リスト）。**Esc** で隠す。**Ctrl+Q** で終了。
- 入力の意味:

| 入力 | 動作 |
|---|---|
| 素の文 | 設定 `default_bot` の Bot へ送信（未設定なら送らずに案内） |
| `@Bot名 文` | その Bot へ送信（`@` の直後に補完候補が出る） |
| `status` | Bot 一覧と状態を表示 |
| `pair <dsbot://...>` | ペアリング（URI を直接指定） |
| `pair` | **クリップボードの画像から QR を読み取って**ペアリング |

- 送信すると結果リストに `→ Bot: 文` を出し、`chat` をポーリングして返信を表示する。
  返信時に窓が隠れていれば OS 通知を出す（notify-rust）。
- 返信は Markdown（見出し・箇条書き・番号付き・コードブロック・引用・`code`・**強調**・リンク）で描く。
- 入力欄で **↑/↓** を押すと過去の入力（最大 200 件、設定ディレクトリに 0600 で保存）を呼び出す。

### 質問カードへの回答（0.3.0）

Bot が `ask_user` で出した選択カードと `show_view` の確認カードは、窓の「回答待ち」に並ぶ。

- `ask_user` は選択肢をボタンで答える。**multiSelect は複数選んで送信**、`allowCustom` は自由記述でも答えられる。
- `show_view` は confirm / options / submit に加えて、**form**（fields: id/label/placeholder/value/multiline/readOnly と
  submitLabel/cancelLabel）と **inputs**（slider / number / choice / toggle）を窓内で編集して送信できる。
- 送信形式は本体 client と同じ: `{selected:[...]}` / `{confirmed:bool}` / `{}` / `{fields:{...}}` / キャンセルは
  `{canceled:true}`。入力があればどの action にも `{inputs:{...}}` を足す。
- 回答は `answer-question` / `view-reply` を 1 往復で送り、`state` を取り直してカードを更新する。

### 着信通知（0.3.0）

常駐中は 1 本の接続を使い回して `state` と `chat` を 10 秒ごとに読み、
**自分が送っていない Bot の発言**（`config.json` の `watch_bot` で指定。未設定なら監視しない）を
OS 通知する。窓が出ているときは結果リストに追記するだけ。

### 自動起動（0.3.0）

窓の右下のチェックボックス、または CLI で切り替える。

```
win-dev autostart status|on|off
```

Linux は `~/.config/autostart/win-dev.desktop`、macOS は LaunchAgent、Windows はスタートアップ登録。

### QR によるペアリング（0.2.1）

DS Bot 純正 GUI（設定 → Connect → Phone → Show QR code）は phone 用の情報を **QR でしか出さない**
（コードの有効期限は 5 分）。win-dev 側で QR を読めるようにしてある。

1. 純正 GUI の QR をスクリーンショットしてクリップボードにコピーする
2. win-dev の入力欄に `pair` とだけ打って Enter
3. クリップボードの画像を QR として読み、`dsbot://pair?...` を取り出してそのままペアリングする

- `dsbot://` 以外の文字列が `pair` に続く場合も、クリップボードの QR を読む。
- 失敗理由（画像なし / QR なし / dsbot URI でない / コード違い・5 分超過）は窓内に出る。
- **browser 種別の QR は拒否する**（state/send が制限されるため。phone 用の QR を使う）。

### OS ごとの対応

| 機能 | Linux (X11) | Windows | macOS |
|---|---|---|---|
| グローバルホットキー | ○（X11 のみ。Wayland 不可） | ○ | ○（アクセシビリティ許可が必要） |
| トレイアイコン（表示/終了） | **×（未対応。CLI とホットキーで操作）** | ○ | ○ |
| OS 通知 | ○（通知デーモンが必要） | ○ | ○ |

Linux のトレイは `libappindicator` を要求し CI の構成を重くするため、0.2.0 では無効にしている
（`Cargo.toml` の `tray-icon` を windows/macOS のターゲット依存にしている）。

## CLI

```sh
# 1. ペアリング（ホスト側で払い出した URI / QR）
win-dev pair "dsbot://pair?v=1&server=...&host=...&key=...&code=...&name=..."

# 2. 接続して Bot 一覧と状態
win-dev status

# 3. 指示を送って返信を待つ（--to で宛先を指定する）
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
│  ├─ main.rs       # 入口（引数なし = GUI、サブコマンド = CLI）
│  ├─ gui.rs        # Raycast 風ランチャー（eframe/egui, ホットキー, トレイ, 通知）
│  ├─ launcher.rs   # 入力解釈（素の文 / @Bot / status / pair）とホットキー表記
│  ├─ qr.rs         # QR 画像（クリップボード / ファイル）→ dsbot://pair URI
│  ├─ worker.rs     # GUI の裏で動く通信スレッド（送信・返信待ち・status）
│  ├─ bot.rs        # `bot` RPC（state / send / chat）
│  ├─ config.rs     # 端末鍵とペアリング情報（0600, dirs）
│  ├─ uri.rs        # dsbot://pair?... の解析・生成
│  ├─ frames.rs     # 制御フレーム / RPC メッセージ
│  ├─ fragment.rs   # 48 KiB 分割・再組立て（SecureMessageCodec）
│  ├─ noise.rs      # Noise IK（snow）
│  ├─ link.rs       # リレー接続（tokio-tungstenite / rustls）
│  ├─ rpc.rs        # RPC クライアント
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
cargo test --release                                             # 入力解釈・固定ベクトル含む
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
