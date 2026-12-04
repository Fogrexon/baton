# win-dev

DS Bot をリレー経由で遠隔操作する **Raycast 風ランチャー**（GUI + CLI）。
ペアリングした DS Bot ホストの任意の Bot に 1 行で指示を送り、返信・質問カードまでその場で扱う。

<!--
画面写真: v0.4.0 で GUI を Tauri v2 + React + shadcn/ui に載せ替えるため、現行 v0.3.x の写真は置かない。
v0.4.0 のリリース後に、この下へ差し替える:
  ![win-dev の画面](docs/screenshot.png)
-->

## できること

- グローバルホットキー（既定 `Alt+Space`）で窓を呼び出し、1 行入力で Bot に送信
- 返信を Markdown（見出し・リスト・コード・強調・リンク）で表示
- `@Bot名` で宛先を指定（`@` の直後に補完候補が出る）
- Bot が出した `ask_user` の選択カードと `show_view` の確認/フォーム/入力を窓内で回答
- 常駐して指定 Bot の新着を OS 通知（既定は「総指揮」）
- 自動起動（OS ログイン時）と CLI（`pair` / `status` / `send` / `autostart`）

通信は DS Bot 純正スマホアプリと同じリンクプロトコル（v1 / Noise IK）。
リレーは中身を復号できない。仕様は [app/PROTOCOL.md](app/PROTOCOL.md)。

## 動作環境

| OS | 成果物 | 備考 |
|---|---|---|
| Windows (x86_64) | `win-dev-windows-x86_64.exe` | 単体 exe。インストーラ不要 |
| macOS (Apple Silicon) | `win-dev-macos-aarch64` | 署名なし（下記の手順が必要） |
| macOS (Intel) | `win-dev-macos-x86_64` | 同上 |
| Linux (x86_64) | `win-dev-linux-x86_64` | **X11 のみ**（Wayland ではホットキーが効かない）。トレイ非対応 |

- 実行時に必要な追加パッケージはありません（単体バイナリ）。Linux は X11 と OpenGL のライブラリ
  （`libX11`・`libGL` など、通常のデスクトップ環境には入っています）が必要です。
- サーバー側（DS Bot ホスト）は常時アウトバウンド接続のみで、ポート開放は不要です。

## 入手

[Releases](https://github.com/Fogrexon/win-dev/releases/latest) から自分の OS のファイルを落とします。

| ファイル | 対象 |
|---|---|
| `win-dev-windows-x86_64.exe` | Windows (x86_64) |
| `win-dev-macos-aarch64` | macOS（Apple Silicon / `uname -m` が `arm64`） |
| `win-dev-macos-x86_64` | macOS（Intel / `uname -m` が `x86_64`） |
| `win-dev-linux-x86_64` | Linux (x86_64) |
| `SHA256SUMS` | 全成果物のハッシュ一覧 |

直接ダウンロード（常に最新）:

```text
https://github.com/Fogrexon/win-dev/releases/latest/download/<ファイル名>
```

ハッシュ確認:

```sh
# Linux
sha256sum -c SHA256SUMS --ignore-missing

# macOS
shasum -a 256 -c SHA256SUMS

# Windows (PowerShell)
(Get-FileHash .\win-dev-windows-x86_64.exe -Algorithm SHA256).Hash
```

## 初回起動

### Windows

1. `win-dev-windows-x86_64.exe` を任意のフォルダ（例 `%LOCALAPPDATA%\win-dev\`）に保存
2. ダブルクリック。SmartScreen の青い画面が出たら **「詳細情報」→「実行」**
3. 現行 v0.3.x はコンソールサブシステムのため、GUI と一緒に黒いコンソール窓も開きます（v0.4.0 の Tauri 化で解消される見込み）

ブロックが残る場合は PowerShell で:

```powershell
Unblock-File .\win-dev-windows-x86_64.exe
```

### macOS

```sh
# 1. Apple Silicon なら aarch64、Intel なら x86_64 を選ぶ
uname -m

# 2. 実行権限を付ける
chmod +x ./win-dev-macos-aarch64

# 3. Gatekeeper の隔離属性を外す（署名なしビルドのため必須）
xattr -d com.apple.quarantine ./win-dev-macos-aarch64

# 4. 起動
./win-dev-macos-aarch64
```

- 隔離属性を外さないと「開発元を確認できないため開けません」で止まります。
- ホットキーを使うには **システム設定 → プライバシーとセキュリティ → アクセシビリティ** で許可してください
  （許可しないと `Alt+Space` が効きません。窓を開いたまま使うことはできます）。
- 初回起動時に「バックグラウンドで開こうとしています」等の確認が出たら許可してください。

### Linux

```sh
chmod +x ./win-dev-linux-x86_64
./win-dev-linux-x86_64
```

- **X11 セッションで実行してください**（Wayland ではグローバルホットキーが登録できません）。
- トレイアイコンは非対応です。`Esc` で隠す / `Ctrl+Q` で終了、または CLI で操作します。

## ペアリング

スマホアプリと同じ手順で、ホストの DS Bot にこの端末を登録します。**QR コードの有効期限は 5 分**です。

1. DS Bot 側で **設定 → Connect → Phone → Show QR code** を開く
2. 表示された QR をスクリーンショットし、クリップボードにコピーする
3. win-dev を起動して `Alt+Space`（macOS は同じキー。効かない場合は窓を直接開く）
4. 入力欄に `pair` とだけ打って Enter

クリップボードの画像から QR を読み取り、`dsbot://pair?...` を取り出してそのままペアリングします。
`pair <dsbot://...>` のように URI を直接貼ってもかまいません。

- **Phone 用の QR を使ってください。** Browser 用の QR は拒否されます（state/send に制限があるため）。
- 失敗理由（画像がない / QR がない / 期限切れ / コード違い）は窓内に表示されます。
- CLI でも同じことができます:

```sh
win-dev pair --clipboard          # クリップボードの QR から
win-dev pair --qr ./code.png      # 画像ファイルから
win-dev pair "dsbot://pair?v=1&server=...&host=...&key=...&code=...&name=..."
```

## 入力の書き方

| 入力 | 動作 |
|---|---|
| 素の文 | 既定の Bot（**総指揮**）へ送信 |
| `@Bot名 文` | その Bot へ送信（`@` の直後に補完候補が出る） |
| `status` | Bot 一覧と接続状態を表示 |
| `pair` | クリップボードの QR からペアリング |
| `pair <dsbot://...>` | URI を直接指定してペアリング |

- 返信は結果リストに追記されます。窓が隠れているときは OS 通知が出ます。
- **↑ / ↓** で過去の入力（最大 200 件）を呼び出せます。
- **Esc** で窓を隠す、**Ctrl+Q**（macOS は ⌘Q）で終了。
- Bot が質問カードや確認カードを出したときは「回答待ち」に並び、ボタン/入力欄から回答できます。

> キー割り当てと画面構成は v0.4.0 の GUI 刷新で変わる可能性があります。変更後はこの表を更新します。

## CLI

```sh
win-dev                                  # GUI（引数なし）
win-dev --version                        # 版の表示
win-dev status                           # 接続して Bot 一覧と状態
win-dev send "今日の状況をまとめて"          # 既定の宛先は「総指揮」
win-dev send --to 秘書 --no-wait "控えておいて"
win-dev send --to 総指揮 --timeout 300 "長めの仕事"
win-dev autostart on|off|status           # OS ログイン時の自動起動
```

終了コード: `0` 成功 / `1` エラー（接続・RPC 含む） / `3` 返信待ちのタイムアウト。

## 設定ファイル

OS 標準の設定ディレクトリ配下の `win-dev/config.json` です（Unix は 0600）。

| OS | パス |
|---|---|
| Linux | `~/.config/win-dev/config.json` |
| macOS | `~/Library/Application Support/win-dev/config.json` |
| Windows | `%APPDATA%\win-dev\config.json` |

ユーザーが編集できる項目:

| キー | 既定 | 意味 |
|---|---|---|
| `hotkey` | `"Alt+Space"` | 呼び出しキー。修飾キー + 1 キー（例 `"Ctrl+Shift+K"`） |
| `watch_bot` | `"総指揮"` | 新着を通知する Bot 名 |
| `autostart` | 未設定（false 扱い） | OS ログイン時の自動起動 |

`identity` / `host` / `paired_at` はアプリが自動で書きます。**`config.json` には端末の秘密鍵と
リレーの URL（パス秘密を含む）が入るため、他人に見せたり共有したりしないでください。**

- 入力履歴: 同じディレクトリの `history.json`（最大 200 件、0600）
- 設定ディレクトリの差し替え: 環境変数 `WIN_DEV_CONFIG_DIR`（試験用途）

## 自動起動

窓の右下のチェックボックス、または `win-dev autostart on|off|status` で切り替えます。
Linux は `~/.config/autostart/win-dev.desktop`、macOS は LaunchAgent、Windows はスタートアップに登録されます。

## アンインストール

1. `Ctrl+Q`（macOS は ⌘Q）で終了する
2. 自動起動を切る: `win-dev autostart off`（登録が消えます）
3. 設定ディレクトリを削除する
   - Linux: `rm -rf ~/.config/win-dev`
   - macOS: `rm -rf ~/Library/Application\ Support/win-dev`
   - Windows: `Remove-Item -Recurse "$env:APPDATA\win-dev"`
4. 実行ファイルを削除する

ホスト側（DS Bot）に登録された端末情報は、DS Bot の Connect 画面から削除できます。

## v0.4.0 で変わる予定（未リリース）

- GUI を **Tauri v2 + React + shadcn/ui** に載せ替え（画面写真・キー割り当て・入力の書き方はこの版で更新）
- Release の成果物名が変わります:
  - Windows: NSIS の `setup.exe`（単体 exe が残る場合はそれも併記）
  - macOS: `.dmg`
  - Linux: `.AppImage` / `.deb`
- Linux は実行時に **webkit2gtk**（`libwebkit2gtk-4.1` など）が必要になります
- scoop manifest も `setup.exe` 追従へ切り替えます（[packaging/scoop/README.md](packaging/scoop/README.md)）

それまでは本書のファイル名（`win-dev-<os>-<arch>`）が現行です。

## 開発

- アプリ本体: [app/](app/) — 構成・ビルド・試験は [app/README.md](app/README.md)
- プロトコル: [app/PROTOCOL.md](app/PROTOCOL.md)
- 配布 CI: [`.github/workflows/release.yml`](.github/workflows/release.yml)（`v*` タグで 3 OS ビルド → Release 添付）
- scoop manifest: [packaging/scoop/](packaging/scoop/)
- 変更履歴: [CHANGELOG.md](CHANGELOG.md)

ライセンス: MIT（`app/Cargo.toml` の `license`）。
