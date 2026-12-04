# e2e — 3 OS 実機での相互接続試験

win-dev は DS Bot のリンクプロトコル v1（リレー + Noise IK + RPC）をしゃべる。
v0.2.1 までは CI が各 OS で `--version` を実行するだけだったので、
**通信・ペアリング・QR・クリップボードが実機で動くか**は未確認だった。
このディレクトリは GitHub 提供の runner（ubuntu-latest / windows-latest / macos-latest）で
それを埋めるためのハーネスと試験本体。

```
e2e/
├─ run-e2e.mjs         試験本体（段ごとに pass / fail / skip を出す）
├─ lib/
│  ├─ relay.mjs        ローカル専用の最小リレー（本番 dsh-relay ではない）
│  ├─ mock-host.mjs    模擬ホスト。DS Bot 本体 link.js の HostLink + 'bot' RPC の固定応答
│  ├─ qr.mjs           ペアリング URI → QR PNG
│  └─ clipboard.mjs    OS のクリップボードへ PNG を置く
├─ vendor/link.js      DS Bot 本体の link.js（無改変・出所とライセンスは NOTICE / LICENSE）
└─ package.json
```

## 何を通すか

1. `win-dev pair <dsbot://...>` — 新規端末としてペアリングできる
2. `win-dev status` — ホストの Bot 3 体（総指揮 / 秘書 / pilot）が一致する
3. `win-dev send --to 総指揮 ...` — 模擬ホストの固定返信を受け取る
4. 未ペアの鍵 — `NOT_PAIRED` で拒否される（黙って繋がらない）
5. QR — URI を PNG にし、`win-dev pair --qr <png>` でペアリング
6. クリップボード — OS のクリップボードに QR 画像を置き、`win-dev pair --clipboard` でペアリング

## 実行

```sh
cd e2e
npm ci
WIN_DEV_BIN=/path/to/win-dev node run-e2e.mjs
```

- Linux の 6 番目は X が要るので `xvfb-run -a -s "-screen 0 1280x800x24" node run-e2e.mjs` と `xclip` を使う。
- 終了コードは 0 = fail なし（skip は許す）/ 1 = fail あり。
- 結果は `e2e-result.json`（段ごとの status / 出力 / コマンド）にも書く。CI はこれを artifact として残す。

## skip の扱い

runner の都合でその段が原理的に試せない場合（例: その環境でクリップボードに画像を置けない）は、
**その段だけ skip** にし、`run-e2e` は理由を表示して JSON にも残す。
「置けたのにアプリが読めない」は skip ではなく fail。黙って緑にしない。

## ローカルリレーについて

`lib/relay.mjs` は本番 `dsh-relay` の代替ではなく、この試験用の最小実装:

- `127.0.0.1` だけで待ち受け、パス秘密・認証・レート制限を持たない
- 本番の秘密や本番 Pod（`dsh-relay`）は一切使わない
- 転送するのは制御フレームだけ。平文（Noise IK の中身）は復号しない

本物の DS Bot（会長のデスクトップ）へのペアリングはここでは行わない。
それは会長の GUI 操作が要るので、この試験の範囲外。

## GUI スモーク（gui-smoke.mjs）

実バイナリの GUI（引数なし起動）を OS の外側から操作する。CI では `workflow_dispatch` のときだけ、
windows-latest / macos-latest で走る**参考ジョブ**（`continue-on-error`、release の needs には入れない）。

```sh
WIN_DEV_BIN=/path/to/win-dev node gui-smoke.mjs
```

段と確認方法:

| 段 | 何をするか | 何で判定するか |
|---|---|---|
| 1. 起動 + ホットキー | 隠した状態から Alt+Space | 窓が可視になる（OS のウィンドウ情報）+ スクショ |
| 2. 入力して送信 | 文字を打って Enter | 模擬ホストが同じ文を受信した |
| 3. 回答待ちカード | state.questions に 1 枚置き、Tab+Enter（だめなら座標クリック） | 模擬ホストが answer-question を受信した |
| 4. 通知（参考） | Escape で隠し、新着を 1 件積む | プロセスが生存 + スクショ（トーストの見た目は自動判定しない） |

操作は OS ごとに:
- Windows: PowerShell（SendKeys / SetCursorPos+mouse_event / CopyFromScreen）。`lib/gui/win-ui.ps1`
- macOS: osascript（System Events）と `screencapture`
- Linux: xdotool / scrot（手元の Xvfb 用。CI の matrix には入れない）

権限などでその環境では操作できない段は skip にして理由を残す（例: macOS のアクセシビリティ権限）。
「操作できたのに結果が違う」は fail。

Windows runner には OpenGL 2.0 が無く（GDI の software GL は 1.1）、egui_glow が窓を作れない。
そのため起動が `opengl` のエラーで落ちたときだけ、Mesa（llvmpipe, 版は定数で固定）の
`opengl32.dll` 一式を実行ファイルの隣に置いて 1 度だけ再試行する。テスト環境専用の回避策で、
配布物には入れない。

## 同梱物

`vendor/link.js` は DS Bot 本体の `link.js`（Apache-2.0）を無改変で同梱している。
出所・版・ハッシュは `NOTICE`、ライセンス全文は `LICENSE` を参照。
