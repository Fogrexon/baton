# Baton

DS Bot をリレー経由で遠隔操作する **Raycast 風ランチャー**。
ホットキーで呼び出して 1 行入力すると、ペアリングした DS Bot ホストの任意の Bot に指示が届き、
返信・回答カードまでその場で扱える。GUI は **Rust のみ（egui + eframe、描画は wgpu）** で、CLI と 2 本立て。

> **0.5.0 でアプリ名を Baton に変更しました**（旧名は win-dev）。
> 旧 win-dev からの乗り換えは [こちら](#win-dev-から乗り換える方へ)。設定とペアリングは自動で引き継がれます。
>
> **0.6.0 で 3 言語（日本語 / English / 简体中文）に対応しました。** 設定の「言語」で切り替えられ、
> 既定は OS の言語に合わせます（[言語](#言語)）。
>
> **0.6.1 で同梱の既定 Bot を廃止しました。** 送信先は `@` か一覧から選び、設定の
> 「既定の送信先」に保存されます（[送信先](#送信先)）。
>
> **0.6.2 で `@` の宛先は一時的になりました。** `@Bot名` はその送信だけに使い、
> 送信後は既定の送信先に戻ります（既定が未設定なら未設定のまま）。
>
> **0.6.3 で、本文に書いた `@Bot名` がそのまま宛先になります。** 既定の宛先を二重に付けず、
> ホストに届く本文から `@Bot名` は取り除かれます。
>
> **0.7.0 で GUI を Rust のみに置き換えました**（egui + eframe、WebView なし、描画は wgpu）。
> 更新は自前実装で、**v0.5.1 以降は自動更新で 0.7.5 に上がります**（[更新](#更新v051-以降)）。
> macOS は Dock に出ません（トレイ常駐）。
>
> **0.7.1 で Linux GUI の glibc 要件を下げました**（2.43 → 2.39。ビルドを Ubuntu 24.04 に固定）。
> 0.7.0 の Linux GUI は Ubuntu 24.04 / Debian 13 で起動しないため、**Linux 利用者は 0.7.1 以降に上げてください**。

![起動直後（送信先が未設定のまま送ろうとしたとき）](docs/screenshot-0.7.0-01-startup.png)

設定画面は選んだ言語で切り替わります（左から日本語 / English / 简体中文）。

| 設定（日本語） | 設定（English） | 設定（简体中文） |
|---|---|---|
| ![設定画面（日本語）](docs/screenshot-0.7.0-02-settings-ja.png) | ![設定画面（English）](docs/screenshot-0.7.0-03-settings-en.png) | ![設定画面（简体中文）](docs/screenshot-0.7.0-04-settings-zh.png) |

| 回答カード | フォーム | 返信 |
|---|---|---|
| ![回答カード](docs/screenshot-0.7.0-05-card.png) | ![フォーム](docs/screenshot-0.7.0-06-form.png) | ![返信](docs/screenshot-0.7.0-07-reply.png) |

<!--
画面写真は v0.7.0（egui 版）のもの（Linux + 模擬ホストのハーネスで撮影）。
差し替えるときは docs/screenshot-<版>-*.png を用意して上のパスだけ変える。
-->

## できること

- グローバルホットキー（既定 `Alt+Space`）で窓を表示/非表示。入力して `Ctrl+Enter` で送信
- GUI は **Rust のみ（egui + eframe）**。WebView を使わず、描画は **wgpu**（D3D12 / Metal / Vulkan / GL を自動選択）
- 返信を Markdown（見出し・リスト・コード・リンク）で表示
- `@` で送信先を選ぶ。`@` に続けて打つと候補が出て、`Tab` で補完できる。
  `@` で指定した宛先は**その送信だけ**の一時指定（送信後は既定の送信先に戻る）
- 一覧の「送信先にする」や設定の「既定の送信先」で選んだ Bot は**保存され**、次からは素の文で届く
- 一覧の項目を選んで `Enter` すると詳細へ **push 遷移**（`Esc` / `←` で戻る）
- 詳細の下に**固定アクションバー**（やめる / 送信する）。長いフォームでも送信ボタンが隠れない
- **設定も全画面の push 画面**（`← 戻る` / 保存 / キャンセル）。小さい窓でも切れない
- 窓の高さは中身に合わせて決まる（下の透明な帯や Windows での 2px はみ出しを解消。角丸は 16px に統一）
- Bot が出した `ask_user` の選択カードと `show_view`（確認 / フォーム / スライダー等）に回答
- 常駐して指定 Bot の新着を OS 通知（監視する Bot は自分で選ぶ。**未設定なら通知しない**）
- **自動更新**（起動時＋6時間ごと）。署名を検証してから適用し、失敗したら適用しない
- **3 言語対応**（日本語 / English / 简体中文）。既定は OS の言語で、設定からいつでも切り替え
- **macOS は Dock に表示しない**（`LSUIElement`）。メニューバー（トレイ）常駐のランチャー
- CLI（`pair` / `status` / `send` / `autostart`）と `baton-desktop --show`

通信は DS Bot 純正スマホアプリと同じリンクプロトコル（v1 / Noise IK）。リレーは中身を復号できない。
仕様は [app/PROTOCOL.md](app/PROTOCOL.md)。

## 動作環境

| OS | GUI の成果物 | 備考 |
|---|---|---|
| Windows (x64) | `Baton_0.7.5_x64-setup.exe` | インストーラ（NSIS / ユーザー領域・管理者権限不要）。WebView2 は不要 |
| macOS (Apple Silicon・Intel) | `Baton_0.7.5_universal.dmg` | universal バイナリ。ad-hoc 署名のみ（公証なし）。Dock には出ない |
| Linux (x86_64) | `Baton_0.7.5_amd64.deb` / `Baton_0.7.5_amd64.AppImage` | **glibc 2.39 以降**（Ubuntu 24.04 / Debian 13 以降）と Vulkan か OpenGL が必要。ホットキーは X11 のみ |

- GUI は **WebView を使いません**（Rust + egui）。描画は **wgpu** で、Windows は D3D12
  （GPU が無ければ WARP のソフトウェア描画）、macOS は Metal、Linux は Vulkan（無ければ GL）に自動で切り替わります。
  OpenGL 2.0+ が無い VM / RDP でも起動できます。
- **Linux の GUI は glibc 2.39 以降が必要です**（0.7.1 で Ubuntu 24.04 ビルドに固定）。
  0.7.0 の Linux GUI は glibc 2.43 を要求して Ubuntu 24.04 / Debian 13 で起動しないため、
  Linux 利用者は **0.7.1 以降に上げてください**。**CLI は glibc 2.34 以降**で動きます。
- Linux の `.deb` は依存パッケージを宣言していないため、Vulkan ドライバ（`mesa-vulkan-drivers`）や
  X11 のライブラリが無い環境では別途入れてください。
- CLI だけなら追加ライブラリは不要（Linux の CLI も単体で動く）。

## 入手

[Releases](https://github.com/Fogrexon/baton/releases/latest) から落とす。
GUI のファイル名は `Baton_<版>_x64-setup.exe` のように**版番号を含む**。本稿の例は v0.7.5。

| ファイル | 種類 | 用途 |
|---|---|---|
| `Baton_0.7.5_x64-setup.exe` | GUI | Windows インストーラ |
| `Baton_0.7.5_universal.dmg` | GUI | macOS（`Baton.app`） |
| `Baton_0.7.5_amd64.AppImage` | GUI | Linux ポータブル |
| `Baton_0.7.5_amd64.deb` | GUI | Debian/Ubuntu パッケージ |
| `baton-windows-x86_64.exe` | CLI | Windows の CLI 単体 |
| `baton-macos-aarch64` / `baton-macos-x86_64` | CLI | macOS の CLI 単体（arch 別） |
| `baton-linux-x86_64` | CLI | Linux の CLI 単体 |
| `SHA256SUMS` | — | 全ファイルのハッシュ |

```sh
# 直接ダウンロード（<ファイル名> は上の表のもの）
https://github.com/Fogrexon/baton/releases/latest/download/<ファイル名>

# ハッシュ確認
sha256sum -c SHA256SUMS --ignore-missing     # Linux
shasum -a 256 -c SHA256SUMS                  # macOS
(Get-FileHash .\Baton_0.7.5_x64-setup.exe -Algorithm SHA256).Hash   # Windows PowerShell
```

## インストール

### Windows

1. `Baton_0.7.5_x64-setup.exe` を実行
2. SmartScreen の青い画面が出たら **「詳細情報」→「実行」**（署名なしビルドのため）
3. ウィザードどおり進める。**管理者権限は不要**（ユーザー領域に入る）
4. スタートメニュー（とデスクトップ）の **Baton** から起動

- インストール先: `%LOCALAPPDATA%\Baton\`（`baton-desktop.exe`、`uninstall.exe`）
- **旧 win-dev が入っている場合は、インストーラが先にアンインストールしてから Baton を入れます**
  （[乗り換え](#win-dev-から乗り換える方へ)）
- ランタイムの追加インストールは不要です（WebView2 も使いません）。
- サイレント導入（配布スクリプト向け）: `Baton_0.7.5_x64-setup.exe /S`

### macOS

1. `Baton_0.7.5_universal.dmg` を開く
2. `Baton.app` を **Applications** フォルダへドラッグ
3. ad-hoc 署名のみで公証（notarization）が無いため、ダウンロードした `.app` は隔離属性を外す:

```sh
xattr -dr com.apple.quarantine /Applications/Baton.app
```

4. Applications から **Baton** を起動
5. ホットキーを使うには **システム設定 → プライバシーとセキュリティ → アクセシビリティ** で Baton を許可

- `universal` なので Apple Silicon でも Intel でも同じ dmg を使えます。
- 隔離属性を外さずに開くと「開発元を確認できないため開けません」で止まります。
- 常駐ランチャーなので **Dock には表示されません**（メニューバーのトレイから開きます）。

### Linux

**Debian / Ubuntu（.deb・推奨）**

```sh
# 実行時依存（.deb は依存を宣言していないので、無い環境では先に入れる）
sudo apt install libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 mesa-vulkan-drivers

sudo apt install ./Baton_0.7.5_amd64.deb
baton-desktop                                # またはアプリ一覧の Baton
```

**AppImage（どのディストリビューションでも）**

```sh
sudo apt install libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 mesa-vulkan-drivers

chmod +x Baton_0.7.5_amd64.AppImage
./Baton_0.7.5_amd64.AppImage
```

> **glibc 2.39 以降が必要です**（上記の「動作環境」参照）。Ubuntu 24.04 / Debian 13 で動きます。

- グローバルホットキーは **X11 セッションでのみ**動きます（Wayland では登録できません）。
  ホットキーが使えない環境では `baton-desktop --show` で窓を出せます。
- 透過した角丸の背景を出すにはコンポジタ（picom など）が必要です。

### CLI だけ使う

GUI を入れずに CLI 単体でも使えます（ペアリング・送信・状態確認）。

```sh
chmod +x baton-linux-x86_64          # macOS は該当 arch のファイル
./baton-linux-x86_64 status
```

## GUI と CLI の名前

**2 バイナリ構成**です。名前が違う点に注意してください。

| 名前 | 中身 | 起動方法 |
|---|---|---|
| `baton-desktop` | GUI（Rust / egui + eframe） | インストーラ/アプリから起動。常駐してホットキーで呼ぶ |
| `baton` | CLI（コンソール） | ターミナルから。`pair` / `status` / `send` / `autostart` |

- Windows のインストーラが入れるのは `baton-desktop.exe` です。CLI は Release の
  `baton-windows-x86_64.exe` を別途置いて使います（GUI はウィンドウアプリのため、CLI 出力はコンソールに出ません）。
- `baton-desktop --show` は、常駐中の GUI に窓を出させるコマンドです（2 回目の起動は
  多重起動せず既存の窓を表示する）。ホットキーが使えない環境の代替手段になります。
- 両者は同じ設定ファイル（ペアリング情報）を共有します。CLI でペアリングすれば GUI もそのまま繋がります。

## win-dev から乗り換える方へ

0.5.0 で名前が **win-dev → Baton** に変わり、ファイル名・実行ファイル名・設定ディレクトリも変わりました。
**設定とペアリングは自動で引き継がれます。**

| 項目 | 旧（win-dev） | 新（Baton） |
|---|---|---|
| GUI の実行ファイル | `win-dev-desktop` | `baton-desktop` |
| CLI の実行ファイル | `win-dev` | `baton` |
| Windows のインストール先 | `%LOCALAPPDATA%\win-dev\` | `%LOCALAPPDATA%\Baton\` |
| 設定ディレクトリ | `…/win-dev/config.json` | `…/baton/config.json` |

- **Windows**: 新しい `Baton_0.7.5_x64-setup.exe` を実行するだけで OK。
  インストーラが旧 win-dev を先にアンインストールし（`%LOCALAPPDATA%\win-dev\` を削除）、
  そのあと Baton を入れます。設定ファイルは移行のため残る場合がありますが、初回起動で baton 側へ移されます。
- **macOS / Linux**: 新しい Baton をインストールして起動してください。初回起動時に設定
  （config.json）を `baton` ディレクトリへ移行します（0600 を維持。CLI と GUI のどちらが先でも可）。
  旧 `win-dev` のアプリ本体と自動起動の登録は不要になるので削除してください:
  - macOS: `/Applications/win-dev.app` を削除、`rm -f ~/Library/LaunchAgents/*win-dev*.plist`
  - Linux: 旧バイナリ/旧 .deb を削除、`rm -f ~/.config/autostart/*win-dev*`
  - 旧設定ディレクトリ（`~/.config/win-dev` / `~/Library/Application Support/win-dev`）は
    移行後に削除してかまいません。
- **Scoop**: 旧 manifest（`win-dev.json`）は廃止しました。`baton.json` を使ってください
  （[packaging/scoop/](packaging/scoop/)）。旧 manifest で入れた場合は `scoop uninstall win-dev` してから入れ直します。
- リポジトリ名も `win-dev` → `baton` に変わりました。旧 URL は新しい URL へ転送されます。
- **v0.5.0 を使っている方**: v0.5.0 には更新機構が無いため、v0.5.1 はいったん手動で入れ直してください。
  入れ直したあとは、v0.5.1 以降の自動更新で最新に追従できます（[更新](#更新v051-以降)）。

## ペアリング

スマホアプリと同じ手順です。**QR コードの有効期限は 5 分**。

1. DS Bot 側で **設定 → Connect → Phone → Show QR code** を開く
2. 表示された QR をスクリーンショットしてクリップボードにコピー
3. Baton を起動して `Alt+Space`（効かない環境では `baton-desktop --show`）
4. 入力欄に `pair` とだけ打って `Ctrl+Enter`（または候補の「pair」を選んで `Enter`）

- クリップボードの画像から QR を読み取り、そのままペアリングします。
  `pair <dsbot://...>` のように URI を直接貼ってもかまいません。
- **Phone 用の QR を使ってください。** Browser 用の QR は拒否されます。
- 0.5.0 で **Win+Shift+S の貼り付け画像（CF_DIBV5）**と**小さい QR**（1 マス約 2.7px）も読めるように
  なりました。以前「QR コードが見つかりません」で止まっていた画像も試してみてください。
- 失敗理由（画像がない / QR がない / 期限切れ / コード違い）は窓内に出ます。
- CLI でも同じことができます: `baton pair --clipboard` / `baton pair --qr ./code.png` / `baton pair "<URI>"`

### うまくいかないとき

失敗すると、窓の中に案内が出ます（表示言語に追従。以下は日本語の例）。

![ペアリングできませんでした](docs/screenshot-0.7.0-08-pairing-failed.png)

> DS Bot が応答しませんでした。QR コードが古い（5分で失効）か、一度使ったコードの可能性があります。
> DS Bot の 設定 → Connect → Phone で QR を出し直して、もう一度 pair してください。
> あわせて、DS Bot（ホスト）がリレーにつながっているかも確認してください。

この案内の意味:

- **QR は 5 分で失効し、1 回しか使えません。** 前回のスクリーンショットを使い回していないか確認し、
  必ず出し直した QR をコピーしてください。
- ペアリングの受付中に期限切れ・使用済みのコードで接続すると、DS Bot は拒否を返さずに接続を切ります。
  Baton は 10 秒待って上の案内を出します（「時間切れ」だけでは原因が分からないため）。
- **DS Bot（ホスト）がリレーにつながっているかを確認する方法:**
  1. `baton status` を実行する。`connected` と Bot 一覧が出れば経路は正常。
     `HOST_OFFLINE` などが出る場合はホスト側がリレーに繋がっていません（DS Bot を起動して前面に）。
  2. DS Bot の **設定 → Connect → Phone** で QR を出せる状態か確認する。QR が出ない・待機のままなら
     ホストがリレーに接続できていません（ネットワークやトンネルの状態を確認）。
  3. 端末側のネットワークで `wss`（WebSocket over TLS）がプロキシやファイアウォールに止められていないか。
- `pair` **以外**のタイムアウト（`send` の返信待ちなど）は原因が違うため、従来の文言のまま表示されます。

CLI でも同じ案内を標準エラーに出します（`baton pair …` がタイムアウトしたとき）。

## 操作

| キー / 入力 | 動作 |
|---|---|
| `Alt+Space`（設定で変更可） | 窓の表示 / 非表示 |
| `↑` `↓` | 一覧（回答待ち・最近の返信・Bot・操作）の移動 |
| `Enter` | 選んだ項目を開く（詳細へ push 遷移）／ `@` 補完の決定 |
| `Ctrl+Enter`（macOS は `⌘+Enter`） | 入力を送信（詳細画面の送信ボタンと同じ） |
| `@` | 送信先を一時指定する（その送信だけ。候補が出る） |
| `Tab` | `@` の補完。1 件なら確定、複数は共通前方一致まで伸ばし、それ以上は Tab ごとに次の候補へ |
| `Esc` | 詳細・設定を閉じる／何も開いていなければ窓を隠す |
| `←` | 詳細・設定から一覧へ戻る（ヘッダの「戻る」と同じ） |
| `Ctrl+,` / `⌘,` | 設定を開く |
| 素の文 | 設定の「既定の送信先」へ送信（未設定なら送らず案内） |
| `status` | Bot 一覧と接続状態を表示 |
| `pair` | クリップボードの QR からペアリング |

- 詳細（回答カード・form・返信）も設定も、窓全体を置き換える **push 遷移** で開きます。
  長いフォームや設定でも画面下に **固定アクションバー**（やめる / 送信する、キャンセル / 保存）が出たままです。
- 別のアプリにフォーカスを移すと窓は自動で隠れます。
- 終了はトレイメニューの **終了**（Linux でトレイが出ない場合は `pkill baton-desktop`）。

## 送信先

0.6.1 で、同梱の既定 Bot を廃止しました（環境固有の名前をアプリの既定にしないため）。
送信先は次のどれかで決めます。

1. **`@Bot名` で一時指定**（その送信だけ）。`@` に続けて打つと候補が出て、`Tab` で補完できます
2. **一覧の Bot を選んで `Enter`**（「送信先にする」）。選んだ Bot には「選択中」が付き、
   **既定の送信先として保存**されます
3. **設定の「既定の送信先」**で選ぶ（こちらも保存されます）

- **本文の `@Bot名` がそのまま宛先**になります。既定の送信先があっても `@alice @bob …` のように
  二重に付けず、本文からは `@Bot名` を除いて送るので、ホストに届く本文に `@` は残りません。
  送信行に出す宛先と実際に送る宛先は同じ値です（`@bob status` は status の操作で、宛先は bob）。
- **`@` の宛先はその送信だけ**に使われ、`default_bot` には保存しません。
  送信に成功すると既定の送信先に戻ります（既定が未設定なら未設定に戻ります）。送信に失敗したときは戻しません。
- `Tab` 補完は、候補が 1 件なら確定（末尾に空白）、複数なら共通前方一致まで伸ばし、
  それ以上は `Tab` ごとに次の候補へ巡回します。候補が無いときや `@` が無いときは、既定の `Tab` を奪いません。
- 一覧・設定で選んだ Bot は `default_bot` に保存され、次からは素の文でその Bot に届きます。
- **未設定のまま素の文を送ろうとすると、どこにも送らずに案内を出します。**
- 設定の「既定の送信先」は「未設定」に戻せます（選択をやめる）。
- **着信通知も既定なし**です。設定の「監視する Bot（着信通知）」を選ぶまで通知しません。
- CLI の `baton send` は `--to <Bot名>` が必須です（既定はありません）。
- 0.6.0 以前に `watch_bot` を設定している場合は、その値がそのまま使われます（勝手に書き換えません）。

## 設定

右上の「設定」ボタン、または `Ctrl+,` / `⌘,` で設定を開きます。
設定は**窓全体の画面**で、上に「← 戻る」、下に固定の「キャンセル / 保存」があります。

| 項目 | 既定 | 内容 |
|---|---|---|
| グローバルホットキー | `Alt+Space` | `Alt+Space` / `Ctrl+Space` / `Ctrl+Shift+Space` / `Alt+K` / `Super+Space` から選ぶ |
| 監視する Bot（着信通知） | 未設定 | 新着を通知する Bot。ホストの Bot 一覧から選ぶ（未設定なら通知しない） |
| 既定の送信先 | 未設定 | 素の文を送る Bot。一覧で選ぶと保存される（未設定なら送らない） |
| テーマ | OS に合わせる | OS に合わせる / ダーク / ライト |
| 言語 | OS に合わせる | OS に合わせる / 日本語 / English / 简体中文（[言語](#言語)） |
| アクセント色 | `blue` | blue / violet / green / orange / rose の 5 色 |
| ログイン時に起動 | オフ | OS のスタートアップに登録 |
| 更新を自動で確認する | オン | 起動時と 6 時間ごとに更新を確認する（自動確認） |
| 次の起動時に自動で適用する | オン | ダウンロード後、次回起動で反映する（オフなら「再起動して更新」で明示的に適用） |

設定画面の下に、ペアリング状態（host）・端末 ID・版数が表示されます。

## 設定ファイル

OS 標準の設定ディレクトリ配下の `baton/config.json`（Unix は 0600）。

| OS | パス |
|---|---|
| Linux | `~/.config/baton/config.json` |
| macOS | `~/Library/Application Support/baton/config.json` |
| Windows | `%APPDATA%\baton\config.json` |

| キー | 意味 |
|---|---|
| `hotkey` | ホットキー（例 `"Alt+Space"`） |
| `watch_bot` | 着信通知を見る Bot 名 |
| `default_bot` | 既定の送信先の Bot 名（未設定なら送らない） |
| `accent` | アクセント色（`blue` / `violet` / `green` / `orange` / `rose`） |
| `theme` | `system` / `dark` / `light` |
| `language` | `auto` / `ja` / `en` / `zh`（`auto` は OS の言語） |
| `autostart` | OS ログイン時の自動起動 |
| `update_check` | 更新を自動で確認する（既定 ON） |
| `update_apply` | ダウンロードした更新を次の起動で自動適用する（既定 ON） |
| `last_update_check` / `pending_update` | アプリが書く（最終確認時刻・準備中の版） |
| `identity` / `host` / `paired_at` | アプリが自動で書く（端末鍵・ペアリング情報） |

- 旧 `win-dev` の設定がある場合は、初回起動時に `baton` へ**コピーしてから旧ディレクトリを削除**します
  （0600 は維持。CLI と GUI のどちらが先でも可）。
- **`config.json` には端末の秘密鍵とリレーの URL（パス秘密）が入ります。他人に見せたり共有したりしないでください。**
- 入力履歴は同じディレクトリの `history.json`（最大 200 件、0600）。
- 設定ディレクトリは環境変数 `BATON_CONFIG_DIR`（旧 `WIN_DEV_CONFIG_DIR` も受け付けます）で差し替えられます。

## 言語

UI とアプリ自身の文言は **日本語 / English / 简体中文** の 3 言語に対応しています（0.6.0 から）。

- 設定 → **言語** で切り替えます。選んだ時点で保存され、すぐに反映されます。
- 既定は **OS に合わせる**（OS の言語設定から判定）。対応外の言語なら日本語になります。
- 設定ファイルでは `language`（`auto` / `ja` / `en` / `zh`）。
- CLI は「設定の `language`」→ 環境変数 `LANG` / `LC_ALL` → 日本語 の順で決まります。

対象になるもの:

| 対象 | 例 |
|---|---|
| UI 全般 | 起動・詳細・設定・ペアリング・更新・エラー表示 |
| アプリ自身の文言 | CLI のヘルプ、ペアリングの案内、QR のエラー、更新の失敗理由、トレイ、OS 通知 |

**DS Bot から届く本文（返信・回答カード・Markdown）は対象外**です。Bot が書いた言語のまま表示されます。

## 更新（v0.5.1 以降）

![更新の確認](docs/screenshot-0.7.0-09-update-available.png)

（画面の「Baton v0.7.1」は試験用ハーネスのダミー版で、実在する版ではありません）

- **v0.5.1 以降（Tauri 版の 0.6.x を含む）は自動更新で最新に上がります。** 配信形式
  （`latest.json` と署名）は 0.6.x と同じなので、入れ直しは不要です。
- **v0.7.0 の Linux GUI は起動しない不具合がありました**（glibc 2.43 要求）。0.7.1 で修正済みです。
  Linux の 0.7.0 は 0.7.1 に上げてください（.deb は `sudo apt install ./Baton_0.7.5_amd64.deb` で入れ直し）。

- **自動**: 起動時と 6 時間ごとに確認します。「更新を自動で確認する」がオンのときは裏でダウンロードし、
  「**Baton v0.7.1 の準備ができました** ［再起動して更新］」と知らせます。
  「次の起動時に自動で適用する」がオンなら、次に起動したときに反映されます。
- **手動**: 設定の「更新」欄、またはコマンドパレットの「更新を確認」から。
  1. ［更新を確認］→ 新しい版があれば変更点（更新内容）が出る
  2. ［ダウンロードして更新］→ 進捗バー（途中で［キャンセル］できる）
  3. ［再起動して更新］

![準備ができました](docs/screenshot-0.7.0-10-update-ready.png)

- **署名の検証**: 更新ファイルの署名（`.sig`）を `minisign-verify` で検証してから適用します。失敗したときは
  「署名の検証に失敗しました（配布物が壊れているか、改ざんされています）」と表示し、**適用しません**。
- 適用方法は OS 別です（Windows: NSIS の `/UPDATE`、macOS: 同じボリューム内で rename、
  Linux: `$APPIMAGE` を上書き）。
- 配布側の仕組み: 更新マニフェストは Release の `latest.json`（プラットフォームごとの URL と署名入り）。
  Windows は `.exe`、macOS は `Baton.app.tar.gz`、Linux は `AppImage` を更新に使います。
- **Linux の .deb は自分を差し替えられません**。新しい版が出ると「ダウンロードページを開く」で
  Release に案内するので、`sudo apt install ./Baton_<版>_amd64.deb` で入れ直してください。

> **v0.5.1 からお使いの方**: 上の自動更新で v0.6.0 に上がります（入れ直しは不要）。
> **v0.5.0 からお使いの方**: v0.5.0 には更新機構がありません。**v0.5.1 はいったん手動で入れ直して**ください
> （設定とペアリングはそのまま引き継がれます）。v0.5.1 以降は上の自動更新が使えます。

## 通知と自動起動

- 常駐中は 10 秒ごとに状態を読み、監視 Bot の新しい発言を OS 通知します（窓が出ているときは一覧に追記のみ）。
- 自動起動は設定画面のスイッチ、または `baton autostart on|off|status`。
  Linux は `~/.config/autostart/`、macOS は LaunchAgent、Windows はスタートアップに登録されます。

## アンインストール

**Windows（インストーラ版）**

1. **設定 → アプリ → インストールされているアプリ** から **Baton** を選んでアンインストール
   （または `%LOCALAPPDATA%\Baton\uninstall.exe` を実行）
2. サイレント: `"%LOCALAPPDATA%\Baton\uninstall.exe" /S`
3. 設定も消すなら `Remove-Item -Recurse "$env:APPDATA\baton"`

**macOS**

1. トレイメニューの **終了** でアプリを終了
2. `/Applications/Baton.app` をゴミ箱へ
3. `rm -rf ~/Library/Application\ Support/baton`
4. 自動起動を登録していたら `rm -f ~/Library/LaunchAgents/*baton*.plist`

**Linux（.deb）**

```sh
sudo apt remove baton
rm -rf ~/.config/baton
rm -f ~/.config/autostart/*baton*
```

**Linux（AppImage）**

```sh
rm Baton_0.7.5_amd64.AppImage
rm -rf ~/.config/baton
rm -f ~/.config/autostart/*baton*
```

ホスト側（DS Bot）に登録された端末は、DS Bot の Connect 画面から削除できます。

## 既知の制約

- GUI は egui の画面試験（3OS・AccessKit 経由）と、実機の起動・描画（Windows は WARP / macOS は Metal /
  Linux は Vulkan のソフトウェア描画）まで確認しています。本 README の画面写真は Linux 上の GUI
  ハーネス（模擬ホスト）で撮影したものです。
- **Linux の GUI は glibc 2.39 以降が必要**です（上の「動作環境」参照）。0.7.0 は 2.43 を要求したため、
  Ubuntu 24.04 / Debian 13 では起動しませんでした（0.7.1 で修正）。
- Linux のホットキーは X11 のみ。Wayland では `baton-desktop --show` を使ってください。
- ビルドは署名していません（SmartScreen / Gatekeeper の警告が出ます）。

## 開発

- アプリ本体（ライブラリ + CLI）: [app/](app/) — 構成・ビルド・試験は [app/README.md](app/README.md)
- GUI: [app/desktop-egui/](app/desktop-egui/)（Rust / egui 0.38 + eframe、描画は wgpu）。v0.7.0 から画面は
  egui のみ。Tauri 版（〜v0.6.3）のソースは削除した（配布済みの資産は Release に残している）
- インストーラ生成: [app/desktop-egui/bundler-driver/](app/desktop-egui/bundler-driver/)（`tauri-bundler` をビルド時だけ使う）
- 画面試験: [`.github/workflows/egui-smoke.yml`](.github/workflows/egui-smoke.yml)（egui_kittest・3OS）
- 画面写真の撮影手順: `app/desktop-egui/scripts/shots.mjs`（1 コマンドで全状態）
- プロトコル: [app/PROTOCOL.md](app/PROTOCOL.md)
- 配布 CI: [`.github/workflows/release.yml`](.github/workflows/release.yml)（`v*` タグで各 OS をビルドして Release 添付）
- scoop manifest: [packaging/scoop/](packaging/scoop/)
- 変更履歴: [CHANGELOG.md](CHANGELOG.md)

```sh
# CLI だけビルド
cargo build --release --locked --manifest-path app/Cargo.toml

# GUI（追加の前提パッケージは不要。Linux は libxkbcommon-dev / libwayland-dev など）
cargo build --release --manifest-path app/desktop-egui/Cargo.toml
```

ライセンス: MIT（`app/Cargo.toml` の `license`）。
