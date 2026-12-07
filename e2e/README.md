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

## GUI の試験

- egui 版の画面試験は `.github/workflows/egui-smoke.yml`（egui_kittest・3OS・AccessKit 経由）が担い、
  release.yml の publish のゲートになっている。
- Tauri 版（〜v0.6.3）の WebDriver スモーク（`gui-smoke2.mjs`）と更新試験（`update-e2e.mjs`）は、
  デスクトップが egui に替わったあと 2026-12-07 に削除した（Tauri 版のソースも同時に削除）。
  当時の証跡は `EVIDENCE/gui-smoke2.txt` と git の履歴に残る。
- v0.6.3 からの更新経路（Tauri 版クライアント → egui 版）は `phase0/tauri-update-*.sh` が
  公開済みの Release 資産（v0.6.0 / v0.6.3）で実証する。Tauri のソースは要らない。

## 本番リレー経路の疎通（prod-relay-check.mjs）

ローカルのリレーではなく **本番のリレー**（`wss://relay.fogrex.work/<秘密>/v1/link` →
Cloudflare Tunnel → dsh-gw の Caddy → dsh-relay）に模擬ホストを繋ぎ、CLI で pair → status →
send まで通す。続けて、未ペア鍵（NOT_PAIRED）、秘密なし・誤った秘密の URL の拒否を確かめる。

```sh
WIN_DEV_PROD_RELAY_URL='wss://relay.fogrex.work/<秘密>/v1/link' \
WIN_DEV_BIN=/path/to/win-dev-linux-x86_64 \
OUT_DIR=/tmp/relay-prod node prod-relay-check.mjs
```

- 秘密は環境変数だけで受け取り、出力と JSON は `***` に伏せる（証跡に残さない）
- 本物の DS Bot には繋がない。模擬ホストの鍵は実行のたびに生成する使い捨て
- 使い捨て Pod で回す想定（例: `mvm create ... --profile lightweight` → 実行 → `mvm destroy`）
- 実績: 2026-12-04 に pass=9 fail=0。証跡は `EVIDENCE/relay-prod.txt`
