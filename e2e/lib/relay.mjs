// ローカル専用の最小リレー。本番 dsh-relay の代役で、秘密も認証も持たない。
//
// 役割はリンクプロトコル v1 の控制フレームを宛先へ転送することだけ:
//   hello / hello.ack / connect.request / connect.incoming /
//   connect.accepted / connect.rejected / secure.handshake / relay / ping / pong / error
// 中身（Noise IK の平文）は復号できないし、しない。
//
// 本番との差（意図的）:
//   - パス秘密なし（/e2e/v1/link 固定）。127.0.0.1 だけで待つ
//   - IP あたりの接続数・レート制限なし
//   - host が複数デバイスを同時に持つ前提の最小実装（1 deviceId = 1 接続）

import { randomBytes } from 'node:crypto'
import { WebSocketServer } from 'ws'

export const PROTOCOL_VERSION = 1
export const RELAY_CAPABILITY = 'transport.relay'
export const MAX_CONTROL_FRAME_BYTES = 64 * 1024
export const MAX_RELAY_FRAME_BYTES = 1024 * 1024

const newId = () => randomBytes(6).toString('hex')

function envelope(type, payload) {
  return JSON.stringify({
    v: PROTOCOL_VERSION,
    id: newId(),
    type,
    timestamp: Date.now(),
    payload,
  })
}

/** deviceId は端末識別子なので、ログでは末尾だけ残す。 */
export function maskDevice(deviceId) {
  if (typeof deviceId !== 'string' || deviceId.length < 6) return '<none>'
  return `${deviceId.slice(0, 4)}…${deviceId.slice(-4)}`
}

/**
 * リレーを起動する。ポート 0 で OS に空きポートを割り当てさせる。
 * @returns {Promise<{url: string, port: number, close: () => Promise<void>}>}
 */
export async function startRelay({ path = '/e2e/v1/link', log = () => {} } = {}) {
  const wss = new WebSocketServer({ host: '127.0.0.1', port: 0, path })
  /** @type {Map<string, import('ws').WebSocket>} */
  const hosts = new Map()
  /** @type {Map<string, {client: any, host: any, clientDeviceId: string, hostDeviceId: string}>} */
  const connections = new Map()

  await new Promise((resolve, reject) => {
    wss.once('listening', resolve)
    wss.once('error', reject)
  })
  const { port } = wss.address()

  const send = (socket, text) => {
    if (socket !== undefined && socket.readyState === socket.OPEN) socket.send(text)
  }

  wss.on('connection', (socket) => {
    const state = { role: undefined, deviceId: undefined, identityKey: undefined }

    const teardown = (reason) => {
      if (state.role === 'host' && hosts.get(state.deviceId) === socket) hosts.delete(state.deviceId)
      for (const [connectionId, connection] of connections) {
        if (connection.client !== socket && connection.host !== socket) continue
        connections.delete(connectionId)
        const other = connection.client === socket ? connection.host : connection.client
        send(
          other,
          envelope('error', {
            connectionId,
            code: reason ?? 'PEER_GONE',
            message: 'The other end of the relay connection went away.',
          }),
        )
        log({ event: 'closed', connectionId })
      }
    }

    socket.on('close', () => teardown())
    socket.on('error', () => teardown())

    socket.on('message', (data) => {
      let message
      try {
        message = JSON.parse(typeof data === 'string' ? data : data.toString('utf8'))
      } catch {
        socket.close()
        return
      }
      const type = message?.type
      const payload = message?.payload ?? {}

      if (type === 'hello') {
        state.role = payload.role
        state.deviceId = payload.deviceId
        state.identityKey = payload.identityKey
        if (payload.role === 'host') hosts.set(payload.deviceId, socket)
        log({ event: 'hello', role: payload.role, device: maskDevice(payload.deviceId) })
        send(
          socket,
          envelope('hello.ack', {
            protocol: PROTOCOL_VERSION,
            capabilities: [RELAY_CAPABILITY],
            maxControlFrameBytes: MAX_CONTROL_FRAME_BYTES,
            maxRelayFrameBytes: MAX_RELAY_FRAME_BYTES,
          }),
        )
        return
      }

      if (type === 'ping') {
        send(socket, envelope('pong', payload))
        return
      }

      if (type === 'connect.request') {
        const host = hosts.get(payload.hostDeviceId)
        if (host === undefined || host.readyState !== host.OPEN || state.role !== 'client') {
          send(
            socket,
            envelope('connect.rejected', {
              connectionId: '',
              code: 'HOST_OFFLINE',
              message: 'The computer is not connected to the Server.',
            }),
          )
          log({ event: 'connect.request', result: 'HOST_OFFLINE' })
          return
        }
        const connectionId = newId()
        connections.set(connectionId, {
          client: socket,
          host,
          clientDeviceId: state.deviceId,
          hostDeviceId: payload.hostDeviceId,
        })
        log({ event: 'connect.request', connectionId, result: 'forwarded' })
        send(
          host,
          envelope('connect.incoming', {
            connectionId,
            clientDeviceId: state.deviceId,
            clientIdentityKey: state.identityKey,
          }),
        )
        return
      }

      if (type === 'connect.accepted' || type === 'connect.rejected') {
        const connection = connections.get(payload.connectionId)
        if (connection === undefined || connection.host !== socket) {
          log({ event: type, connectionId: payload.connectionId, result: 'unknown' })
          return
        }
        if (type === 'connect.rejected') connections.delete(payload.connectionId)
        log({ event: type, connectionId: payload.connectionId })
        send(connection.client, JSON.stringify(message))
        return
      }

      if (type === 'secure.handshake' || type === 'relay') {
        const connection = connections.get(payload.connectionId)
        if (connection === undefined) {
          send(
            socket,
            envelope('error', {
              connectionId: payload.connectionId,
              code: 'UNKNOWN_CONNECTION',
              message: 'The Server has no such connection.',
            }),
          )
          return
        }
        const other = connection.client === socket ? connection.host : connection.client
        if (other === undefined || other.readyState !== other.OPEN) {
          teardown('PEER_GONE')
          return
        }
        send(other, JSON.stringify(message))
        return
      }

      // 知らない制御フレームは捨てる（本番リレーも同様に転送対象だけ扱う）。
      log({ event: 'ignored', type })
    })
  })

  log({ event: 'relay.listening', port })

  return {
    url: `ws://127.0.0.1:${port}${path}`,
    port,
    async close() {
      for (const socket of wss.clients) socket.terminate()
      await new Promise((resolve) => wss.close(resolve))
    },
  }
}
