#!/usr/bin/env node
// Tauri 版（v0.4.x）の GUI スモーク。WebView を外から操作する。
//
//   Windows: アプリを --remote-debugging-port 付きで起動し、msedgedriver を debuggerAddress で繋ぐ
//            （tauri-driver に起動させない。WebView2 の DevToolsActivePort 問題を避ける）
//   Linux  : tauri-driver + WebKitWebDriver（アプリは tauri-driver が起動する）
//   macOS  : tauri-driver 非対応。2 回目の起動 `--show` で窓を出し、操作は osascript
//
// 段: 起動 → 窓表示 → 入力して送信 → 回答カード → フォーム → 設定 → 通知(参考)
// セレクタは v0.4.2 の data-testid に統一（v0.4.1 は GUI_SMOKE_MODE=connect で接続まで）。
//
// 使い方:
//   WIN_DEV_BIN=... WIN_DEV_CLI=... TAURI_NATIVE_DRIVER=... node e2e/gui-smoke2.mjs
//   GUI_SMOKE_MODE=connect ...  # 接続確認だけ（data-testid が無い版向け）

import { spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

import { startRelay } from './lib/relay.mjs'
import { startMockHost } from './lib/mock-host.mjs'
import { run, runCli, sleep, waitFor } from './lib/proc.mjs'
import { WebDriverError, startMsedgedriver, startTauriDriver } from './lib/webdriver.mjs'
import { launchGui, platformGui } from './lib/gui/os.mjs'
import { writePairingQr } from './lib/qr.mjs'
import { setClipboardImage } from './lib/clipboard.mjs'

const RETURN_KEY = '\uE007'
const DEBUG_PORT = Number(process.env.WEBVIEW2_DEBUG_PORT || 9222)

const binary = process.env.WIN_DEV_BIN
if (typeof binary !== 'string' || binary.trim() === '') {
  console.error('WIN_DEV_BIN is required (path to the installed app binary)')
  process.exit(2)
}
const cli = process.env.WIN_DEV_CLI
if (typeof cli !== 'string' || cli.trim() === '') {
  console.error('WIN_DEV_CLI is required (path to the CLI binary from the same release)')
  process.exit(2)
}
const appPath = resolve(binary)
const cliPath = resolve(cli)
const mode = process.env.GUI_SMOKE_MODE === 'connect' ? 'connect' : 'full'

const shotsDir = process.env.GUI_SHOTS || join(process.cwd(), 'gui-shots2')
const resultPath = process.env.GUI_RESULT || join(process.cwd(), 'gui-smoke2-result.json')
mkdirSync(shotsDir, { recursive: true })
const work = mkdtempSync(join(tmpdir(), 'win-dev-gui2-'))
process.env.WIN_DEV_CONFIG_DIR = work

const useWebDriver = process.platform === 'win32' || process.platform === 'linux'
const legacy = useWebDriver ? undefined : platformGui()

const results = []
let current = null
let shotIndex = 0
let driver
let nativeDriver
let tauriDriver
let appProcess
let legacyProcess
let windowManager
let cleaned = false

const paint = (text, color) => {
  const codes = { red: 31, green: 32, yellow: 33 }
  return process.stdout.isTTY ? `\u001b[${codes[color] ?? 0}m${text}\u001b[0m` : text
}

function show(label, text) {
  current?.output.push({ label, text })
  const body = String(text).trimEnd()
  if (body === '') return
  for (const line of body.split('\n')) console.log(`    │ ${line}`)
}

const assert = (condition, message) => {
  if (!condition) throw new Error(message)
}

const testid = (name) => `[data-testid="${name}"]`

/** v0.4.2 のグローバルエラー記録（error / unhandledrejection / React）。無い版は null。 */
async function readErrors() {
  if (driver === undefined) return null
  try {
    const value = await driver.js(
      'return (typeof window.__winDevErrors === "undefined") ? null : window.__winDevErrors.slice()',
    )
    return Array.isArray(value) ? value.map(String) : null
  } catch {
    return null
  }
}

/** Tauri の command を execute/async で呼ぶ（Promise を待つ）。 */
async function invoke(command) {
  const script =
    `const done = arguments[arguments.length - 1];` +
    `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}).then(` +
    `(v) => done(v === undefined ? null : v), (e) => done({ __error: String(e) }));`
  const value = await driver.jsAsync(script)
  if (value !== null && typeof value === 'object' && '__error' in value) {
    throw new Error(`${command}: ${value.__error}`)
  }
  return value
}

async function screenshot(label) {
  shotIndex += 1
  const path = join(shotsDir, `${process.platform}-${String(shotIndex).padStart(2, '0')}-${label}.png`)
  try {
    if (driver !== undefined) {
      await driver.screenshot(path)
    } else if (legacy !== undefined) {
      const shot = await legacy.screenshot(path)
      if (shot.ok !== true) return undefined
    } else {
      return undefined
    }
    show('screenshot', path)
    current?.screenshots.push(path)
    return path
  } catch (error) {
    show('screenshot', `撮れなかった: ${error.message}`)
    return undefined
  }
}

async function step(name, fn) {
  current = { name, output: [], screenshots: [], detail: '', reason: '' }
  const started = Date.now()
  const errorsBefore = await readErrors()
  console.log('')
  console.log(`── ${name} ${'─'.repeat(Math.max(0, 52 - name.length))}`)
  let record
  try {
    const outcome = (await fn()) ?? {}
    if (outcome.skip === true) {
      record = { ...current, status: 'skip', reason: outcome.reason ?? '理由の記録なし' }
      console.log(`  ${paint('SKIP', 'yellow')}: ${record.reason}`)
    } else {
      record = { ...current, status: 'pass', detail: outcome.detail ?? '' }
      console.log(`  ${paint('PASS', 'green')}${record.detail ? `: ${record.detail}` : ''}`)
    }
  } catch (error) {
    record = { ...current, status: 'fail', detail: String(error.message ?? error) }
    console.log(`  ${paint('FAIL', 'red')}: ${record.detail}`)
  }
  // 段の前後で window.__winDevErrors が増えていれば、その段は失敗として扱う。
  const errorsAfter = await readErrors()
  const fresh =
    Array.isArray(errorsBefore) && Array.isArray(errorsAfter) ? errorsAfter.slice(errorsBefore.length) : []
  record.errors = fresh
  if (fresh.length > 0) {
    const note = `window.__winDevErrors に ${fresh.length} 件: ${fresh.join(' | ')}`
    if (record.status === 'pass') {
      record.status = 'fail'
      record.detail = `${record.detail ? `${record.detail} / ` : ''}${note}`.slice(0, 900)
    } else {
      record.detail = `${record.detail} / ${note}`.slice(0, 1200)
    }
    console.log(`  ${paint('FAIL', 'red')}: ${note.slice(0, 500)}`)
  }
  record.ms = Date.now() - started
  results.push(record)
  current = null
  return record
}

/** WebDriver が無い/未接続の段で使う共通ガード。 */
function guardWebDriver() {
  if (!useWebDriver) {
    return {
      skip: true,
      reason: 'macOS は tauri-driver 非対応で WebView の DOM を操作できない（窓表示と送信は osascript で別途確認）',
    }
  }
  if (mode === 'connect') return { skip: true, reason: 'v0.4.1 には data-testid が無いため接続確認のみ（GUI_SMOKE_MODE=connect）' }
  return undefined
}

async function waitTestId(name, timeoutMs = 20_000) {
  return driver.waitForElement(testid(name), { timeoutMs })
}

async function clickTestId(name, { timeoutMs = 20_000 } = {}) {
  const element = await waitTestId(name, timeoutMs)
  assert(element !== undefined, `data-testid="${name}" が見つからない`)
  await driver.click(element)
  return element
}

/** Windows: アプリを remote debugging 付きで起動して msedgedriver で繋ぐ。 */
async function connectWindows() {
  const driverPath = process.env.TAURI_NATIVE_DRIVER
  if (typeof driverPath !== 'string' || driverPath.trim() === '') {
    throw new WebDriverError('TAURI_NATIVE_DRIVER (msedgedriver.exe) が要る')
  }
  // v0.4.2 の受け口: WIN_DEV_E2E=1 のときだけ --remote-debugging-port=<port> を
  // WebView2 の additionalBrowserArgs に流す（環境変数 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS は
  // wry が API 経由で args を渡すため無視される）。
  appProcess = launchGui(appPath, {
    configDir: work,
    env: { WIN_DEV_E2E: '1' },
    args: [`--remote-debugging-port=${DEBUG_PORT}`],
  })
  const devtools = await waitFor(async () => {
    try {
      const response = await fetch(`http://127.0.0.1:${DEBUG_PORT}/json/version`)
      return response.ok ? await response.json() : undefined
    } catch {
      return undefined
    }
  }, { timeoutMs: 45_000, intervalMs: 700 })
  if (devtools === undefined) {
    throw new WebDriverError(`WebView2 の DevTools が 127.0.0.1:${DEBUG_PORT} で開かない`)
  }
  show('devtools', JSON.stringify(devtools).slice(0, 300))
  nativeDriver = await startMsedgedriver(resolve(driverPath), { log: (entry) => console.log(JSON.stringify(entry)) })
  driver = nativeDriver.driver
  await driver.newEdgeSession(`127.0.0.1:${DEBUG_PORT}`)
}

/** Linux: tauri-driver にアプリを起動させて繋ぐ。 */
/** Linux: 窓マネージャを 1 枚だけ動かす。openbox の Alt+Space は外す（アプリの global shortcut と衝突する）。 */
async function startWindowManager() {
  if (process.platform !== 'linux') return
  const probe = await run('sh', ['-c', 'command -v openbox || true'], { timeoutMs: 10_000 })
  if (probe.stdout.trim() === '') {
    show('window manager', 'openbox が無い（窓マネージャ無しで続行）')
    return
  }
  let rc = ''
  try {
    rc = readFileSync('/etc/xdg/openbox/rc.xml', 'utf8')
  } catch {
    show('window manager', '/etc/xdg/openbox/rc.xml が読めない（既定設定で起動）')
  }
  if (rc !== '') {
    // <keybind key="A-Space"> ... </keybind> を丸ごと落とす。
    rc = rc.replace(/\s*<keybind key="[Aa]-([Ss]pace|space)">[\s\S]*?<\/keybind>\s*/g, '\n')
    const path = join(work, 'openbox-rc.xml')
    writeFileSync(path, rc)
    windowManager = spawn('openbox', ['--config-file', path], { stdio: 'ignore' })
    show('window manager', 'openbox 起動（Alt+Space の割り当てを除去）')
  } else {
    windowManager = spawn('openbox', [], { stdio: 'ignore' })
    show('window manager', 'openbox 起動（既定設定）')
  }
  await sleep(1200)
}

async function connectLinux() {
  // Linux の comm は 15 文字で切られる（baton-desktop は 13 文字）。
  // 残骸があると single-instance で 2 本目が即終了し、空の窓を見る事故になる。
  for (const name of ['baton-desktop', 'tauri-driver', 'WebKitWebDriver']) {
    await run('pkill', ['-x', name], { timeoutMs: 10_000 })
  }
  await sleep(800)
  await startWindowManager()
  tauriDriver = await startTauriDriver({
    nativeDriver: process.env.TAURI_NATIVE_DRIVER || undefined,
    log: (entry) => console.log(JSON.stringify(entry)),
  })
  driver = tauriDriver.driver
  await driver.newSession(appPath)
}

async function cleanup() {
  if (cleaned) return
  cleaned = true
  try {
    await driver?.deleteSession()
  } catch {
    /* 結果には影響させない */
  }
  try {
    await nativeDriver?.stop()
  } catch {
    /* 同上 */
  }
  try {
    await tauriDriver?.stop()
  } catch {
    /* 同上 */
  }
  try {
    windowManager?.kill('SIGKILL')
  } catch {
    /* 同上 */
  }
  try {
    appProcess?.child.kill('SIGKILL')
    legacyProcess?.child.kill('SIGKILL')
    await legacy?.kill()
  } catch {
    /* 同上 */
  }
  try {
    await host?.stop()
  } catch {
    /* 同上 */
  }
  try {
    await relay?.close()
  } catch {
    /* 同上 */
  }
  rmSync(work, { recursive: true, force: true })
}

for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, async () => {
    await cleanup()
    process.exit(130)
  })
}

function summary() {
  const width = Math.max(...results.map((result) => result.name.length), 8)
  console.log('')
  console.log('=== 合否 ===')
  for (const result of results) {
    const tag =
      result.status === 'pass' ? paint('PASS', 'green') : result.status === 'fail' ? paint('FAIL', 'red') : paint('SKIP', 'yellow')
    console.log(`  ${result.name.padEnd(width)}  ${tag}  ${result.status === 'skip' ? result.reason : result.detail}`)
  }
  const failed = results.filter((result) => result.status === 'fail').length
  const skipped = results.filter((result) => result.status === 'skip').length
  const passed = results.filter((result) => result.status === 'pass').length
  console.log('')
  console.log(`mode=${mode} pass=${passed} fail=${failed} skip=${skipped} / platform=${process.platform} arch=${process.arch}`)
  return failed
}

let relay
let host

try {
  console.log(`win-dev GUI smoke (Tauri) — app: ${appPath}`)
  console.log(`cli: ${cliPath} / mode=${mode} / platform=${process.platform} ${process.arch}`)

  const cliVersion = await run(cliPath, ['--version'], { timeoutMs: 30_000 })
  console.log(`cli version: ${cliVersion.stdout.trim() || cliVersion.stderr.trim()}`)

  relay = await startRelay({})
  host = await startMockHost({ relayUrl: relay.url })
  const pairing = host.newPairing()
  const paired = await runCli(cliPath, ['pair', pairing.uri], { configDir: work })
  assert(paired.code === 0, `CLI でのペアリングに失敗した: ${paired.stderr.trim()}`)
  console.log('paired (CLI)')
  // 段 8 は案内文を日本語で確かめる。runner の言語で既定が変わらないよう明示する。
  {
    const configPath = join(work, 'config.json')
    const config = JSON.parse(readFileSync(configPath, 'utf8'))
    config.language = 'ja'
    // 既定の送信先はコードに無い。素の文を送る段があるので試験用に明示する。
    config.default_bot = '総指揮'
    writeFileSync(configPath, `${JSON.stringify(config, null, 2)}\n`)
  }

  // ── 1. 起動（接続） ─────────────────────────────────────────
  await step('1. 起動（WebView に接続）', async () => {
    if (process.platform === 'win32') {
      await connectWindows()
    } else if (process.platform === 'linux') {
      await connectLinux()
    } else {
      legacyProcess = launchGui(appPath, { configDir: work })
      await sleep(9000)
      const alive = await run('pgrep', ['-f', appPath], { timeoutMs: 15_000 })
      assert(alive.code === 0, 'GUI プロセスが起動していない')
      // 2 回目の起動で既存の窓を表示する（v0.4.2 の --show）。
      const shown = await run(appPath, ['--show'], { timeoutMs: 20_000, env: { WIN_DEV_CONFIG_DIR: work } })
      show('--show', `code=${shown.code} ${shown.stderr.trim()}`)
      await sleep(2500)
      await screenshot('started')
      return { detail: 'osascript 方式（--show で表示）' }
    }
    const tauri = await driver.js('return typeof window.__TAURI_INTERNALS__ !== "undefined"')
    assert(tauri === true, 'Tauri の IPC が見えない（WebView ではない？）')
    const title = await driver.js('return document.title')
    show('title', String(title))
    await screenshot('connected')
    if (mode === 'connect') return { detail: `接続だけ確認（session ok / title="${title}"）` }
    const status = await waitTestId('conn-status', 20_000)
    assert(status !== undefined, 'conn-status が見つからない')
    show('conn-status', String(await driver.text(status)))
    return { detail: `session ok / title="${title}"` }
  })

  // ── 2. 窓表示 ───────────────────────────────────────────────
  await step('2. 窓表示（show_window / hide_window）', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const before = await driver.js('return document.visibilityState')
    show('visibility before', String(before))
    await invoke('show_window')
    // GTK の map は非同期なので、visible になるまで待つ（Pod で実測）。
    const after = await waitFor(() => driver.js('return document.visibilityState'), {
      timeoutMs: 15_000,
      intervalMs: 300,
    }).then(async () => driver.js('return document.visibilityState'))
    show('visibility after', String(after))
    await screenshot('window-shown')
    await invoke('hide_window')
    await sleep(800)
    await invoke('show_window')
    await sleep(1000)
    const log = `${appProcess?.captured.stdout ?? ''}${appProcess?.captured.stderr ?? ''}${tauriDriver?.output.stderr ?? ''}`
    const failed = /cannot register the global shortcut/.test(log)
    show('global shortcut', failed ? '登録に失敗（アプリのログ）' : '登録できた（失敗ログなし）')
    assert(after === 'visible', `show_window の後も visibilityState=${String(after)}`)
    return { detail: `before=${String(before)} → after=${String(after)} / hotkey=${failed ? '未登録' : '登録済み'}` }
  })

  // ── 2b. ホットキー（Linux） ─────────────────────────────────
  // アプリの global shortcut を実キーで叩く。openbox の Alt+Space は startWindowManager で外してある。
  await step('2b. ホットキー（Alt+Space で窓が出る / Linux）', async () => {
    if (process.platform !== 'linux') {
      return {
        skip: true,
        reason: '合成キーでのホットキー確認は Linux ランナーのみ（Windows は合成入力が不安定、macOS は WebDriver 無し）',
      }
    }
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const probe = await run('sh', ['-c', 'command -v xdotool || true'], { timeoutMs: 10_000 })
    if (probe.stdout.trim() === '') return { skip: true, reason: 'xdotool が入っていない' }
    await invoke('hide_window')
    const hidden = await waitFor(
      async () => {
        const value = await driver.js('return document.visibilityState')
        return value === 'hidden' ? value : undefined
      },
      { timeoutMs: 10_000, intervalMs: 250 },
    )
    if (hidden !== 'hidden') {
      const now = await driver.js('return document.visibilityState')
      return { skip: true, reason: `hide_window で窓が隠れない（visibilityState=${String(now)}）` }
    }
    const pressed = await run('xdotool', ['key', '--clearmodifiers', 'alt+space'], { timeoutMs: 20_000 })
    assert(pressed.code === 0, `xdotool で Alt+Space を送れない: ${pressed.stderr.trim()}`)
    const shown = await waitFor(
      async () => {
        const value = await driver.js('return document.visibilityState')
        return value === 'visible' ? value : undefined
      },
      { timeoutMs: 15_000, intervalMs: 300 },
    )
    await screenshot('hotkey-shown')
    assert(
      shown === 'visible',
      'Alt+Space を押しても窓が visible に戻らない（ホットキー経由の show が届いていない）',
    )
    return { detail: 'hide → xdotool で Alt+Space → visible' }
  })

  // ── 3. 入力して送信 ─────────────────────────────────────────
  await step('3. 入力して送信（模擬ホストが受信）', async () => {
    const text = 'e2e gui ping'
    if (!useWebDriver) {
      const front = await legacy.focus()
      if (front.ok !== true) return { skip: true, reason: front.reason }
      const typed = await legacy.typeText(text)
      if (typed.ok !== true) return { skip: true, reason: typed.reason }
      const entered = await legacy.key('enter')
      if (entered.ok !== true) return { skip: true, reason: entered.reason }
      const received = await waitFor(() => host.sent().includes(text), { timeoutMs: 25_000, intervalMs: 500 })
      await screenshot('after-send')
      assert(received !== undefined, `模擬ホストが "${text}" を受信しない（窓が出ていない/入力が届かない）`)
      return { detail: 'osascript 経由で受信' }
    }
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const input = await waitTestId('cmd-input')
    assert(input !== undefined, 'cmd-input が見つからない')
    await driver.click(input)
    await driver.type(input, text)
    await driver.keys(input, [RETURN_KEY])
    const received = await waitFor(() => host.sent().includes(text), { timeoutMs: 30_000, intervalMs: 500 })
    await sleep(2000)
    await screenshot('after-send')
    assert(received !== undefined, `模擬ホストが "${text}" を受信しない（送信されていない）`)
    return { detail: `host received "${text}"` }
  })

  // ── 3b. Tab で @Bot 名を補完（v0.6.2）───────────────────────
  await step('3b. Tab で @Bot 名を補完する', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const input = await waitTestId('cmd-input')
    assert(input !== undefined, 'cmd-input が見つからない')
    try {
      await driver.click(input)
      await driver.clear(input)
      // React の状態にも空が伝わるまで待つ（制御コンポーネントなので value で確かめる）。
      await waitFor(
        () => driver.js('return document.querySelector(\'[data-testid="cmd-input"]\').value === ""'),
        { timeoutMs: 5_000, intervalMs: 200 },
      )
      // Bot 一覧が届くまで待つ（購読前に refresh が返ると空のままになることがある）。
      const bots = await waitFor(
        async () => {
          const list = await driver.js(
            'return [...document.querySelectorAll(\'[data-testid="cmd-row"][data-kind="bot"]\')]' +
              '.map((el) => el.getAttribute("data-id"))',
          )
          return Array.isArray(list) && list.length > 0 ? list : undefined
        },
        { timeoutMs: 20_000, intervalMs: 300 },
      )
      show('bots', JSON.stringify(bots))
      assert(bots !== undefined, 'Bot 一覧が空のまま（worker の bots イベントが届いていない）')

      // 既定の送信先（fixture は総指揮）とは別の Bot にして、Tab が保存することを見る。
      await driver.type(input, '@秘')
      // 候補が 1 件（秘書）に絞られるまで待つ。空配列を「成功」にしない。
      const candidates = await waitFor(
        async () => {
          const list = await driver.js(
            'return [...document.querySelectorAll(\'[data-testid="cmd-row"][data-kind="bot"]\')]' +
              '.map((el) => el.getAttribute("data-id"))',
          )
          return Array.isArray(list) && list.length > 0 ? list : undefined
        },
        { timeoutMs: 10_000, intervalMs: 300 },
      )
      if (candidates === undefined) {
        const value = await driver.js(
          'return document.querySelector(\'[data-testid="cmd-input"]\').value',
        )
        throw new Error(
          `@秘 の候補が出ない（input=${JSON.stringify(value)} bots=${JSON.stringify(bots)}）`,
        )
      }
      show('mention-candidates', JSON.stringify(candidates))
      assert(
        candidates.length === 1 && candidates[0] === '秘書',
        `@秘 の候補が 1 件（秘書）にならない: ${JSON.stringify(candidates)}`,
      )
      await driver.keys(input, ['\uE004']) // Tab
      const value = await waitFor(
        async () => {
          const text = await driver.js(
            'return document.querySelector(\'[data-testid="cmd-input"]\').value',
          )
          return typeof text === 'string' && text.trim() === '@秘書' ? text : undefined
        },
        { timeoutMs: 5_000, intervalMs: 200 },
      )
      await sleep(600)
      show('tab-value', value)
      await screenshot('tab-complete')
      const finalValue = await driver.js(
        'return document.querySelector(\'[data-testid="cmd-input"]\').value',
      )
      assert(
        typeof finalValue === 'string' && finalValue.trim() === '@秘書',
        `Tab 補完の結果が違う: ${JSON.stringify(finalValue)}`,
      )
      // v0.6.2: `@` は一時的な宛先なので、Tab 補完では default_bot を書き換えない。
      const saved = await waitFor(
        () => {
          try {
            return JSON.parse(readFileSync(join(work, 'config.json'), 'utf8')).default_bot
          } catch {
            return undefined
          }
        },
        { timeoutMs: 10_000, intervalMs: 300 },
      )
      assert(
        saved === '総指揮',
        `Tab 補完が default_bot を書き換えている: ${JSON.stringify(saved)}`,
      )
      // 候補一覧は消え、送信行が出る（`@名 文` を打てる状態）。
      const sendRow = await driver.waitForElement(
        `${testid('cmd-row')}[data-kind="action"][data-id="send"]`,
        { timeoutMs: 8_000 },
      )
      assert(sendRow !== undefined, 'Tab 補完後に送信行が出ない')
      return { detail: `@秘 → ${finalValue} / default_bot=${saved}（変更なし）` }
    } finally {
      // 失敗しても後続の段が空の一覧で詰まらないように、入力だけは戻す。
      try {
        await driver.clear(input)
      } catch {}
      await sleep(300)
    }
  })

  // ── 3d. @ で選んだ宛先は送信後に既定へ戻る（v0.6.2）─────────────
  await step('3d. @ で選んだ宛先は送信後に既定へ戻る', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const input = await waitTestId('cmd-input')
    assert(input !== undefined, 'cmd-input が見つからない')
    const chip = () =>
      driver.js(
        'const el = document.querySelector(\'[data-testid="target-chip"]\'); return el ? el.innerText : ""',
      )
    try {
      await driver.click(input)
      await driver.clear(input)
      // `@秘` の候補（秘書）を Enter で選ぶ = 今回の送信だけの宛先。
      await driver.type(input, '@秘')
      await waitFor(
        async () => {
          const list = await driver.js(
            'return [...document.querySelectorAll(\'[data-testid="cmd-row"][data-kind="bot"]\')]' +
              '.map((el) => el.getAttribute("data-id"))',
          )
          return Array.isArray(list) && list.length === 1 && list[0] === '秘書' ? list : undefined
        },
        { timeoutMs: 10_000, intervalMs: 300 },
      )
      await driver.keys(input, ['\uE007'])
      await sleep(600)
      const temporary = await chip()
      show('target-temporary', temporary)
      assert(
        typeof temporary === 'string' && temporary.includes('秘書'),
        `@ で選んだ宛先が一時的に入らない: ${JSON.stringify(temporary)}`,
      )
      const before = host.sent().length
      await driver.type(input, 'e2e target revert')
      await driver.keys(input, ['\uE007'])
      const received = await waitFor(() => host.sent().includes('e2e target revert'), {
        timeoutMs: 30_000,
        intervalMs: 500,
      })
      assert(received !== undefined, '宛先つきの送信が模擬ホストに届かない')
      // 返信が来たら既定（fixture は総指揮）へ戻る。
      const restored = await waitFor(
        async () => {
          const text = await chip()
          return typeof text === 'string' && text.includes('総指揮') ? text : undefined
        },
        { timeoutMs: 30_000, intervalMs: 500 },
      )
      show('target-restored', restored)
      assert(
        restored !== undefined,
        `送信後に既定の送信先へ戻らない: ${JSON.stringify(await chip())}`,
      )
      // 一時的な宛先は default_bot を書き換えない。
      const saved = JSON.parse(readFileSync(join(work, 'config.json'), 'utf8')).default_bot
      assert(
        saved === '総指揮',
        `@ の宛先が default_bot に保存されている: ${JSON.stringify(saved)}`,
      )
      await screenshot('target-reverted')
      return {
        detail: `一時 ${temporary} → 送信成功後 ${restored} / default_bot=${saved} / 送信 ${host.sent().length - before} 件`,
      }
    } finally {
      try {
        await driver.clear(input)
      } catch {}
      await sleep(300)
    }
  })

  // ── 3e. 既定ありで @ 付きの文を送る（v0.6.3 の二重付与）─────────────
  await step('3e. 既定ありで @ 付きの文を送っても宛先が二重にならない', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const input = await waitTestId('cmd-input')
    assert(input !== undefined, 'cmd-input が見つからない')
    const chip = () =>
      driver.js(
        'const el = document.querySelector(\'[data-testid="target-chip"]\'); return el ? el.innerText : ""',
      )
    // 送信行の「宛先」はタイトル（1 行目）だけを見る（副題には入力そのものが入る）。
    const sendRowTitle = () =>
      driver.js(`return (() => {
        const row = document.querySelector('[data-testid="cmd-row"][data-kind="action"][data-id="send"]')
        if (!row) return null
        const title = row.querySelector('div.min-w-0 > div')
        return title ? title.textContent : row.innerText
      })()`)
    try {
      await driver.click(input)
      await driver.clear(input)
      // fixture の既定は総指揮。ここが入っていないと二重付与の再現にならない。
      const before = await chip()
      show('default-target', before)
      assert(
        typeof before === 'string' && before.includes('総指揮'),
        `既定の送信先が総指揮ではない: ${JSON.stringify(before)}`,
      )
      const body = 'e2e mention wins'
      await driver.type(input, `@秘書 ${body}`)
      const row = await driver.waitForElement(
        `${testid('cmd-row')}[data-kind="action"][data-id="send"]`,
        { timeoutMs: 10_000 },
      )
      assert(row !== undefined, '送信行が出ない')
      const title = await waitFor(
        async () => {
          const text = await sendRowTitle()
          return typeof text === 'string' && text.length > 0 ? text : undefined
        },
        { timeoutMs: 8_000, intervalMs: 250 },
      )
      show('send-row-title', title)
      // 表示の宛先が本文の @（秘書）になり、既定（総指揮）が混ざらない。
      assert(
        typeof title === 'string' && title.includes('秘書') && !title.includes('総指揮'),
        `送信行の宛先が本文の @ になっていない: ${JSON.stringify(title)}`,
      )
      // 送信前の画面（宛先は本文の @ になっている）を証跡に残す。
      await screenshot('mention-target-row')
      const beforeCount = host.sentTo().length
      await driver.keys(input, [RETURN_KEY])
      const received = await waitFor(
        () => {
          const messages = host.sentTo()
          return messages.length > beforeCount ? messages[messages.length - 1] : undefined
        },
        { timeoutMs: 30_000, intervalMs: 500 },
      )
      show('received', JSON.stringify(received))
      assert(received !== undefined, '送信が模擬ホストに届かない')
      // ホストが受け取った宛先は秘書、本文に @ は残らない。
      assert(received.bot === '秘書', `宛先が違う（既定に付いている）: ${JSON.stringify(received)}`)
      assert(
        received.text === body,
        `本文が違う（@ が残っている）: ${JSON.stringify(received)}`,
      )
      // 送信成功後は既定へ戻り、default_bot は書き換わらない。
      const restored = await waitFor(
        async () => {
          const text = await chip()
          return typeof text === 'string' && text.includes('総指揮') ? text : undefined
        },
        { timeoutMs: 30_000, intervalMs: 500 },
      )
      assert(
        restored !== undefined,
        `送信後に既定の送信先へ戻らない: ${JSON.stringify(await chip())}`,
      )
      const saved = JSON.parse(readFileSync(join(work, 'config.json'), 'utf8')).default_bot
      assert(saved === '総指揮', `@ の宛先が default_bot に保存されている: ${JSON.stringify(saved)}`)
      await screenshot('mention-target')
      return {
        detail: `既定 ${before} + 本文 @秘書 → 宛先 ${received.bot} / 本文 ${JSON.stringify(received.text)} / default_bot=${saved}`,
      }
    } finally {
      try {
        await driver.clear(input)
      } catch {}
      await sleep(300)
    }
  })

  // ── 3c. 窓と描画領域の実測（v0.6.2 の見た目の崩れ）──────────────
  await step('3c. 窓と描画領域のサイズを実測する', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const measure = () =>
      driver.js(`return (() => {
        const panel = document.querySelector('.baton-panel')
        const rect = panel ? panel.getBoundingClientRect() : null
        const client = [document.documentElement.clientWidth, document.documentElement.clientHeight]
        return {
          dpr: window.devicePixelRatio,
          inner: [window.innerWidth, window.innerHeight],
          outer: [window.outerWidth, window.outerHeight],
          client,
          panel: rect ? [Math.round(rect.width * 100) / 100, Math.round(rect.height * 100) / 100] : null,
          panelRadius: panel ? getComputedStyle(panel).borderTopLeftRadius : null,
          gap: rect
            ? {
                width: Math.round((client[0] - rect.width) * 100) / 100,
                height: Math.round((client[1] - rect.height) * 100) / 100,
              }
            : null,
          rows: document.querySelectorAll('[data-testid="cmd-row"]').length,
        }
      })()`)
    // 窓の高さは中身に合わせて非同期に変わるので、落ち着くまで待つ。
    const settled = await waitFor(
      async () => {
        const value = await measure()
        return value?.gap !== null &&
          Math.abs(value.gap.width) <= 1 &&
          Math.abs(value.gap.height) <= 1
          ? value
          : undefined
      },
      { timeoutMs: 6_000, intervalMs: 300 },
    )
    const metrics = settled ?? (await measure())
    show('ui-metrics', JSON.stringify(metrics))
    await screenshot('window-metrics')
    assert(
      metrics.gap !== null &&
        Math.abs(metrics.gap.width) <= 1 &&
        Math.abs(metrics.gap.height) <= 1,
      `窓と描画領域がずれている（panel gap ${JSON.stringify(metrics.gap)}, client ${JSON.stringify(metrics.client)}, panel ${JSON.stringify(metrics.panel)}）`,
    )
    return { detail: `dpr=${metrics.dpr} client=${metrics.client} panel=${metrics.panel} gap=${JSON.stringify(metrics.gap)}` }
  })

  // ── 4. 回答カード ───────────────────────────────────────────
  await step('4. 回答待ちカードを開いて回答', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const before = host.answers().length
    host.askQuestion({ question: 'e2e からの質問です。押して答えてください。', options: [{ label: 'はい' }] })
    const row = await driver.waitForElement(`${testid('cmd-row')}[data-kind="card"]`, { timeoutMs: 25_000 })
    assert(row !== undefined, '回答待ちの行（cmd-row[data-kind=card]）が出ない')
    await driver.click(row)
    await sleep(800)
    await screenshot('card-open')
    const option = await driver.waitForElement(`${testid('card-option')}[data-value="はい"]`, { timeoutMs: 15_000 })
    assert(option !== undefined, 'card-option[data-value="はい"] が見つからない')
    await driver.click(option)
    const answered = await waitFor(() => host.answers().length > before, { timeoutMs: 20_000, intervalMs: 500 })
    await sleep(1200)
    await screenshot('answered')
    assert(answered !== undefined, 'answer-question が模擬ホストに届かない')
    const answer = host.answers().at(-1)
    show('answer', JSON.stringify(answer))
    // 詳細から戻る（v0.4.1 以降は push 遷移）。
    const back = await driver.waitForElement(testid('detail-back'), { timeoutMs: 5_000 })
    if (back !== undefined) await driver.click(back)
    return { detail: `answered: ${JSON.stringify(answer.answer)}` }
  })

  // ── 5. フォーム ─────────────────────────────────────────────
  await step('5. フォームに入力して送信', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    const before = host.viewReplies().length
    host.askForm({ title: 'e2e のフォーム' })
    const row = await driver.waitForElement(`${testid('cmd-row')}[data-kind="card"]`, { timeoutMs: 25_000 })
    assert(row !== undefined, 'フォームの行が出ない')
    await driver.click(row)
    await sleep(800)
    const field = await waitTestId('form-field-name')
    assert(field !== undefined, 'form-field-name が見つからない')
    await driver.click(field)
    await driver.type(field, 'e2e から入力')
    await screenshot('form-filled')
    await clickTestId('action-submit')
    const replied = await waitFor(() => host.viewReplies().length > before, { timeoutMs: 20_000, intervalMs: 500 })
    assert(replied !== undefined, 'view-reply が模擬ホストに届かない')
    const reply = host.viewReplies().at(-1)
    show('view-reply', JSON.stringify(reply))
    await screenshot('form-sent')
    // view-reply の values は {フィールドid: 値} が直に入る（v0.4.2 実測）。
    const fields = reply?.values?.fields ?? reply?.values ?? {}
    assert(fields.name === 'e2e から入力', `フォームの値が違う: ${JSON.stringify(fields)}`)
    const back = await driver.waitForElement(testid('detail-back'), { timeoutMs: 5_000 })
    if (back !== undefined) await driver.click(back)
    return { detail: `action=${reply.action} fields=${JSON.stringify(fields)}` }
  })

  // ── 6. 設定画面 ─────────────────────────────────────────────
  await step('6. 設定画面を開く', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    await clickTestId('settings-button')
    const dialog = await waitTestId('settings-dialog', 15_000)
    assert(dialog !== undefined, 'settings-dialog が出ない')
    const hotkey = await waitTestId('settings-hotkey', 10_000)
    assert(hotkey !== undefined, 'settings-hotkey が無い')
    await sleep(600)
    await screenshot('settings')
    return { detail: 'settings-dialog 表示（hotkey/watch/theme/accent/autostart を確認）' }
  })

  // ── 7. 通知（参考） ─────────────────────────────────────────
  await step('7. 通知（隠している間の新着・参考）', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    await invoke('hide_window')
    await sleep(1000)
    host.postBotMessage('通知のテストです（GUI は隠れています）')
    await sleep(13_000)
    await invoke('show_window')
    await sleep(1200)
    await screenshot('notify')
    const shown = await driver.js('return document.body.innerText.includes("通知のテストです")')
    return {
      detail: shown === true ? '隠れている間の新着が窓に反映された' : 'プロセスは生存（本文の反映は未確認・トーストは自動判定しない）',
    }
  })
  // ── 8. GUI: 誤ったコードで pair → 案内 ────────────────────
  // GUI の端末は段 1 の CLI と同じ設定ディレクトリ＝すでに mock-host にペアリング済み。
  // 既知の端末はコードを見ずに通る（registry.authorize が matches で true）ので、
  // ホストに端末を忘れさせて「未登録の端末 × 誤ったコード」を作る。
  // 本番のリレー越しでは拒否フレームが届かずホストは黙る（W201 の実測）ので、同じ見え方にする。
  await step('8. GUI: 誤ったコードで pair → 案内', async () => {
    const guard = guardWebDriver()
    if (guard !== undefined) return guard
    try {
      // 段 6 で開いた設定ダイアログが残っているとパレットがモーダルの下になる。先に閉じる。
      await driver.js(
        `if (document.querySelector('[data-testid="settings-dialog"]')) { window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true } return false`,
      )
      const closed = await waitFor(
        async () => (await driver.js(`return document.querySelector('[data-testid="settings-dialog"]') === null`)) === true,
        { timeoutMs: 5_000, intervalMs: 200 },
      )
      assert(closed === true, '設定ダイアログを閉じられない')
      host.forgetDevices()
      host.silentWrongCode(true)
      const pairing = host.newPairing()
      const badUri = pairing.uri.replace(/([?&]code=)[^&]*/, '$1gui-stale-code')
      const png = join(work, 'stale-qr.png')
      await writePairingQr(badUri, png)
      const clipboard = await setClipboardImage(png)
      if (clipboard.ok !== true) return { skip: true, reason: clipboard.reason }
      try {
        const selector = `${testid('cmd-row')}[data-id="pair"]`
        const row = await driver.waitForElement(selector, { timeoutMs: 15_000 })
        assert(row !== undefined, 'コマンドパレットに pair 行（data-id="pair"）が無い')
        // WebDriver のクリックは、リストのスクロール位置によっては要素が掴めず
        // メッセージ無しのエラーで落ちる。DOM のクリックに切り替える（cmdk は onClick で選ぶ）。
        const clicked = await driver.js(
          `const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return false; el.click(); return true`,
        )
        assert(clicked === true, 'pair 行をクリックできない')
        const progress = await driver.waitForElement(testid('pairing-progress'), { timeoutMs: 8_000 })
        if (progress === undefined) show('body', String(await driver.bodyText()).slice(0, 400))
        assert(progress !== undefined, 'pairing-progress が出ない（ペアリング中の表示が無い）')
        await screenshot('pair-waiting')
        // 約 10 秒で待ち状態から抜け、進捗は消える。
        const gone = await waitFor(
          async () =>
            (await driver.js(`return document.querySelector('[data-testid="pairing-progress"]') === null`)) === true,
          { timeoutMs: 20_000, intervalMs: 300 },
        )
        assert(gone === true, 'タイムアウトしても pairing-progress が消えない')
        const errorBlock = await driver.waitForElement(testid('pairing-error'), { timeoutMs: 8_000 })
        assert(errorBlock !== undefined, 'pairing-error が出ない')
        const hint = await driver.waitForElement(testid('pairing-hint'), { timeoutMs: 8_000 })
        assert(hint !== undefined, 'pairing-hint が出ない')
        const text = String(await driver.text(hint))
        await screenshot('pair-error')
        assert(text.includes('QR コードが古い'), '案内文（QR コードが古い…）が無い')
        assert(text.includes('設定 → Connect → Phone'), '案内文に「設定 → Connect → Phone」が無い')
        return { detail: 'progress → （10 秒）→ 消える → pairing-error / pairing-hint（QR コードが古い / 設定 → Connect → Phone）' }
      } finally {
        clipboard.release?.()
      }
    } catch (error) {
      // 空メッセージの失敗を残さない（原因が分かるようにする）。
      show('error', String(error?.stack ?? error ?? '(no message)'))
      throw error
    } finally {
      host.silentWrongCode(false)
    }
  })

} catch (error) {
  console.error('')
  console.error(`GUI smoke harness error: ${error.stack ?? error}`)
  results.push({ name: 'harness', status: 'fail', detail: String(error.message ?? error), output: [], screenshots: [], reason: '', ms: 0 })
} finally {
  const failed = summary()
  const payload = {
    app: appPath,
    cli: cliPath,
    mode,
    platform: process.platform,
    arch: process.arch,
    node: process.version,
    finishedAt: new Date().toISOString(),
    pass: results.filter((result) => result.status === 'pass').length,
    fail: results.filter((result) => result.status === 'fail').length,
    skip: results.filter((result) => result.status === 'skip').length,
    steps: results,
    screenshots: results.flatMap((result) => result.screenshots ?? []),
    appLog: `${appProcess?.captured.stdout ?? ''}${appProcess?.captured.stderr ?? ''}${tauriDriver?.output.stderr ?? ''}`.slice(-4000),
    host: host?.stats() ?? null,
  }
  try {
    writeFileSync(resultPath, `${JSON.stringify(payload, null, 2)}\n`)
    console.log(`result json: ${resultPath}`)
  } catch (error) {
    console.error(`could not write ${resultPath}: ${error.message}`)
  }
  await cleanup()
  process.exit(failed === 0 ? 0 : 1)
}
