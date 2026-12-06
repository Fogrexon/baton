# PROTOCOL — win-dev が話す DS Bot リンクプロトコル v1

win-dev は DS Bot 純正スマホアプリと同じプロトコルで、リレーサーバー越しに
デスクトップ側の DS Bot（ホスト）と通信する。正は `ds-bot/link.js`
（クライアント側 `RelayTransport` / `SecureTransport` / `RpcClient`、サーバー側 `HostLink`）。
この文書は Rust 実装（`app/src`）が何をどう再現しているかの設計メモ。

リレーは内容を復号できない。平文に関わる秘密（だれが誰に何を送ったか、鍵）は
両端だけが持つ。リレーはパス秘密（`/<secret>/v1/link`）で入口だけ絞る。

## 1. 全体像

```
win-dev(CLI)                     relay                      DS Bot host
  RelaTransport ──wss──>  /<secret>/v1/link  ──wss──>  HostLink
  SecureTransport（Noise IK, 平文は端末間だけ）
  RpcClient ── rpc.request{meth:"bot"} ──> phone.js callBot → channel.js の endpoint
```

- ホストは常時アウトバウンド接続だけを行う（ポート開放なし）。
- クライアントは `connect.request` を出し、リレーがホストへ `connect.incoming` を渡して対応付ける。

## 2. 制御フレーム

WebSocket の**テキスト**フレームに JSON。封筒は 5 フィールド固定:

```json
{"v":1,"id":"<random>","type":"<type>","timestamp":<ms>,"payload":{...}}
```

| type | 向き | 用途 |
|---|---|---|
| `hello` | 両端 → relay | `{role, deviceId, identityKey, accessToken, protocols:[1], capabilities:["transport.relay"]}` |
| `hello.ack` | relay → 両端 | `{protocol, capabilities, maxControlFrameBytes, maxRelayFrameBytes}` |
| `connect.request` | client → relay | `{hostDeviceId}` |
| `connect.incoming` | relay → host | `{connectionId, clientDeviceId, clientIdentityKey}` |
| `connect.accepted` | host → relay → client | `{connectionId}` |
| `connect.rejected` | host/relay → 相手 | `{connectionId, code, message}`（例 `NOT_PAIRED`, `HOST_OFFLINE`, `HOST_BUSY`） |
| `secure.handshake` | 両端 | `{connectionId, targetDeviceId, step, data(Base64URL)}` |
| `relay` | 両端 | `{connectionId, targetDeviceId, counter, ciphertext(Base64URL)}` |
| `ping` / `pong` | 両者 | relay の死活監視（JSON 制御フレーム。WebSocket の Ping とは別） |
| `error` | relay → 端末 | `{connectionId, code, message}` |

上限: 制御 64 KiB、relay 1 MiB（`hello.ack` の値とプロトコル上限の小さい方）。
`relay` の `counter` は**接続ごとに 0 から単調増加**。受信側は前回より大きいことを要求する。

## 3. 暗号（Noise IK）

- スイート: `Noise_IK_25519_ChaChaPoly_SHA256`
- 役割: クライアント = initiator、ホスト = responder
- クライアントはホストの静的公開鍵をペアリング時に取得済み（IK の `rs`）
- prologue（バイト列そのまま）:

```
DS-BOT-LINK\0v=1\0connection=<connectionId>\0host=<hostDeviceId>\0client=<clientDeviceId>
```

- メッセージ 1: クライアント → ホスト。ペイロードは handshake hello（下記）
- メッセージ 2: ホスト → クライアント。ペイロードはホストの hello（`{name}`）
- 完了後、`remote static` がペアリング時の鍵と一致することを検証する（不一致は `PEER_IDENTITY_MISMATCH`）
- transport メッセージは 48 KiB ごとに分割し、17 バイトのヘッダを付ける:
  magic `DSBF`(4) / version=1(1) / messageId(u32 BE) / index(u16 BE) / total(u16 BE) / totalBytes(u32 BE)。
  受信側は順序・長さ・総数を検査して組み立てる（最大 4 MiB）。

### 端末 ID

```
deviceId = "d-" + base64url( sha256(x25519_public_key)[0..16] )
```

鍵は Base64URL（パディング無し）。ペアリング URI の `host` と `key` はこの関係を満たす必要がある。

## 4. ペアリング

URI 形式（QR に載る）:

```
dsbot://pair?v=1&server=<wss url>&host=<hostDeviceId>&key=<hostPublicKey>&code=<pairing code>&name=<host name>
```

- ホストは `phone-pair` で使い捨てコードを発行する（未使用の間だけ有効、5 分）。
- クライアントは handshake hello に `{"name": "<device name>", "pairingCode": "<code>"}` を載せる。
- ホストは `authorize()` で、既知の端末か・コードが一致するかを判定。成功で端末を登録し、コードを消費する。
- 未登録かつコード無し（または消費済み）→ `NOT_PAIRED` で `connect.rejected`。
- `server` にはリレーの URL がそのまま入るため、クライアントはパス秘密を別途持たない。

## 5. RPC

handshake 完了後の平文は `rpc.*` メッセージ（制御フレームと同じ封筒）:

```json
{"v":1,"id":"<id>","type":"rpc.request","timestamp":<ms>,"payload":{"method":"bot","params":{...}}}
```

- ホストが受ける method は `bot` のみ。それ以外は `METHOD_NOT_FOUND`。
- `params` は `{endpoint, payload, state?}`。`endpoint` はホストの channel.js と同じ名前。
- 応答: `rpc.response {requestId, result}` または `rpc.error {requestId, code, message}`。
- `result` の形は `{ok:true, value}` / `{ok:false, error:{code,message,details}}`。

### 本実装が使う endpoint

| endpoint | payload | 返り値 |
|---|---|---|
| `state` | なし | `{revision, bots:[{id,name,sessionId,model,...}], work:{bots:{...}}, ...}` |
| `send` | `{sessionId, text, mode:"queue"}` | `true`（受理しただけ。返信は `chat` で読む） |
| `chat` | `{botId, cursor?}` | `{sessionId, items:[{kind:"user"/"bot", text, time}], cursor}` |

- Bot 名 → `sessionId` の解決は `state` の `bots[]` を名前一致で引く。
- 返信の待ち合わせは `chat` の新着 `kind:"bot"` を一定間隔で読み、文面が安定したら表示する
  （v0.1 はポーリング。`event` の購読はしていない）。

## 6. ローカル保存

`dirs::config_dir()/win-dev/config.json`（Unix は 0600、ディレクトリ 0700）。

```json
{
  "version": 1,
  "identity": {"device_id": "d-...", "public_key": "...", "private_key": "..."},
  "host": {"server": "wss://relay.../<secret>/v1/link", "device_id": "d-...", "identity_key": "...", "name": "..."},
  "paired_at": 1700000000000
}
```

- 秘密鍵はこのファイルだけに置く。ログ・表示・コミットには出さない。
- `win-dev status` の表示ではサーバ URL のパスを `***` で伏せる。
- `WIN_DEV_CONFIG_DIR` でディレクトリを差し替えられる（相互接続試験で使用）。

## 7. CLI

```
win-dev pair <dsbot://...>     ペアリング（成功時に state を 1 回読んで疎通確認）
win-dev status                 接続して Bot 一覧と状態を表示
win-dev send --to <Bot名> [--no-wait] [--timeout 300] <text>...
```

終了コード: 0 成功 / 1 エラー（接続・RPC 含む） / 3 返信待ちのタイムアウト。

## 8. 質問カードと show_view（0.3.0）

ホスト側の形（channel.js / tools.js）:

- `state.questions` = `{ sessionId: { id, question, detail?, options:[{label,description?}],
  multiSelect, allowCustom?, askedAt } }`
- `state.views` = `{ sessionId: { id, title, view, askedAt } }`
- 回答は `bot` RPC の endpoint で送る（形は本体 client の `answerQuestion` / `answerView` と同じ）:
  - `answer-question` `{sessionId, questionId, answer:{selected:[label...], custom?}}`
    （multiSelect は selected に複数。allowCustom は custom か selected のどちらかで足りる）
  - `view-reply` `{sessionId, viewId, action:<component id>, values:...}`
    - options: `{selected:[label]}` / confirm: `{confirmed:bool}` / submit: `{}`
    - form: `{fields:{id:text}}`、キャンセルは `{canceled:true}`
    - 入力（slider/number/choice/toggle）があれば、どの action でも `{inputs:{id:value}}` を足す

**phone 種別でも取れる理由**: `phone.js` の `remoteState()` が削るのは `userQuestions` と
`sessionQueues` で、view() が返す `questions` / `views` は削られない。したがって端末種別が phone の
win-dev でも `state` からそのまま読める（browser 種別でも同様だが、browser は
`state`/`send` に別の制限がかかるため phone を使う）。

表示の対応:

| ノード | ランチャーでの扱い |
|---|---|
| `options` | 選択肢ごとにボタン。`selected:[label]` を送る（multi でも 1 つずつ） |
| `confirm` | 肯定/否定の 2 ボタン。`confirmed:true/false` |
| `submit` | 1 ボタン。`values:{}` |
| `form` | 各 field を入力欄にし、submitLabel で `{fields:{id:text}}`、cancelLabel で `{canceled:true}` |
| `text` / `callout` / `metric` / `progress` / `table` / `chart` / `sources` / `html` | 読み取り専用の注記として表示 |
| `slider` / `number` / `choice` / `toggle` | 窓内で編集でき、送信時に `{inputs:{id:value}}` として付く |

## 9. 常駐監視（0.3.0）

リレーは**同じ端末 ID の 2 本目の接続で 1 本目を切る**（`replaced`）。そのため
win-dev は接続を 1 本だけ持ち、監視と操作（send / status / 回答）が同じトンネルを使う。
監視は 10 秒ごとに `state` と `chat`（`watch_bot` で指定した Bot。未設定なら監視しない）を読み、差分だけを通知する。

## 10. 未実装（今後）

- イベント購読（`live` の push）。今は state / chat のポーリング
- 画像・ファイル送信（`image` / `file` endpoint と staging）
- `show_view` の form / inputs の編集（今はホストの既定値で確定）
