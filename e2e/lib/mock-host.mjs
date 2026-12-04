// 模擬 DS Bot ホスト。DS Bot 本体 link.js の HostLink に 'bot' RPC の固定応答を載せる。
//
// 返すもの（E2E で観測する範囲だけ）:
//   state → Bot 3 体（総指揮 / 秘書 / pilot）
//   send  → true（会話に user + bot の 2 項目を積む）
//   chat  → その会話（kind: user / bot）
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

  /** @type {Record<string, Array<{kind: string, text: string, time: number}>>} */
  const chats = Object.fromEntries(BOTS.map((bot) => [bot.id, []]))
  /** @type {string[]} */
  const sentTexts = []
  let revision = 7

  const state = () => ({
    revision,
    mainBotId: 'bot-main',
    mainBotIds: ['bot-main'],
    bots: BOTS,
    work: { bots: {} },
    prefs: {},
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
    authorize: (deviceId, identityKey, hello) => registry.authorize(deviceId, identityKey, hello),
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
    stats: () => ({
      deviceId: identity.deviceId,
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
