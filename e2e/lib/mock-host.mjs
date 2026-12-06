// 模擬 DS Bot ホスト。DS Bot 本体 link.js の HostLink に 'bot' RPC の固定応答を載せる。
//
// 返すもの（E2E で観測する範囲だけ）:
//   state → Bot 3 体（総指揮 / 秘書 / pilot）
//   send  → true（会話に user + bot の 2 項目を積む）
//   chat  → その会話（kind: user / bot）
//   state.questions → GUI の「回答待ちカード」用（askQuestion() で 1 枚置く）
//   answer-question → 回答を受け取って記録し、カードを消す
// それ以外の endpoint は bot/refused を返す（本物の host と同じく黙って成功にしない）。

import { WebSocket } from 'ws'

// Node 20 には WebSocket が無いので、ws をグローバルに入れてから link.js を読み込む。
globalThis.WebSocket = WebSocket
const { DeviceRegistry, HostLink, deviceIdFor, generateKeyPair, pairingUri } = await import(
  '../vendor/link.js'
)

export const BOTS = [
  { id: 'bot-main', name: '総指揮', sessionId: 'sess-main', model: 'deepseek-flash' },
  { id: 'bot-secretary', name: '秘書', sessionId: 'sess-sec', model: 'glm-flash' },
  { id: 'bot-pilot', name: 'pilot', sessionId: 'sess-pilot', model: 'deepseek-flash' },
]

export const ARTICLE = 'e2e'

/** 固定返信。送った文をそのまま返すので、クライアント側で一致を確認できる。 */
export function fixedReply(text) {
  return `受け取りました: ${text}`
}

/**
 * 模擬ホストを起動してリレーに繋ぐ。online になるまで待って返す。
 * @returns {Promise<{
 *   deviceId: string,
 *   newPairing: (ttlMs?: number) => {code: string, uri: string},
 *   sent: () => string[],
 *   stop: () => Promise<void>,
 *   stats: () => object,
 * }>}
 */
export async function startMockHost({ relayUrl, log = () => {} }) {
  if (typeof relayUrl !== 'string' || relayUrl.length === 0) {
    throw new Error('relayUrl is required')
  }

  const keys = generateKeyPair()
  const identity = { deviceId: deviceIdFor(keys.publicKey), publicKey: keys.publicKey, privateKey: keys.privateKey }

  const registry = new DeviceRegistry([], (devices) => log({ event: 'devices', paired: devices.length }))
  /** true の間はハンドシェイクに答えない（クライアントは無言でタイムアウトする）。 */
  const stall = { value: false }
  /**
   * true の間は「コードが合わない」ときに拒否フレームを返さずに黙る。
   * 本番のリレー経由では、ホストが connect.accepted の後に出す connect.rejected が
   * クライアントに届かず、クライアントは約 10 秒待ってタイムアウトする（W201 の実測）。
   * ローカルの最小リレーはそのフレームも転送してしまうので、本番の見え方に合わせる。
   */
  const silent = { value: false }

  /** @type {Record<string, Array<{kind: string, text: string, time: number}>>} */
  const chats = Object.fromEntries(BOTS.map((bot) => [bot.id, []]))
  /** @type {string[]} */
  const sentTexts = []
  /** 宛先（Bot 名）つきの送信。@ の宛先が効いているかを実機で見るため（v0.6.3）。 */
  /** @type {Array<{bot: string, text: string}>} */
  const sentMessages = []
  /** @type {Record<string, object>} sessionId -> 回答待ちカード */
  const questions = {}
  /** @type {Record<string, object>} sessionId -> 回答待ちの show_view カード */
  const views = {}
  /** @type {Array<{sessionId: string, viewId: string, action: string, values: unknown}>} */
  const viewReplies = []
  /** @type {Array<{sessionId: string, questionId: string, answer: unknown}>} */
  const answers = []
  let questionSeq = 0
  let revision = 7

  const state = () => ({
    revision,
    mainBotId: 'bot-main',
    mainBotIds: ['bot-main'],
    bots: BOTS,
    work: { bots: {} },
    prefs: {},
    questions,
    views,
  })

  function answer(endpoint, payload) {
    switch (endpoint) {
      case 'state':
        return { ok: true, value: state() }
      case 'send': {
        const sessionId = payload?.sessionId
        const text = payload?.text
        if (typeof sessionId !== 'string' || typeof text !== 'string' || text.trim() === '') {
          return { ok: false, error: { code: 'bot/invalid', message: 'Nothing to send', details: {} } }
        }
        const bot = BOTS.find((candidate) => candidate.sessionId === sessionId)
        if (bot === undefined) {
          return { ok: false, error: { code: 'bot/not-found', message: 'Unknown Session', details: {} } }
        }
        sentTexts.push(text)
        sentMessages.push({ bot: bot.name, text })
        log({ event: 'bot.send', bot: bot.name, chars: text.length })
        const time = Date.now()
        chats[bot.id].push({ kind: 'user', text, time })
        chats[bot.id].push({ kind: 'bot', text: fixedReply(text), time: time + 1 })
        revision += 1
        return { ok: true, value: true }
      }
      case 'chat': {
        const bot = BOTS.find((candidate) => candidate.id === payload?.botId)
        if (bot === undefined) {
          return { ok: false, error: { code: 'bot/not-found', message: 'Unknown Bot', details: {} } }
        }
        return { ok: true, value: { sessionId: bot.sessionId, items: chats[bot.id], cursor: null } }
      }
      case 'view-reply': {
        const sessionId = payload?.sessionId
        const viewId = payload?.viewId
        if (typeof sessionId !== 'string' || typeof viewId !== 'string') {
          return { ok: false, error: { code: 'bot/invalid', message: 'No view to answer', details: {} } }
        }
        viewReplies.push({ sessionId, viewId, action: payload?.action, values: payload?.values })
        delete views[sessionId]
        revision += 1
        log({ event: 'bot.view-reply', viewId, action: payload?.action })
        return { ok: true, value: true }
      }
      case 'answer-question': {
        const sessionId = payload?.sessionId
        const questionId = payload?.questionId
        if (typeof sessionId !== 'string' || typeof questionId !== 'string') {
          return { ok: false, error: { code: 'bot/invalid', message: 'No question to answer', details: {} } }
        }
        const card = questions[sessionId]
        if (card === undefined || card.id !== questionId) {
          return { ok: false, error: { code: 'bot/not-found', message: 'That question is gone', details: {} } }
        }
        answers.push({ sessionId, questionId, answer: payload?.answer })
        delete questions[sessionId]
        revision += 1
        log({ event: 'bot.answer-question', questionId, answer: payload?.answer })
        return { ok: true, value: true }
      }
      default:
        return {
          ok: false,
          error: { code: 'bot/refused', message: `not implemented in the mock: ${endpoint}`, details: {} },
        }
    }
  }

  const link = new HostLink({
    url: relayUrl,
    identity,
    accessToken: 'e2e-access-token',
    name: 'mock-host',
    admits: (deviceId, identityKey) => registry.admits(deviceId, identityKey),
    authorize: (deviceId, identityKey, hello) => {
      if (silent.value) {
        const ok = registry.authorize(deviceId, identityKey, hello)
        if (!ok) {
          // 拒否もせず、切らず、黙って待たせる（本番のリレー越しの見え方）。
          log({ event: 'host.silent-reject', device: String(deviceId).slice(0, 12) })
          return new Promise(() => {})
        }
        return true
      }
      if (stall.value) {
        // 拒否フレームを返さずに黙って待たせる。クライアント側は「時間切れ」になる。
        log({ event: 'host.stall', device: String(deviceId).slice(0, 12) })
        return new Promise(() => {})
      }
      return registry.authorize(deviceId, identityKey, hello)
    },
    handle: async (method, params) => {
      if (method !== 'bot') {
        throw Object.assign(new Error(`Unknown method ${method}`), { code: 'METHOD_NOT_FOUND' })
      }
      return answer(String(params?.endpoint ?? ''), params?.payload)
    },
    onReadyCount: (count) => log({ event: 'host.ready', devices: count }),
    onStatus: (status) => log({ event: 'host.status', status }),
  })

  link.start()
  await link.waitOnline(20_000)

  return {
    deviceId: identity.deviceId,
    newPairing(ttlMs = 10 * 60 * 1000) {
      const pairing = registry.openPairing(ttlMs)
      return {
        code: pairing.code,
        uri: pairingUri({
          server: relayUrl,
          hostDeviceId: identity.deviceId,
          hostKey: identity.publicKey,
          name: 'mock-host',
          code: pairing.code,
        }),
      }
    },
    sent: () => [...sentTexts],
    /** 宛先つきの送信履歴（`@` の二重付与を見る）。 */
    sentTo: () => sentMessages.map((item) => ({ ...item })),
    /** 登録済みの端末を忘れる（未登録の端末 × 誤ったコードを作る）。 */
    forgetDevices() {
      registry.devices.clear()
      registry.onChange?.(registry.list())
      log({ event: 'host.forget', paired: 0 })
    },
    /** 本番のリレー経由と同じ「拒否フレームが届かない」状況を作る。 */
    silentWrongCode(on = true) {
      silent.value = on !== false
      log({ event: 'host.silent-mode', on: silent.value })
    },
    /** 本物のホストが黙って切る状況を作る（案内文が pair 以外に出ないことの確認用）。 */
    stallHandshake(on = true) {
      stall.value = on !== false
      log({ event: 'host.stall-mode', on: stall.value })
    },
    /** 回答待ちカードを 1 枚置く（GUI は 10 秒間隔の state ポーリングで拾う）。 */
    askQuestion({
      question = 'e2e の確認です。よろしいですか？',
      options = [{ label: 'はい' }, { label: 'いいえ' }],
      multiSelect = false,
      allowCustom = false,
      sessionId = 'sess-main',
    } = {}) {
      questionSeq += 1
      const id = `q-${questionSeq}`
      questions[sessionId] = { id, question, options, multiSelect, allowCustom, askedAt: Date.now() }
      log({ event: 'host.ask', id })
      return id
    },
    answers: () => [...answers],
    viewReplies: () => [...viewReplies],
    /** show_view のフォームカードを 1 枚置く。 */
    askForm({
      title = 'e2e のフォーム',
      notes = ['e2e から送った確認フォームです'],
      formId = 'e2e-form',
      fields = [
        { id: 'name', label: 'お名前', placeholder: 'e2e-name', value: '' },
        { id: 'memo', label: 'メモ', placeholder: 'e2e-memo', value: '', multiline: false },
      ],
      submitLabel = 'フォームを送信',
      cancelLabel = 'キャンセル',
      sessionId = 'sess-main',
    } = {}) {
      questionSeq += 1
      const id = `v-${questionSeq}`
      views[sessionId] = {
        id,
        title,
        askedAt: Date.now(),
        view: {
          type: 'stack',
          children: [
            { type: 'text', text: notes[0] ?? '' },
            { type: 'form', id: formId, fields, submitLabel, cancelLabel },
          ],
        },
      }
      log({ event: 'host.askForm', id })
      return id
    },
    /** 監視（新着通知）の試験用: 総指揮の会話に bot 発言を 1 件積む。 */
    postBotMessage(text) {
      chats['bot-main'].push({ kind: 'bot', text, time: Date.now() })
      revision += 1
      log({ event: 'host.post', chars: text.length })
      return true
    },
    stats: () => ({
      deviceId: identity.deviceId,
      questions: Object.keys(questions).length,
      views: Object.keys(views).length,
      answers: answers.length,
      viewReplies: viewReplies.length,
      paired: registry.list().length,
      revision,
      connected: link.connectedDevices().length,
      sent: sentTexts.length,
    }),
    async stop() {
      await link.stop()
    },
  }
}
