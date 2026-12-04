// 模擬ホスト v0.4.0: 回答カードを同時に 2 枚（multiSelect 質問 + form 付き view）出し、
// 返信は 6 秒遅らせる（「返信待ち」の表示確認用）。ダッシュボードのスクショ撮影用。
import { WebSocket } from 'ws'
import { writeFileSync } from 'node:fs'

globalThis.WebSocket = WebSocket
const { DeviceRegistry, HostLink, deviceIdFor, generateKeyPair, pairingUri } = await import('./link.js')

const server = process.env.RELAY_URL
const outFile = process.env.PAIRING_FILE || '/tmp/pairing.txt'
if (!server) { console.error('RELAY_URL is required'); process.exit(1) }

const keys = generateKeyPair()
const identity = { deviceId: deviceIdFor(keys.publicKey), ...keys }
const registry = new DeviceRegistry([], (devices) => {
  console.error(`HOST: devices now ${devices.length}`)
})
const pairing = registry.openPairing(10 * 60 * 1000)
writeFileSync(outFile, pairingUri({ server, hostDeviceId: identity.deviceId, hostKey: identity.publicKey, name: 'mock-host', code: pairing.code }) + '\n')
console.error(`HOST: identity ${identity.deviceId}`)

const bots = [
  { id: 'bot-main', name: '総指揮', sessionId: 'sess-main', model: 'deepseek-flash', color: 'blue' },
  { id: 'bot-secretary', name: '秘書', sessionId: 'sess-sec', model: 'glm-flash', color: 'green' },
  { id: 'bot-pilot', name: 'pilot', sessionId: 'sess-pilot', model: 'deepseek-flash', color: 'orange' },
]
const chats = {
  'bot-main': [
    { kind: 'user', text: '（前の会話）', time: 1 },
    { kind: 'bot', text: '前の返信です。', time: 2 },
  ],
  'bot-secretary': [],
  'bot-pilot': [],
}
const state = {
  revision: 7,
  mainBotId: 'bot-main',
  mainBotIds: ['bot-main'],
  bots,
  work: { bots: { 'bot-main': { turn: { startedAt: Date.now() } } } },
  prefs: {},
  questions: {
    'sess-main': {
      id: 'question-multi',
      question: 'どの案で進めますか？（複数選択）',
      detail: '複数選べます。あとから変更できます。',
      options: [
        { label: 'A案', description: '速い' },
        { label: 'B案', description: '丁寧' },
        { label: 'C案', description: '安い' },
      ],
      multiSelect: true,
      allowCustom: true,
      askedAt: Date.now() - 60_000,
    },
  },
  views: {
    'sess-pilot': {
      id: 'view-form',
      title: 'デプロイ設定',
      askedAt: Date.now() - 30_000,
      view: {
        type: 'stack',
        children: [
          { type: 'text', text: '本番に反映する前に設定を確認してください。' },
          { type: 'slider', id: 'ratio', label: '比率', min: 0, max: 10, value: 3 },
          { type: 'number', id: 'count', label: '件数', min: 1, max: 9, value: 2, unit: '件' },
          { type: 'choice', id: 'mode', label: '方式', options: [
            { label: '速い', value: 'fast' }, { label: '丁寧', value: 'slow' },
          ] },
          { type: 'toggle', id: 'dry', label: 'dry-run', value: true },
          { type: 'form', id: 'form-1', submitLabel: '送信する', cancelLabel: 'やめる', fields: [
            { id: 'name', label: '名前', placeholder: '例: api' },
            { id: 'memo', label: 'メモ', multiline: true },
          ] },
        ],
      },
    },
  },
}

const markdownReply = [
  '## 結果',
  '- 会議は 15 時から',
  '- 資料は `shared/agenda.md`',
  '',
  '**重要**: 参加者は [こちら](https://example.com/room) から入室してください。',
  '',
  '```sh',
  'win-dev send --to 総指揮 "room open"',
  '```',
].join('\n')

function answer(endpoint, payload) {
  switch (endpoint) {
    case 'state':
      return { ok: true, value: state }
    case 'send': {
      const sid = payload?.sessionId
      const text = payload?.text
      if (typeof sid !== 'string' || typeof text !== 'string' || !text.trim()) {
        return { ok: false, error: { code: 'bot/invalid', message: 'Nothing to send', details: {} } }
      }
      const bot = bots.find(b => b.sessionId === sid)
      if (!bot) return { ok: false, error: { code: 'bot/not-found', message: 'Unknown Session', details: {} } }
      console.error(`HOST: send to ${bot.name} (${text.length} chars)`)
      chats[bot.id].push({ kind: 'user', text, time: Date.now() })
      setTimeout(() => {
        chats[bot.id].push({ kind: 'bot', text: markdownReply, time: Date.now() })
        console.error(`HOST: replied to ${bot.name}`)
      }, 6000)
      return { ok: true, value: true }
    }
    case 'chat': {
      const bot = bots.find(b => b.id === payload?.botId)
      if (!bot) return { ok: false, error: { code: 'bot/not-found', message: 'Unknown Bot', details: {} } }
      return { ok: true, value: { sessionId: bot.sessionId, items: chats[bot.id], cursor: null } }
    }
    case 'answer-question': {
      const sid = String(payload?.sessionId ?? '')
      const card = state.questions[sid]
      if (!card || card.id !== payload?.questionId) {
        return { ok: false, error: { code: 'bot/stale', message: 'This question is no longer open', details: {} } }
      }
      console.error(`HOST: answer-question selected=${JSON.stringify(payload?.answer?.selected ?? [])} custom=${JSON.stringify(payload?.answer?.custom ?? '')}`)
      delete state.questions[sid]
      state.revision += 1
      return { ok: true, value: true }
    }
    case 'view-reply': {
      const sid = String(payload?.sessionId ?? '')
      const card = state.views[sid]
      if (!card || card.id !== payload?.viewId) {
        return { ok: false, error: { code: 'bot/stale', message: 'This view is no longer open', details: {} } }
      }
      console.error(`HOST: view-reply action=${payload?.action} values=${JSON.stringify(payload?.values ?? {})}`)
      delete state.views[sid]
      state.revision += 1
      return { ok: true, value: true }
    }
    default:
      return { ok: false, error: { code: 'bot/refused', message: `not implemented in the mock: ${endpoint}`, details: {} } }
  }
}

const link = new HostLink({
  url: server,
  identity,
  accessToken: 'mock-access-token',
  name: 'mock-host',
  admits: (deviceId, key) => registry.admits(deviceId, key),
  authorize: (deviceId, key, hello) => registry.authorize(deviceId, key, hello),
  handle: async (method, params) => {
    if (method !== 'bot') throw Object.assign(new Error(`Unknown method ${method}`), { code: 'METHOD_NOT_FOUND' })
    return answer(String(params?.endpoint ?? ''), params?.payload)
  },
  onReadyCount: (count) => console.error(`HOST: ready devices ${count}`),
  onStatus: (status) => console.error(`HOST: link status ${status}`),
})
link.start()
console.error('HOST: started')
process.on('SIGTERM', async () => { await link.stop(); process.exit(0) })
