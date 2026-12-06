#!/usr/bin/env node
// Phase 1 slice 1 の画面証跡。
//
// 無頭 Linux（Xvfb）で egui 版を起動し、試験用の制御チャネル（BATON_E2E=1）で
// 状態を作ってから画面を取り込む。WebDriver は使わない。
//
//   node app/desktop-egui/scripts/shots.mjs --out EVIDENCE [--display :99]
//
// e2e/ の模擬ホストとリレーは読むだけ（変更しない）。

import { spawn, spawnSync } from 'node:child_process'
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { connect } from 'node:net'

import { startRelay } from '../../../e2e/lib/relay.mjs'
import { startMockHost } from '../../../e2e/lib/mock-host.mjs'

const args = process.argv.slice(2)
const arg = (name, fallback) => {
  const index = args.indexOf(name)
  return index >= 0 && args[index + 1] ? args[index + 1] : fallback
}
const outDir = resolve(arg('--out', 'EVIDENCE'))
const display = arg('--display', ':99')
const repo = resolve(new URL('../../..', import.meta.url).pathname)
const appPath = arg('--app', join(repo, 'app/desktop-egui/target/release/baton-desktop'))
const cliPath = arg('--cli', join(repo, 'app/target/release/baton'))

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
mkdirSync(outDir, { recursive: true })

function control(cmd, value, timeoutMs = 4000) {
  return new Promise((resolve) => {
    const socket = connect({ host: '127.0.0.1', port: 41791 })
    let buffer = ''
    let settled = false
    const done = (value) => {
      if (settled) return
      settled = true
      socket.destroy()
      resolve(value)
    }
    socket.setTimeout(timeoutMs)
    socket.on('connect', () => socket.write(`${JSON.stringify({ cmd, arg: value })}\n`))
    socket.on('data', (chunk) => {
      buffer += chunk.toString('utf8')
      const newline = buffer.indexOf('\n')
      if (newline >= 0) {
        try {
          done(JSON.parse(buffer.slice(0, newline)))
        } catch {
          done(undefined)
        }
      }
    })
    socket.on('timeout', () => done(undefined))
    socket.on('error', () => done(undefined))
    socket.on('close', () => done(undefined))
  })
}

const state = async () => {
  const reply = await control('state')
  return reply?.state ?? {}
}

async function waitFor(predicate, { timeoutMs = 20000, intervalMs = 300, label = 'state' } = {}) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const value = await state()
    if (predicate(value)) return value
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${label}`)
    await sleep(intervalMs)
  }
}

async function shot(name) {
  await sleep(600)
  const path = join(outDir, `design-0.7.0-p1-${name}.png`)
  const found = spawnSync('xdotool', ['search', '--onlyvisible', '--name', '^Baton$'], {
    env: { ...process.env, DISPLAY: display },
    encoding: 'utf8',
  })
  const id = (found.stdout ?? '').trim().split('\n').filter(Boolean).at(-1)
  const target = id ? ['-window', id] : ['-window', 'root']
  const result = spawnSync('import', ['-display', display, ...target, path], { encoding: 'utf8' })
  if (result.status !== 0) {
    throw new Error(`import failed: ${result.stderr?.trim()}`)
  }
  console.log(`shot: ${path}`)
  return path
}

let app
let host
let relay
let work
try {
  relay = await startRelay({})
  host = await startMockHost({ relayUrl: relay.url })
  const pairing = host.newPairing()
  work = mkdtempSync(join(tmpdir(), 'baton-p1-'))
  // ここは spawnSync にしない。リレーは同じ Node プロセスの中で動いているので、
  // イベントループを止めると CLI がリレーに接続できずに固まる。
  const pairRun = spawn(cliPath, ['pair', pairing.uri], {
    env: { ...process.env, BATON_CONFIG_DIR: work },
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  let pairErr = ''
  pairRun.stderr.on('data', (chunk) => {
    pairErr += chunk.toString('utf8')
  })
  const pairCode = await new Promise((resolve) => pairRun.on('exit', resolve))
  if (pairCode !== 0) throw new Error(`pair failed: ${pairErr.trim()}`)
  const configPath = join(work, 'config.json')
  const config = JSON.parse(readFileSync(configPath, 'utf8'))
  config.language = 'ja'
  config.theme = 'dark'
  config.watch_bot = '総指揮'
  writeFileSync(configPath, `${JSON.stringify(config, null, 2)}\n`)
  console.log(`config: ${configPath}`)

  app = spawn(appPath, ['--show'], {
    env: {
      ...process.env,
      DISPLAY: display,
      BATON_E2E: '1',
      BATON_CONFIG_DIR: work,
      WIN_DEV_NO_AUTOHIDE: '1',
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  app.stdout.on('data', (chunk) => process.stdout.write(`[app] ${chunk}`))
  app.stderr.on('data', (chunk) => process.stderr.write(`[app] ${chunk}`))

  await waitFor((s) => s.version !== undefined, { label: 'the control channel' })
  await waitFor((s) => (s.ui?.rows ?? []).some((row) => row.kind === 'bot'), {
    label: 'the bot list',
  })
  await shot('ja-startup')

  await control('input', '@')
  await waitFor((s) => (s.ui?.rows ?? []).every((row) => row.kind === 'bot'))
  await shot('ja-mention')

  await control('input', '')
  await control('select', 'bot:秘書')
  await control('input', '今日の予定を教えて')
  await waitFor((s) => (s.ui?.rows ?? []).some((row) => row.kind === 'send'))
  await shot('ja-send')

  host.askQuestion({
    question: '本日の会議は 14 時からでよろしいですか？',
    options: [{ label: 'はい' }, { label: 'いいえ' }],
  })
  await waitFor((s) => (s.ui?.rows ?? []).some((row) => row.kind === 'card'), {
    label: 'the answer card',
  })
  await control('select', 'card:q-1')
  await waitFor((s) => s.ui?.screen === 'detail', { label: 'the question detail' })
  await shot('ja-card')

  await control('back')
  host.askForm({ title: '経費の申請' })
  await waitFor(
    (s) => (s.ui?.rows ?? []).some((row) => row.kind === 'card' && row.id !== 'q-1'),
    { label: 'the form card' }
  )
  const formCard = (await state()).ui.rows.find((row) => row.kind === 'card' && row.id !== 'q-1')
  await control('select', `card:${formCard.id}`)
  await waitFor((s) => s.ui?.screen === 'detail')
  await shot('ja-form')

  await control('back')
  host.postBotMessage(
    '## 会議のまとめ\n\n- 14:00 から **30 分**\n- 参加者は 5 名\n\n| 議題 | 担当 |\n| --- | --- |\n| 予算 | 経理 |\n\n`baton status` で確認できます。'
  )
  await waitFor((s) => (s.ui?.rows ?? []).some((row) => row.kind === 'reply'), {
    label: 'the reply row',
  })
  const replyRow = (await state()).ui.rows.find((row) => row.kind === 'reply')
  await control('select', `reply:${replyRow.id}`)
  await waitFor((s) => s.ui?.screen === 'detail')
  await shot('ja-reply')

  await control('back')
  await control('settings')
  await waitFor((s) => s.ui?.screen === 'settings')
  await shot('ja-settings')

  for (const language of ['en', 'zh']) {
    await control('back')
    await control('language', language)
    // まず言語の切り替えが届いたことを確かめる（watch_status は同じフレームで消える）。
    await waitFor((s) => s.language === language, { label: `the ${language} switch` })
    // 監視の状態文はバックエンドが 10 秒ごとに作り直す。
    await waitFor((s) => (s.ui?.watch_status ?? '') !== '', {
      timeoutMs: 20000,
      label: `the ${language} watch status`,
    })
    await control('show')
    await shot(`${language}-startup`)
    const card = (await state()).ui.rows.find((row) => row.kind === 'card')
    if (card) {
      await control('select', `card:${card.id}`)
      await waitFor((s) => s.ui?.screen === 'detail')
      await shot(`${language}-card`)
      await control('back')
    }
    await control('settings')
    await sleep(400)
    await shot(`${language}-settings`)
  }

  console.log('done')
} finally {
  if (app) {
    await control('quit')
    await sleep(400)
    app.kill('SIGTERM')
  }
  if (host) await host.close?.()
  if (relay) await relay.close()
}
