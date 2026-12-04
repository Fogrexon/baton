# win-dev

DS Bot をリレー経由で遠隔操作する **Raycast 風ランチャー**。
ホットキーで呼び出して 1 行入力すると、ペアリングした DS Bot ホストの任意の Bot に指示が届き、
返信・質問カードまでその場で扱える。GUI（Tauri v2 + React）と CLI の 2 本立て。

![起動直後の画面](docs/screenshot-0.4.0-01-launcher.png)

| 返信（Markdown） | 設定 |
|---|---|
| ![返信の表示](docs/screenshot-0.4.0-02-reply.png) | ![設定画面](docs/screenshot-0.4.0-03-settings.png) |

<!--
画面写真は v0.4.0 のもの（撮影は Linux + 模擬ホスト）。v0.4.1 以降で見た目が変わるので、
差し替えるときは docs/screenshot-<版>-*.png を用意して上の 3 行のパスだけ変える。
-->

## できること

- グローバルホットキー（既定 `Alt+Space`）で窓を表示/非表示。入力して Enter で送信
- 返信を Markdown（見出し・リスト・コード・リンク）で表示
- `@` で送信先の Bot を選ぶ（補完候補つき）。既定の宛先は「総指揮」
- Bot が出した `ask_user` の選択カードと `show_view`（確認 / フォーム / スライダー等）に回答
- 常駐して指定 Bot の新着を OS 通知（既定は「総指揮」）
- 設定画面でホットキー・監視 Bot・テーマ・アクセント色・自動起動を変更
- 同じリレー接続を使う CLI（`pair` / `status` / `send` / `autostart`）

通信は DS Bot 純正スマホアプリと同じリンクプロトコル（v1 / Noise IK）。リレーは中身を復号できない。
仕様は [app/PROTOCOL.md](app/PROTOCOL.md)。

## 動作環境

| OS | GUI の成果物 | 備考 |
|---|---|---|
| Windows (x64) | `win-dev_0.4.0_x64-setup.exe` | インストーラ（NSIS / ユーザー領域・管理者権限不要） |
| macOS (Apple Silicon・Intel) | `win-dev_0.4.0_universal.dmg` | universal バイナリ。署名なし |
| Linux (x86_64) | `win-dev_0.4.0_amd64.deb` / `win-dev_0.4.0_amd64.AppImage` | **webkit2gtk 4.1** が必要。ホットキーは X11 のみ |

- macOS / Windows は WebView を OS 側の仕組み（WebKit / WebView2）で動かすため、追加の同梱物はない。
- Linux の GUI は **webkit2gtk 4.1**（Debian/Ubuntu なら `libwebkit2gtk-4.1-0`）が実行時に必要。
  `.deb` は依存として自動で入る。AppImage は webkit2gtk を同梱しないため、先に入れておく。
- Linux のトレイアイコンは `libappindicator3` を使う（`.deb` は依存で導入。AppImage は環境により出ない場合がある）。
- CLI だけなら追加ライブラリは不要（Linux の CLI も単体で動く）。

## 入手

[Releases](https://github.com/Fogrexon/win-dev/releases/latest) から落とす。
GUI のファイル名は `win-dev_<版>_x64-setup.exe` のように**版番号を含む**（v0.4.0 以降この形）。
本稿の例は v0.4.0。v0.4.1 も同じ名前で公開済みなので、実際に落とすときは最新の版番号に読み替える。

v0.4.0 の同梱物:

| ファイル | 種類 | 用途 |
|---|---|---|
| `win-dev_0.4.0_x64-setup.exe` | GUI | Windows インストーラ |
| `win-dev_0.4.0_universal.dmg` | GUI | macOS（`win-dev.app`） |
| `win-dev_0.4.0_amd64.AppImage` | GUI | Linux ポータブル |
| `win-dev_0.4.0_amd64.deb` | GUI | Debian/Ubuntu パッケージ |
| `win-dev-windows-x86_64.exe` | CLI | Windows の CLI 単体 |
| `win-dev-macos-aarch64` / `win-dev-macos-x86_64` | CLI | macOS の CLI 単体（arch 別） |
| `win-dev-linux-x86_64` | CLI | Linux の CLI 単体 |
| `SHA256SUMS` | — | 全ファイルのハッシュ |

```sh
# 常に最新を直接（ファイル名を置き換えて使う）
https://github.com/Fogrexon/win-dev/releases/latest/download/<ファイル名>

# ハッシュ確認
sha256sum -c SHA256SUMS --ignore-missing     # Linux
shasum -a 256 -c SHA256SUMS                  # macOS
(Get-FileHash .\win-dev_0.4.0_x64-setup.exe -Algorithm SHA256).Hash   # Windows PowerShell
```

## インストール

### Windows

1. `win-dev_0.4.0_x64-setup.exe` を実行
2. SmartScreen の青い画面が出たら **「詳細情報」→「実行」**（署名なしビルドのため）
3. ウィザードどおり進める。**管理者権限は不要**（ユーザー領域に入る）
4. スタートメニュー（とデスクトップ）の **win-dev** から起動

- インストール先: `%LOCALAPPDATA%\win-dev\`（`win-dev-desktop.exe`、`uninstall.exe`）
- 初回インストール時、WebView2 ランタイムが無ければ自動で取得します（インターネット接続が必要）。
  オフライン環境では先に [WebView2 ランタイム](https://developer.microsoft.com/microsoft-edge/webview2/) を入れてください。
- サイレント導入（配布スクリプト向け）: `win-dev_0.4.0_x64-setup.exe /S`

### macOS

1. `win-dev_0.4.0_universal.dmg` を開く
2. `win-dev.app` を **Applications** フォルダへドラッグ
3. 署名なしビルドのため、隔離属性を外す:

```sh
xattr -dr com.apple.quarantine /Applications/win-dev.app
```

4. Applications から **win-dev** を起動
5. ホットキーを使うには **システム設定 → プライバシーとセキュリティ → アクセシビリティ** で win-dev を許可

- `universal` なので Apple Silicon でも Intel でも同じ dmg を使えます。
- 隔離属性を外さずに開くと「開発元を確認できないため開けません」で止まります。

### Linux

**Debian / Ubuntu（.deb・推奨）**

```sh
sudo apt install ./win-dev_0.4.0_amd64.deb     # webkit2gtk などの依存も入る
win-dev-desktop                                 # またはアプリ一覧の win-dev
```

**AppImage（どのディストリビューションでも）**

```sh
# 実行時依存（webkit2gtk 4.1）を先に入れる
sudo apt install libwebkit2gtk-4.1-0            # Fedora 系は webkit2gtk4.1

chmod +x win-dev_0.4.0_amd64.AppImage
./win-dev_0.4.0_amd64.AppImage
```

- グローバルホットキーは **X11 セッションでのみ**動きます（Wayland では登録できず、窓は起動できますが
  ホットキーでは呼べません）。その場合はアプリ一覧やターミナルから起動してください。
- 透過した角丸の背景を出すにはコンポジタ（picom など）が必要です。

### CLI だけ使う

GUI を入れずに CLI 単体でも使えます（ペアリング・送信・状態確認）。

```sh
chmod +x win-dev-linux-x86_64          # macOS は該当 arch のファイル
./win-dev-linux-x86_64 status
```

## GUI と CLI の名前

v0.4.0 から **2 バイナリ構成**です。名前が違う点に注意してください。

| 名前 | 中身 | 起動方法 |
|---|---|---|
| `win-dev-desktop` | GUI（Tauri v2 + React） | インストーラ/アプリから起動。常駐してホットキーで呼ぶ |
| `win-dev` | CLI（コンソール） | ターミナルから。`pair` / `status` / `send` / `autostart` |

- Windows のインストーラが入れるのは `win-dev-desktop.exe` です。CLI は Release の
  `win-dev-windows-x86_64.exe` を別途置いて使います（GUI はウィンドウアプリのため、CLI 出力はコンソールに出ません）。
- 両者は同じ設定ファイル（ペアリング情報）を共有します。CLI でペアリングすれば GUI もそのまま繋がります。

## ペアリング

スマホアプリと同じ手順です。**QR コードの有効期限は 5 分**。

1. DS Bot 側で **設定 → Connect → Phone → Show QR code** を開く
2. 表示された QR をスクリーンショットしてクリップボードにコピー
3. win-dev を起動して `Alt+Space`
4. 入力欄に `pair` とだけ打って Enter（クリップボードの画像から QR を読む）
   - `pair <dsbot://...>` のように URI を直接貼ってもよい

- **Phone 用の QR を使ってください。** Browser 用の QR は拒否されます。
- 失敗理由（画像がない / QR がない / 期限切れ / コード違い）は窓内に出ます。
- CLI でも同じことができます: `win-dev pair --clipboard` / `win-dev pair --qr ./code.png` / `win-dev pair "<URI>"`

## 操作

| キー / 入力 | 動作 |
|---|---|
| `Alt+Space`（設定で変更可） | 窓の表示 / 非表示 |
| `↑` `↓` | 候補（回答待ち・返信・Bot・操作）の移動 |
| `Enter` | 決定（入力中なら送信） |
| `@` | 送信先の Bot を選ぶ（補完候補が出る） |
| `Esc` | 窓を隠す（設定や詳細を開いていればそれを閉じる） |
| `←` | 詳細（カード・返信）から一覧へ戻る |
| `Ctrl+,` / `⌘,` | 設定を開く |
| 素の文 | 既定の Bot（総指揮）へ送信 |
| `status` | Bot 一覧と接続状態を表示 |
| `pair` | クリップボードの QR からペアリング |

- 別のアプリにフォーカスを移すと窓は自動で隠れます。
- 終了はトレイメニューの **終了**（Linux でトレイが出ない場合は `pkill win-dev-desktop`）。

> **v0.4.1 での変更点（公開済み・本稿は v0.4.0 時点の記述）**: 回答カードが「一覧の中の詳細」から
> **窓全体を開く push 遷移** に変わり、`Esc` / `←` で戻る形になります。
> 一覧の `↑↓` / `Enter` / `@` / `Esc` は同じ。v0.4.1 の実物で挙動を確認したうえで本書を更新します。

## 設定

窓右上の歯車、または `Ctrl+,` / `⌘,` で設定を開きます。

| 項目 | 既定 | 内容 |
|---|---|---|
| グローバルホットキー | `Alt+Space` | `Alt+Space` / `Ctrl+Space` / `Ctrl+Shift+Space` / `Alt+K` / `Super+Space` から選ぶ |
| 監視する Bot（着信通知） | `総指揮` | 新着を通知する Bot 名（自由入力） |
| テーマ | OS に合わせる | OS に合わせる / ダーク / ライト |
| アクセント色 | `blue` | blue / violet / green / orange / rose の 5 色 |
| ログイン時に起動 | オフ | OS のスタートアップに登録 |

設定ダイアログの下に、ペアリング状態（host）・端末 ID・版数が表示されます。

## 設定ファイル

OS 標準の設定ディレクトリ配下の `win-dev/config.json`（Unix は 0600）。

| OS | パス |
|---|---|
| Linux | `~/.config/win-dev/config.json` |
| macOS | `~/Library/Application Support/win-dev/config.json` |
| Windows | `%APPDATA%\win-dev\config.json` |

| キー | 意味 |
|---|---|
| `hotkey` | ホットキー（例 `"Alt+Space"`） |
| `watch_bot` | 着信通知を見る Bot 名 |
| `accent` | アクセント色（`blue` / `violet` / `green` / `orange` / `rose`） |
| `theme` | `system` / `dark` / `light` |
| `autostart` | OS ログイン時の自動起動 |
| `identity` / `host` / `paired_at` | アプリが自動で書く（端末鍵・ペアリング情報） |

- **`config.json` には端末の秘密鍵とリレーの URL（パス秘密）が入ります。他人に見せたり共有したりしないでください。**
- 入力履歴は同じディレクトリの `history.json`（最大 200 件、0600）。
- 設定ディレクトリは環境変数 `WIN_DEV_CONFIG_DIR` で差し替えられます（試験用途）。

## 通知と自動起動

- 常駐中は 10 秒ごとに状態を読み、監視 Bot の新しい発言を OS 通知します（窓が出ているときは一覧に追記のみ）。
- 自動起動は設定画面のスイッチ、または `win-dev autostart on|off|status`。
  Linux は `~/.config/autostart/`、macOS は LaunchAgent、Windows はスタートアップに登録されます。

## アンインストール

**Windows（インストーラ版）**

1. **設定 → アプリ → インストールされているアプリ** から **win-dev** を選んでアンインストール
   （または `%LOCALAPPDATA%\win-dev\uninstall.exe` を実行）
2. サイレント: `"%LOCALAPPDATA%\win-dev\uninstall.exe" /S`
3. 設定も消すなら `Remove-Item -Recurse "$env:APPDATA\win-dev"`

**macOS**

1. トレイメニューの **終了** でアプリを終了
2. `/Applications/win-dev.app` をゴミ箱へ
3. `rm -rf ~/Library/Application\ Support/win-dev`
4. 自動起動を登録していたら `rm -f ~/Library/LaunchAgents/*win-dev*.plist`

**Linux（.deb）**

```sh
sudo apt remove win-dev
rm -rf ~/.config/win-dev
rm -f ~/.config/autostart/*win-dev*
```

**Linux（AppImage）**

```sh
rm win-dev_0.4.0_amd64.AppImage
rm -rf ~/.config/win-dev
rm -f ~/.config/autostart/*win-dev*
```

ホスト側（DS Bot）に登録された端末は、DS Bot の Connect 画面から削除できます。

## 既知の制約

- GUI の実機確認は Windows / macOS が進行中です（CI はビルド・バンドルと CLI の 3 OS 実機 E2E まで）。
  本 README の画面写真は Linux（Xvfb）＋模擬ホストでの撮影です。
- Linux のホットキーは X11 のみ。Wayland では窓を開くだけ使えます。
- Windows / macOS のビルドは署名していません（SmartScreen / Gatekeeper の警告が出ます）。

## 開発

- アプリ本体（ライブラリ + CLI）: [app/](app/) — 構成・ビルド・試験は [app/README.md](app/README.md)
- GUI: [app/desktop/](app/desktop/)（Rust / Tauri v2）と [app/desktop/ui/](app/desktop/ui/)（React / Vite / Tailwind）
- プロトコル: [app/PROTOCOL.md](app/PROTOCOL.md)
- 配布 CI: [`.github/workflows/release.yml`](.github/workflows/release.yml)（`v*` タグで各 OS をビルドして Release 添付）
- scoop manifest: [packaging/scoop/](packaging/scoop/)
- 変更履歴: [CHANGELOG.md](CHANGELOG.md)

```sh
# CLI だけビルド
cargo build --release --locked

# GUI（要 Node 20+ / Tauri の前提パッケージ）
cd desktop/ui && npm ci && cd .. && npx tauri build
```

ライセンス: MIT（`app/Cargo.toml` の `license`）。
