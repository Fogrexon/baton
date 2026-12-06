#!/usr/bin/env node
// Phase 1 slice 2 の画面証跡（設定 / ペアリング / 更新 / トースト / エラーバウンダリ）。
//
// 無頭 Linux（Xvfb）で egui 版を起動し、試験用の制御チャネル（BATON_E2E=1）で
// 状態を作ってから画面を取り込む。WebDriver は使わない。
//
//   node app/desktop-egui/scripts/shots-p2.mjs --out EVIDENCE [--display :99]
//
// 更新は本物の流れを通す: ローカルの HTTP で latest.json を配り、minisign で
// 署名した配布物をダウンロード → 検証 → APPIMAGE の差し替えまで行う。
// 署名鍵は試験用に毎回作り直し、`BATON_UPDATE_PUBKEY`（BATON_E2E=1 のときだけ有効）
// で検証鍵を差し替える。本番の鍵は使わない。
//
// e2e/ の模擬ホストとリレーは読むだけ（変更しない）。

import { spawn, spawnSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { createServer } from 'node:http'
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
const appPath = arg('--app', join(repo, 'app/desktop-egui/target/debug/baton-desktop'))
const cliPath = arg('--cli', join(repo, 'app/target/debug/baton'))
const prefix = 'design-0.7.0-p2'
const feedPort = Number(arg('--port', '8799'))

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
mkdirSync(outDir, { recursive: true })

const shots = []
const record = (name, state, geometry, extra = {}) => {
  shots.push({ name, ...extra, geometry, window: state?.ui?.window ?? null, screen: state?.ui?.screen })
}

function control(cmd, value, timeoutMs = 4000) {
  return new Promise((resolve) => {
    const socket = connect({ host: '127.0.0.1', port: 41791 })
    let buffer = ''
    let settled = false
    const done = (result) => {
      if (settled) return
      settled = true
      socket.destroy()
      resolve(result)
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

const state = async () => (await control('state'))?.state ?? {}

async function waitFor(predicate, { timeoutMs = 20000, intervalMs = 250, label = 'state' } = {}) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const value = await state()
    if (predicate(value)) return value
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${label}`)
    await sleep(intervalMs)
  }
}

function windowGeometry() {
  const env = { ...process.env, DISPLAY: display }
  const found = spawnSync('xdotool', ['search', '--onlyvisible', '--name', '^Baton$'], {
    env,
    encoding: 'utf8',
  })
  const id = (found.stdout ?? '')
    .trim()
    .split('\n')
    .filter(Boolean)
    .at(-1)
  if (!id) return null
  const geometry = spawnSync('xdotool', ['getwindowgeometry', '--shell', id], {
    env,
    encoding: 'utf8',
  })
  const values = {}
  for (const line of (geometry.stdout ?? '').split('\n')) {
    const match = /^([A-Z]+)=(-?\d+)$/.exec(line.trim())
    if (match) values[match[1]] = Number(match[2])
  }
  return { x: values.X, y: values.Y, width: values.WIDTH, height: values.HEIGHT, id }
}

async function shot(name, extra = {}) {
  await sleep(500)
  const current = await state()
  const geometry = windowGeometry()
  const path = join(outDir, `${prefix}-${name}.png`)
  const crop = geometry
    ? ['-window', 'root', '-crop', `${geometry.width}x${geometry.height}+${geometry.x}+${geometry.y}`, '+repage']
    : ['-window', 'root']
  const result = spawnSync('import', ['-display', display, ...crop, path], { encoding: 'utf8' })
  if (result.status !== 0) throw new Error(`import failed: ${result.stderr?.trim()}`)
  record(name, current, geometry, extra)
  console.log(`shot: ${path}  window=${geometry?.width}x${geometry?.height}`)
  return path
}

/** 更新の配信（latest.json + 署名つきの配布物）。配布物は進捗が見えるよう絞って送る。 */
function startFeed() {
  const keys = mkdtempSync(join(tmpdir(), 'baton-p2-keys-'))
  const publicKey = join(keys, 'minisign.pub')
  const secretKey = join(keys, 'minisign.key')
  const artifact = join(keys, 'Baton.AppImage')
  spawnSync('minisign', ['-G', '-p', publicKey, '-s', secretKey, '-W'])
  // 2.5MB のダミー配布物（APPIMAGE をこの中身で置き換える。実行はしない）。
  writeFileSync(artifact, randomBytes(2.5 * 1024 * 1024))
  const signaturePath = `${artifact}.minisig`
  spawnSync('minisign', ['-S', '-s', secretKey, '-m', artifact, '-x', signaturePath])

  const pubkey = Buffer.from(readFileSync(publicKey, 'utf8'), 'utf8').toString('base64')
  const signature = Buffer.from(readFileSync(signaturePath, 'utf8'), 'utf8').toString('base64')
  const version = '0.7.0-beta.9'
  const manifest = {
    version,
    notes:
      '## 0.7.0-beta.9\n\n- 設定・ペアリング・更新の画面を追加\n- 送信先は送信後に既定へ戻る\n\n`baton status` で確認できます。',
    platforms: {
      'linux-x86_64-appimage': {
        signature,
        url: `http://127.0.0.1:${feedPort}/Baton.AppImage`,
      },
    },
  }
  const server = createServer((request, response) => {
    if (request.url === '/latest.json') {
      response.writeHead(200, { 'content-type': 'application/json' })
      response.end(JSON.stringify(manifest))
      return
    }
    if (request.url === '/Baton.AppImage') {
      const body = readFileSync(artifact)
      response.writeHead(200, {
        'content-type': 'application/octet-stream',
        'content-length': String(body.length),
      })
      // 1.6MB/s 程度に絞る（進捗バーの証跡を撮る時間を作る）。
      let offset = 0
      const timer = setInterval(() => {
        if (offset >= body.length) {
          clearInterval(timer)
          response.end()
          return
        }
        const chunk = body.subarray(offset, offset + 64 * 1024)
        offset += chunk.length
        response.write(chunk)
      }, 40)
      request.on('close', () => clearInterval(timer))
      return
    }
    response.writeHead(404)
    response.end('not found')
  })
  return new Promise((resolve) => {
    server.listen(feedPort, '127.0.0.1', () => resolve({ server, pubkey, version }))
  })
}

function startApp(work, env) {
  const child = spawn(appPath, ['--show'], {
    env: {
      ...process.env,
      DISPLAY: display,
      BATON_E2E: '1',
      BATON_CONFIG_DIR: work,
      WIN_DEV_NO_AUTOHIDE: '1',
      ...env,
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  child.stdout.on('data', (chunk) => process.stdout.write(`[app] ${chunk}`))
  child.stderr.on('data', (chunk) => process.stderr.write(`[app] ${chunk}`))
  return child
}

async function stopApp(app) {
  if (!app) return
  await control('quit')
  await sleep(500)
  app.kill('SIGTERM')
  await sleep(300)
}

const stage = (name) => console.log(`[stage] ${name}`)

let app
let host
let relay
let feed
let work
const checks = {}
try {
  stage('relay')
  relay = await startRelay({})
  stage('mock host')
  host = await startMockHost({ relayUrl: relay.url })
  stage('update feed')
  feed = await startFeed()

  stage('pair the CLI')
  const pairing = host.newPairing()
  work = mkdtempSync(join(tmpdir(), 'baton-p2-'))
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

  // 設定を証跡向けに整える（既定の送信先つき・自動確認は止めて手動で進める）。
  const configPath = join(work, 'config.json')
  const config = JSON.parse(readFileSync(configPath, 'utf8'))
  config.language = 'ja'
  config.theme = 'dark'
  config.watch_bot = '総指揮'
  config.default_bot = '秘書'
  config.update_check = false
  config.update_apply = true
  writeFileSync(configPath, `${JSON.stringify(config, null, 2)}\n`)
  const appImage = join(work, 'Baton.AppImage')
  writeFileSync(appImage, 'placeholder')

  stage('start the app')
  const appEnv = {
    BATON_UPDATE_ENDPOINT: `http://127.0.0.1:${feedPort}/latest.json`,
    BATON_UPDATE_PUBKEY: feed.pubkey,
    APPIMAGE: appImage,
  }
  app = startApp(work, appEnv)
  await waitFor((s) => s.version !== undefined, { label: 'the control channel' })
  await waitFor((s) => (s.ui?.rows ?? []).some((row) => row.kind === 'bot'), {
    label: 'the bot list',
  })

  /* ---- v0.6.2 の送信先（候補から選ぶのは一時的 / 成功後に既定へ戻る） ---- */
  checks.default_bot = (await state()).ui.default_bot
  await control('input', '@')
  await waitFor((s) => (s.ui?.rows ?? []).some((row) => row.kind === 'bot'), {
    label: 'the mention candidates',
  })
  await control('select', 'bot:総指揮')
  await waitFor((s) => s.ui?.target === '総指揮', { label: 'the temporary target' })
  const temporary = await state()
  checks.temporary_target = temporary.ui.target
  checks.temporary_kept_default = temporary.ui.default_bot
  await control('input', 'こんにちは')
  await control('enter')
  const reverted = await waitFor((s) => s.ui.target === '秘書', {
    timeoutMs: 20000,
    label: 'the target going back to the default',
  })
  checks.target_after_reply = reverted.ui.target

  // 窓は中身に合わせて伸縮する（560 の上限だけ。描画は窓の実サイズ）。
  await control('bots', '')
  const shrunk = await waitFor((s) => (s.ui?.window?.height ?? 560) < 560, {
    label: 'the window shrinking',
  })
  const shrunkGeometry = windowGeometry()
  checks.window_shrink = {
    state: shrunk.ui.window.height,
    geometry: shrunkGeometry?.height ?? null,
    matches:
      shrunkGeometry != null && Math.abs(shrunkGeometry.height - shrunk.ui.window.height) <= 1,
  }
  await control('bots', '総指揮,秘書,pilot')
  await waitFor((s) => (s.ui?.rows ?? []).some((row) => row.kind === 'bot'))

  stage('settings')
  /* ---- 設定（3 言語） ---- */
  await control('settings')
  await waitFor((s) => s.ui?.screen === 'settings')
  await shot('01-settings-ja')
  await control('language', 'en')
  await waitFor((s) => s.language === 'en', { label: 'the English switch' })
  await shot('02-settings-en')
  await control('language', 'zh')
  await waitFor((s) => s.language === 'zh', { label: 'the Chinese switch' })
  await shot('03-settings-zh')
  await control('language', 'ja')
  await waitFor((s) => s.language === 'ja')
  await control('back')
  await waitFor((s) => s.ui?.screen === 'palette')

  stage('pairing')
  /* ---- ペアリング（待ち → 10 秒で案内） ---- */
  await control('target', '')
  host.stallHandshake(true)
  const stalled = host.newPairing()
  await control('input', `pair ${stalled.uri}`)
  await waitFor((s) => (s.ui?.input ?? '').startsWith('pair '), {
    label: 'the pair command in the input',
  })
  await control('enter')
  let pairingPolls = 0
  await waitFor(
    (s) => {
      pairingPolls += 1
      if (pairingPolls % 10 === 0) {
        console.log(
          'pairing:',
          JSON.stringify({ screen: s.ui?.screen, input: s.ui?.input, pairing: s.ui?.pairing })
        )
      }
      return s.ui?.pairing === 'waiting'
    },
    { label: 'the pairing spinner' }
  )
  await shot('04-pairing-waiting')
  const failed = await waitFor((s) => s.ui?.pairing === 'failed', {
    timeoutMs: 25000,
    label: 'the pairing failure (10s handshake)',
  })
  checks.pairing_hint = failed.ui?.pairing_message ?? ''
  // トーストが消えるまで待って、案内そのものを撮る。
  await waitFor((s) => !s.ui?.toast, { timeoutMs: 8000, label: 'the toast to expire' })
  await shot('05-pairing-failed')
  host.stallHandshake(false)

  stage('update')
  /* ---- 更新（確認 → ダウンロード → 準備完了） ---- */
  await control('settings')
  await waitFor((s) => s.ui?.screen === 'settings')
  await control('check')
  let polls = 0
  const available = await waitFor(
    (s) => {
      polls += 1
      if (polls % 8 === 0) {
        console.log('update:', JSON.stringify({ ...(s.update ?? {}), phase: s.update?.phase }))
      }
      return s.update?.phase === 'available'
    },
    { timeoutMs: 20000, label: 'the update check' }
  )
  checks.update_version = available.update.version
  await control('scrollupdate')
  await shot('06-update-available')
  await control('download')
  await waitFor((s) => s.update?.phase === 'downloading' && s.update.downloaded > 0, {
    timeoutMs: 15000,
    label: 'the download progress',
  })
  await control('scrollupdate')
  await shot('07-update-progress')
  const ready = await waitFor((s) => s.update?.phase === 'ready', {
    timeoutMs: 30000,
    intervalMs: 200,
    label: 'the update to be ready',
  })
  checks.update_ready = ready.update.ready
  await control('back')
  await waitFor((s) => s.ui?.screen === 'palette')
  await shot('08-update-ready')
  const readyShot = shots.at(-1)
  checks.window_matches_drawing =
    readyShot.geometry != null &&
    readyShot.window != null &&
    Math.abs(readyShot.geometry.height - readyShot.window.height) <= 1

  stage('update error')
  /* ---- 更新の失敗（配信元に届かない） ---- */
  await stopApp(app)
  app = startApp(work, {
    ...appEnv,
    BATON_UPDATE_ENDPOINT: 'http://127.0.0.1:9/latest.json',
  })
  await waitFor((s) => s.version !== undefined, { label: 'the second app start' })
  await control('select', 'action:update')
  await waitFor((s) => s.ui?.screen === 'settings')
  await waitFor((s) => s.update?.phase === 'error', {
    timeoutMs: 30000,
    label: 'the update error',
  })
  await waitFor((s) => !s.ui?.toast, { timeoutMs: 9000, label: 'the toast to expire' })
  await control('scrollupdate')
  await shot('09-update-error')

  stage('toast')
  /* ---- トースト（送信先なしの素の文） ---- */
  await control('back')
  await control('target', '')
  await control('input', '今日の予定を教えて')
  await control('enter')
  await shot('10-toast')

  stage('boundary')
  /* ---- エラーバウンダリ（panic を 1 回だけ注入） ---- */
  await control('crash')
  await waitFor((s) => typeof s.boundary === 'string' && s.boundary.length > 0, {
    timeoutMs: 8000,
    label: 'the error boundary',
  })
  await shot('11-error-boundary')
  checks.boundary = (await state()).boundary

  console.log('checks:', JSON.stringify(checks, null, 2))
  writeFileSync(
    join(outDir, `${prefix}.json`),
    `${JSON.stringify({ version: '0.7.0-beta', checks, shots }, null, 2)}\n`
  )
  console.log('done')
} finally {
  // 後片付けは時間で切る（stall 中の接続を待つとプロセスが残る）。
  await Promise.race([stopApp(app), sleep(5000)])
  if (feed?.server) feed.server.close()
  await Promise.race([host?.close?.() ?? Promise.resolve(), sleep(3000)])
  await Promise.race([relay?.close?.() ?? Promise.resolve(), sleep(3000)])
  process.exit(0)
}
