#!/usr/bin/env node
// Tauri 版（v0.4.0〜）の GUI スモーク。WebView を WebDriver で外から操作する。
//
//   Windows: tauri-driver + msedgedriver（WebView2）
//   Linux  : tauri-driver + WebKitWebDriver
//   macOS  : tauri-driver が非対応なので osascript 方式（段は減らす）
//
// 段: 起動 → 窓表示 → 入力して送信 → 回答カードに回答 → フォーム送信 → 設定画面 → 通知(参考)
// その環境で原理的に無理な段は skip にして理由を残す。操作できたのに結果が違う場合は fail。
//
// 使い方:
//   WIN_DEV_BIN=/path/to/installed/win-dev node e2e/gui-smoke2.mjs
//   TAURI_NATIVE_DRIVER=C:\\...\\msedgedriver.exe  (Windows のみ)

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

import { startRelay } from './lib/relay.mjs'
import { startMockHost } from './lib/mock-host.mjs'
import { run, runCli, sleep, waitFor } from './lib/proc.mjs'
import { WebDriverError, startTauriDriver } from './lib/webdriver.mjs'
import { launchGui, platformGui } from './lib/gui/os.mjs'

const RETURN_KEY = '\uE007'

const binary = process.env.WIN_DEV_BIN
if (typeof binary !== 'string' || binary.trim() === '') {
  console.error('WIN_DEV_BIN is required (path to the installed app binary)')
  process.exit(2)
}
const appPath = resolve(binary)

const shotsDir = process.env.GUI_SHOTS || join(process.cwd(), 'gui-shots2')
const resultPath = process.env.GUI_RESULT || join(process.cwd(), 'gui-smoke2-result.json')
mkdirSync(shotsDir, { recursive: true })

const work = mkdtempSync(join(tmpdir(), 'win-dev-gui2-'))
const useWebDriver = process.platform === 'win32' || process.platform === 'linux'
const legacy = useWebDriver ? undefined : platformGui()

const results = []
let current = null
let shotIndex = 0

const paint = (text, color) => {
  const codes = { red: 31, green: 32, yellow: 33 }
  return process.stdout.isTTY ? `\u001b[${codes[color] ?? 0}m${text}\u001b[0m` : text
}

function show(label, text) {
  if (current !== null) current.output.push({ label, text })
  const body = String(text).trimEnd()
  for (const line of body.split('\n')) console.log(`    │ ${line}`)
}

function assert(condition, message) {
  if (!condition) throw new Error(message)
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
  record.ms = Date.now() - started
  results.push(record)
  current = null
  return record
}

/** XPath でテキストを含む要素をクリックする（cmdk の行やボタンに使う）。 */
async function clickByText(text, { tag = '*', timeoutMs = 20_000 } = {}) {
  const xpath = `//${tag}[contains(normalize-space(.), ${JSON.stringify(text)})]`
  const element = await driver.waitForElement(xpath, { timeoutMs, using: 'xpath' })
  assert(element !== undefined, `"${text}" を含む <${tag}> が見つからない`)
  await driver.click(element)
  return element
}

let relay
let host
let driver
let tauriDriver
let legacyProcess
let cleaned = false

async function cleanup() {
  if (cleaned) return
  cleaned = true
  try {
    await driver?.deleteSession()
  } catch {
    /* 結果には影響させない */
  }
  try {
    await tauriDriver?.stop()
  } catch {
    /* 同上 */
  }
  try {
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
  console.log(`pass=${passed} fail=${failed} skip=${skipped} / platform=${process.platform} arch=${process.arch}`)
  return failed
}

try {
  console.log(`win-dev GUI smoke (Tauri) — app: ${appPath}`)
  console.log(`platform: ${process.platform} ${process.arch} / node ${process.version}`)

  // Tauri 版の GUI バイナリは CLI サブコマンドを持たない（--version を投げると GUI が起動する）。
  // ペアリングは Release に同梱されている CLI バイナリで行い、同じ設定ディレクトリを共有する。
  const cli = process.env.WIN_DEV_CLI
  if (typeof cli !== 'string' || cli.trim() === '') {
    console.error('WIN_DEV_CLI is required (path to the CLI binary from the same release)')
    process.exit(2)
  }
  process.env.WIN_DEV_CONFIG_DIR = work
  const cliVersion = await run(resolve(cli), ['--version'], { timeoutMs: 30_000 })
  console.log(`cli: ${resolve(cli)} → ${cliVersion.stdout.trim() || cliVersion.stderr.trim()}`)

  relay = await startRelay({})
  host = await startMockHost({ relayUrl: relay.url })
  const pairing = host.newPairing()
  const paired = await runCli(resolve(cli), ['pair', pairing.uri], { configDir: work })
  assert(paired.code === 0, `CLI でのペアリングに失敗した: ${paired.stderr.trim()}`)
  console.log('paired (CLI)')

  if (useWebDriver) {
    tauriDriver = await startTauriDriver({
      nativeDriver: process.env.TAURI_NATIVE_DRIVER || undefined,
      log: (entry) => console.log(JSON.stringify(entry)),
    })
    driver = tauriDriver.driver
    console.log('tauri-driver ready')
  }

  // ── 1. 起動 ─────────────────────────────────────────────────
  await step('1. 起動', async () => {
    if (!useWebDriver) {
      // macOS: tauri-driver 非対応。アプリを起動し、ホットキーで窓を出すところまで見る。
      legacyProcess = launchGui(appPath, { configDir: work })
      await sleep(9000)
      // 実行ファイル名は win-dev-desktop など Tauri 側の名前になる。パスで引く。
      const alive = await run('pgrep', ['-f', appPath], { timeoutMs: 15_000 })
      assert(alive.code === 0, 'GUI プロセスが起動していない')
      const hotkey = await legacy.hotkey()
      await sleep(2500)
      await screenshot('started')
      if (hotkey.ok !== true) return { skip: true, reason: hotkey.reason }
      const log = `${legacyProcess.captured.stdout}${legacyProcess.captured.stderr}`
      show('app log', log.trim() === '' ? '(出力なし)' : log.slice(-800))
      return { detail: 'osascript 方式で起動（窓はホットキーで表示）' }
    }
    await driver.newSession(appPath)
    const tauri = await driver.js('return typeof window.__TAURI_INTERNALS__ !== "undefined"')
    assert(tauri === true, 'Tauri の IPC が見えない（WebView ではない？）')
    const title = await driver.js('return document.title')
    show('title', String(title))
    await screenshot('started')
    return { detail: `session ok / title="${title}"` }
  })

  // ── 2. 窓表示（Tauri command で切り替え） ────────────────────
  await step('2. 窓表示（show_window / hide_window）', async () => {
    if (!useWebDriver) return { skip: true, reason: 'WebDriver が無い環境' }
    const before = await driver.js('return document.visibilityState')
    show('visibility before', String(before))
    await driver.js('return window.__TAURI_INTERNALS__.invoke("show_window")')
    await sleep(1500)
    const after = await driver.js('return document.visibilityState')
    show('visibility after show', String(after))
    await screenshot('window-shown')
    const hidden = await driver.js('return window.__TAURI_INTERNALS__.invoke("hide_window")')
    void hidden
    await sleep(800)
    const hiddenState = await driver.js('return document.visibilityState')
    show('visibility after hide', String(hiddenState))
    await driver.js('return window.__TAURI_INTERNALS__.invoke("show_window")')
    await sleep(1200)
    // ホットキーの登録可否はアプリの stderr に出る。
    const appLog = `${tauriDriver.output.stdout}${tauriDriver.output.stderr}`
    const failed = /cannot register the global shortcut/.test(appLog)
    show('global shortcut', failed ? '登録に失敗（アプリのログ）' : '登録できた（失敗ログなし）')
    assert(after === 'visible', `show_window の後も visibilityState=${String(after)}`)
    return { detail: `before=${String(before)} → after=${String(after)} / hotkey=${failed ? '未登録' : '登録済み'}` }
  })

  // ── 3. 入力して送信 ─────────────────────────────────────────
  await step('3. 入力して送信（模擬ホストが受信）', async () => {
    const text = 'e2e gui ping'
    if (!useWebDriver) {
      // macOS: osascript で打つ
      const front = await legacy.focus()
      if (front.ok !== true) return { skip: true, reason: front.reason }
      const typed = await legacy.typeText(text)
      if (typed.ok !== true) return { skip: true, reason: typed.reason }
      const entered = await legacy.key('enter')
      if (entered.ok !== true) return { skip: true, reason: entered.reason }
      const received = await waitFor(() => host.sent().includes(text), { timeoutMs: 25_000, intervalMs: 500 })
      await screenshot('after-send')
      assert(received !== undefined, `模擬ホストが "${text}" を受信しない`)
      return { detail: 'osascript 経由で受信' }
    }
    const input = await driver.waitForElement('input[placeholder*="に指示"]')
    assert(input !== undefined, '入力欄が見つからない')
    await driver.click(input)
    await driver.type(input, text)
    await driver.keys(input, [RETURN_KEY])
    const received = await waitFor(() => host.sent().includes(text), { timeoutMs: 30_000, intervalMs: 500 })
    await sleep(2000)
    await screenshot('after-send')
    assert(received !== undefined, `模擬ホストが "${text}" を受信しない（送信されていない）`)
    return { detail: `host received "${text}"` }
  })

  // ── 4. 回答カード ───────────────────────────────────────────
  await step('4. 回答待ちカードを開いて回答', async () => {
    if (!useWebDriver) return { skip: true, reason: 'WebDriver が無いのでカード操作は未対応' }
    const before = host.answers().length
    const question = 'e2e からの質問です。押して答えてください。'
    host.askQuestion({ question, options: [{ label: 'はい' }] })
    // 監視は 10 秒間隔。行が出るまで待つ。
    await clickByText(question, { timeoutMs: 25_000 })
    show('card', '行を開いた')
    await sleep(800)
    await screenshot('card-open')
    await clickByText('はい', { tag: 'button', timeoutMs: 15_000 })
    const answered = await waitFor(() => host.answers().length > before, { timeoutMs: 20_000, intervalMs: 500 })
    await sleep(1200)
    await screenshot('answered')
    assert(answered !== undefined, 'answer-question が模擬ホストに届かない')
    const answer = host.answers().at(-1)
    show('answer', JSON.stringify(answer))
    return { detail: `answered: ${JSON.stringify(answer.answer)}` }
  })

  // ── 5. フォーム（show_view） ────────────────────────────────
  await step('5. フォームに入力して送信', async () => {
    if (!useWebDriver) return { skip: true, reason: 'WebDriver が無いのでフォーム操作は未対応' }
    const before = host.viewReplies().length
    host.askForm({ title: 'e2e のフォーム' })
    await clickByText('e2e のフォーム', { timeoutMs: 25_000 })
    show('card', 'フォームの行を開いた')
    await sleep(800)
    const name = await driver.waitForElement('input[placeholder="e2e-name"]')
    assert(name !== undefined, 'フォームの入力欄が見つからない')
    await driver.click(name)
    await driver.type(name, 'e2e から入力')
    await screenshot('form-filled')
    await clickByText('フォームを送信', { tag: 'button', timeoutMs: 15_000 })
    const replied = await waitFor(() => host.viewReplies().length > before, { timeoutMs: 20_000, intervalMs: 500 })
    assert(replied !== undefined, 'view-reply が模擬ホストに届かない')
    const reply = host.viewReplies().at(-1)
    show('view-reply', JSON.stringify(reply))
    await screenshot('form-sent')
    const fields = reply?.values?.fields ?? {}
    assert(fields.name === 'e2e から入力', `フォームの値が違う: ${JSON.stringify(fields)}`)
    return { detail: `action=${reply.action} fields=${JSON.stringify(fields)}` }
  })

  // ── 6. 設定画面 ─────────────────────────────────────────────
  await step('6. 設定画面を開く', async () => {
    if (!useWebDriver) return { skip: true, reason: 'WebDriver が無い環境' }
    const settings = await driver.waitForElement('button[aria-label="設定"]')
    assert(settings !== undefined, '設定ボタンが見つからない')
    await driver.click(settings)
    const label = await clickByText('ログイン時に起動', { timeoutMs: 15_000 })
    void label
    await sleep(800)
    const version = await driver.js('return document.body.innerText.includes("version:")')
    await screenshot('settings')
    assert(version === true, '設定画面に version 表示が見えない')
    return { detail: '設定ダイアログ表示（version 行あり）' }
  })

  // ── 7. 通知（参考） ─────────────────────────────────────────
  await step('7. 通知（隠している間の新着・参考）', async () => {
    if (!useWebDriver) return { skip: true, reason: 'WebDriver が無い環境' }
    await driver.js('return window.__TAURI_INTERNALS__.invoke("hide_window")')
    await sleep(1000)
    host.postBotMessage('通知のテストです（GUI は隠れています）')
    await sleep(13_000)
    const alive = await driver.js('return 1')
    void alive
    await driver.js('return window.__TAURI_INTERNALS__.invoke("show_window")')
    await sleep(1200)
    await screenshot('notify')
    const shown = await driver.js('return document.body.innerText.includes("通知のテストです")')
    return {
      detail: shown === true ? '隠れている間の新着が窓に反映された' : 'プロセスは生存（本文の反映は未確認・トーストは自動判定しない）',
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
    platform: process.platform,
    arch: process.arch,
    node: process.version,
    mode: useWebDriver ? 'webdriver' : 'osascript',
    finishedAt: new Date().toISOString(),
    pass: results.filter((result) => result.status === 'pass').length,
    fail: results.filter((result) => result.status === 'fail').length,
    skip: results.filter((result) => result.status === 'skip').length,
    steps: results,
    screenshots: results.flatMap((result) => result.screenshots ?? []),
    appLog: `${tauriDriver?.output.stdout ?? ''}${tauriDriver?.output.stderr ?? ''}`.slice(-4000),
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
