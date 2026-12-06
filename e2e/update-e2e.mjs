#!/usr/bin/env node
// 自動更新の実機試験。0.5.1 → 0.5.99（自動）→ 0.5.100（手動）。
//
//   node e2e/update-e2e.mjs
//
// 前提（CI の update-e2e job が用意する）:
//   WIN_DEV_BIN        … 更新される側（旧版 0.5.1）のアプリ。Windows は setup.exe を入れた exe、
//                        Linux は AppImage。
//   UPDATE_DIR         … 配信ディレクトリ。各版の <bundle> と latest.<版>.<good|tampered>.json を置く
//                        （e2e/lib/update-fixture.mjs が作る）。
//   UPDATE_VERSION_AUTO   … 自動更新で上げる版（既定 0.5.99）
//   UPDATE_VERSION_MANUAL … 手動更新で上げる版（既定 0.5.100）
//   UPDATE_PORT        … 配信を待つ localhost のポート（既定 8787）
//   TAURI_NATIVE_DRIVER… msedgedriver.exe（Windows）/ WebKitWebDriver（Linux）
//
// 段:
//   1. 改ざんされた更新（署名は本物・中身は 1 バイト違い）→ 適用されず、設定に理由が出る
//   2. 自動: 起動時の確認 → update-banner → update-restart → 再起動後の版が 0.5.99
//   3. 手動: 設定の「更新を確認」→ update-status / update-notes → update-download →
//      update-progress → ready → 取得済みでもう一度確認しても二重に落とさない →
//      update-restart → 再起動後の版が 0.5.100
//
// 配信元は BATON_E2E=1 と BATON_UPDATE_ENDPOINT で差し替える（W244 で updater_builder に配線）。

import { copyFileSync, createReadStream, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

import { run, sleep, waitFor } from './lib/proc.mjs'
import { startMsedgedriver, startTauriDriver, WebDriverError } from './lib/webdriver.mjs'
import { launchGui } from './lib/gui/os.mjs'

let appPath = process.env.WIN_DEV_BIN
if (typeof appPath !== 'string' || appPath.trim() === '') {
  console.error('WIN_DEV_BIN is required (the installed old-version app)')
  process.exit(2)
}
// Linux の AppImage は FUSE/WebDriver の相性が悪いので、展開して素のバイナリとして動かす。
// 更新は AppImage ファイル（APPIMAGE_PATH）に当たる。
const appImagePath = process.env.APPIMAGE_PATH
const updatesDir = process.env.UPDATE_DIR
if (typeof updatesDir !== 'string' || updatesDir.trim() === '') {
  console.error('UPDATE_DIR is required (directory with the feeds and bundles)')
  process.exit(2)
}
const versionAuto = process.env.UPDATE_VERSION_AUTO || '0.5.99'
const versionManual = process.env.UPDATE_VERSION_MANUAL || '0.5.100'
const port = Number(process.env.UPDATE_PORT || 8787)

const shotsDir = process.env.GUI_SHOTS || join(process.cwd(), 'update-shots')
mkdirSync(shotsDir, { recursive: true })
const work = mkdtempSync(join(tmpdir(), 'baton-update-'))
process.env.BATON_CONFIG_DIR = work
process.env.WIN_DEV_CONFIG_DIR = work
process.env.BATON_E2E = '1'
process.env.BATON_UPDATE_ENDPOINT = `http://127.0.0.1:${port}/latest.json`

const results = []
let driver
let nativeDriver
let tauriDriver
let appProcess
let server
let cleaned = false
let shotIndex = 0
let linuxCandidates = []
let baseline

function log(text) {
  for (const line of String(text).trimEnd().split('\n')) console.log(`    │ ${line}`)
}

async function step(name, fn) {
  const started = Date.now()
  console.log(`── ${name} ───────────────────────────────────────`)
  try {
    const detail = await fn()
    const ms = Date.now() - started
    results.push({ name, status: 'pass', detail: detail ?? '', ms })
    console.log(`  PASS: ${detail ?? ''}${ms ? ` (${ms}ms)` : ''}`)
    return true
  } catch (error) {
    const ms = Date.now() - started
    results.push({ name, status: 'fail', detail: String(error?.message ?? error), ms })
    console.log(`  FAIL: ${String(error?.message ?? error)}`)
    if (error?.stack) console.log(error.stack.split('\n').slice(1, 6).join('\n'))
    return false
  }
}

// ── 設定（Config は snake_case。camelCase では読まれない） ──────
function writeConfig({ updateCheck = true } = {}) {
  const config = {
    version: 1,
    identity: null,
    host: null,
    paired_at: null,
    theme: 'dark',
    // 失敗理由は日本語で出るので、runner の言語に左右されないよう明示する。
    language: 'ja',
    default_bot: '総指揮',
    update_check: updateCheck,
    update_apply: true,
  }
  writeFileSync(join(work, 'config.json'), `${JSON.stringify(config, null, 2)}\n`)
}

// ── 配信（localhost の静的サーバ。進捗が見えるよう少し絞る） ────
function startServer(dir) {
  const root = resolve(dir)
  return new Promise((resolvePromise, reject) => {
    const instance = createServer((request, response) => {
      const name = decodeURIComponent((request.url || '/').split('?')[0]).replace(/^\/+/, '')
      const path = join(root, name)
      if (!path.startsWith(root) || !existsSync(path) || !statSync(path).isFile()) {
        console.log(`    │ 404 ${request.url}`)
        response.writeHead(404, { 'content-type': 'text/plain' })
        response.end('not found')
        return
      }
      console.log(`    │ 200 ${request.url} (${statSync(path).size} bytes)`)
      const size = statSync(path).size
      const type = name.endsWith('.json') ? 'application/json' : 'application/octet-stream'
      response.writeHead(200, { 'content-type': type, 'content-length': size })
      // 小さいファイルはゆっくり、大きいファイルはそれなりに。update-progress を観測できる速さにする。
      const chunk = 64 * 1024
      const delay = size < 20 * 1024 * 1024 ? 128 : 16
      const stream = createReadStream(path, { highWaterMark: chunk })
      stream.on('data', (buffer) => {
        response.write(buffer)
        stream.pause()
        setTimeout(() => stream.resume(), delay)
      })
      stream.on('end', () => response.end())
      stream.on('error', () => response.end())
    })
    instance.on('error', reject)
    instance.listen(port, '127.0.0.1', () => resolvePromise(instance))
  })
}

/** 配信する latest.json を差し替える。 */
function useManifest(version, kind) {
  copyFileSync(join(updatesDir, `latest.${version}.${kind}.json`), join(updatesDir, 'latest.json'))
  log(`latest.json <- latest.${version}.${kind}.json`)
}

// ── アプリの起動と WebDriver 接続 ─────────────────────────────
async function waitDevtools(timeoutMs = 45_000) {
  return waitFor(
    async () => {
      try {
        const response = await fetch('http://127.0.0.1:9222/json/version')
        return response.ok ? await response.json() : undefined
      } catch {
        return undefined
      }
    },
    { timeoutMs, intervalMs: 700 },
  )
}

async function stopDriverOnly() {
  try {
    await driver?.deleteSession()
  } catch {
    /* 落ちていてよい */
  }
  driver = undefined
  try {
    await nativeDriver?.stop()
  } catch {
    /* 同上 */
  }
  nativeDriver = undefined
  try {
    await tauriDriver?.stop()
  } catch {
    /* 同上 */
  }
  tauriDriver = undefined
}

/** squashfs-root の中から実行可能な baton らしきファイルを探す。 */
function findExecutable(root) {
  const queue = [root]
  while (queue.length > 0) {
    const dir = queue.shift()
    let entries = []
    try {
      entries = readdirSync(dir, { withFileTypes: true })
    } catch {
      continue
    }
    for (const entry of entries) {
      const path = join(dir, entry.name)
      if (entry.isDirectory()) {
        if (entry.name === 'usr' || entry.name === 'bin' || dir === root) queue.push(path)
        continue
      }
      if (!/^baton/i.test(entry.name)) continue
      try {
        if ((statSync(path).mode & 0o111) !== 0) return path
      } catch {
        /* 読めないものは飛ばす */
      }
    }
  }
  return undefined
}

/** AppImage を展開して、中の実行ファイルを appPath にする（更新のたびに呼ぶ）。 */
async function prepareLinuxBinary() {
  if (process.platform === 'win32' || !appImagePath) return
  const file = resolve(appImagePath)
  if (!existsSync(file)) throw new Error(`AppImage が無い: ${file}`)
  const dir = mkdtempSync(join(work, 'appdir-'))
  const result = await run('sh', ['-c', 'cd "$1" && "$2" --appimage-extract', 'sh', dir, file], {
    timeoutMs: 180_000,
  })
  if (result.code !== 0) throw new Error(`AppImage を展開できない: ${result.stderr.trim()}`)
  const root = join(dir, 'squashfs-root')
  // AppRun（同梱ライブラリと WebKit の探索パスを用意する入口）を先に試す。素のバイナリは
  // 同梱 WebKit の子プロセス（WebKitNetworkProcess）を spawn できずに即落ちる（0.6.1 で実測:
  // "Failed to spawn child process .../webkit2gtk-4.1/WebKitNetworkProcess"）。
  // 素のバイナリは AppRun が無いときの保険として残す。
  const candidates = ['AppRun', 'usr/bin/baton-desktop', 'usr/bin/baton', 'usr/bin/Baton']
    .map((suffix) => join(root, suffix))
    .filter((path) => existsSync(path))
  const found = findExecutable(root)
  if (found && !candidates.includes(found)) candidates.push(found)
  if (candidates.length === 0) {
    const listing = []
    for (const sub of ['', 'usr', 'usr/bin']) {
      const path = join(root, sub)
      if (!existsSync(path)) continue
      listing.push(`${sub || '.'}: ${readdirSync(path).join(' ')}`)
    }
    throw new Error(`展開先に実行ファイルが無い（${listing.join(' / ')}）`)
  }
  linuxCandidates = candidates
  appPath = candidates[0]
  log(`AppImage を展開: 候補 ${candidates.join(', ')}`)
  // 初回起動は WebKit の初期化で異常に遅いことがある。WebDriver の前に 5 秒だけ素で動かす。
  if (process.env.LINUX_WARMUP !== '0') {
    await run('sh', ['-c', `"${candidates[0]}" >/dev/null 2>&1 & pid=$!; sleep 5; kill $pid 2>/dev/null; wait $pid 2>/dev/null; true`], {
      timeoutMs: 30_000,
    })
    // ウォームアップの子（baton-desktop / WebKit のプロセス）は親を殺しても残る。
    // 残すと単一インスタンスのソケットを握ったまま次の起動が即終了する。
    await run('sh', ['-c', 'pkill -x baton-desktop; pkill -x WebKitWebProcess; pkill -x WebKitNetworkProcess; true'], {
      timeoutMs: 15_000,
    })
    await sleep(1000)
    log('Linux: 起動のウォームアップを行った')
  }
}

/** Windows: baton-desktop が「連続して居ない」状態になるまで待つ（インストーラの再起動対策）。 */
async function waitForAppQuiet(seconds = 5, timeoutMs = 90_000) {
  if (process.platform !== 'win32') return
  const started = Date.now()
  let quiet = 0
  while (Date.now() - started < timeoutMs && quiet < seconds) {
    // アプリだけでなく、まだ動いている NSIS の setup.exe も見る（終わるときに再起動してくる）。
    const left = await run('tasklist', ['/FO', 'CSV', '/NH'], { timeoutMs: 15_000 })
    const busy = /baton-desktop\.exe|setup\.exe/i.test(left.stdout)
    quiet = busy ? 0 : quiet + 1
    if (quiet >= seconds) break
    await sleep(1000)
  }
}

async function startApp() {
  if (process.platform === 'win32') {
    await waitForAppQuiet()
    try {
      await startAppOnce()
    } catch (error) {
      // インストーラの再起動と競合すると 2 本目が単一インスタンスで落ちる。1 回だけやり直す。
      log(`起動に失敗（${String(error?.message ?? error)}）→ 落としてやり直す`)
      await stopApp()
      await startAppOnce()
    }
    return
  }
  try {
    await startAppOnce()
  } catch (error) {
    log(`起動に失敗（${String(error?.message ?? error)}）→ やり直す`)
    await stopApp()
    await startAppOnce()
  }
}

async function startAppOnce() {
  await prepareLinuxBinary()
  if (process.platform === 'win32') {
    appProcess = launchGui(resolve(appPath), {
      configDir: work,
      env: { WIN_DEV_E2E: '1' },
      args: ['--remote-debugging-port=9222'],
    })
    const devtools = await waitDevtools()
    if (devtools === undefined) throw new WebDriverError('WebView2 の DevTools が開かない')
    const driverPath = process.env.TAURI_NATIVE_DRIVER
    if (typeof driverPath !== 'string' || driverPath.trim() === '') {
      throw new WebDriverError('TAURI_NATIVE_DRIVER (msedgedriver.exe) が要る')
    }
    nativeDriver = await startMsedgedriver(resolve(driverPath), { log: (entry) => console.log(JSON.stringify(entry)) })
    driver = nativeDriver.driver
    await driver.newEdgeSession('127.0.0.1:9222')
  } else {
    // FUSE に依存せず起動する（ランナーに libfuse2 が無くても動く）。
    // APPIMAGE は更新の差し替え先として自分で渡す（展開して起動すると自動では入らない）。
    if (appImagePath) process.env.APPIMAGE = resolve(appImagePath)
    const candidates = linuxCandidates.length > 0 ? linuxCandidates : [resolve(appPath)]
    let lastError
    for (const candidate of candidates) {
      try {
        tauriDriver = await startTauriDriver({
          nativeDriver: process.env.TAURI_NATIVE_DRIVER || undefined,
          log: (entry) => console.log(JSON.stringify(entry)),
        })
        driver = tauriDriver.driver
        await driver.newSession(resolve(candidate))
        appPath = candidate
        log(`起動: ${candidate}`)
        lastError = undefined
        break
      } catch (error) {
        lastError = error
        log(`起動できず（${candidate}）: ${String(error?.message ?? error)}`)
        await stopDriverOnly()
        // セッションが張れない原因を見るため、アプリを単体で 8 秒だけ動かす
        const probe = await run('sh', ['-c', `timeout 8 "${candidate}" 2>&1 | head -30`], { timeoutMs: 20_000 })
        if (probe.stdout.trim() !== '') log(`アプリ単体の出力:\n${probe.stdout.trim()}`)
        else log(`アプリ単体の出力: （なし・終了コード ${probe.code}）`)
      }
    }
    if (lastError) throw lastError
  }
  await driver.waitForElement('[data-testid="cmd-input"]', { timeoutMs: 60_000 })
  await sleep(1200)
}

async function stopApp() {
  await stopDriverOnly()
  try {
    appProcess?.child.kill('SIGKILL')
  } catch {
    /* 同上 */
  }
  appProcess = undefined
  if (process.platform === 'win32') {
    // インストーラが入れ替えたあとは、こちらの kill の後に別プロセスが立ち上がることがある。
    // 3 秒連続で居なくなるまで待ってから次に進む。
    let quiet = 0
    for (let attempt = 0; attempt < 20 && quiet < 3; attempt += 1) {
      await run('taskkill', ['/IM', 'baton-desktop.exe', '/F'], { timeoutMs: 10_000 })
      await sleep(1000)
      const left = await run('tasklist', ['/FI', 'IMAGENAME eq baton-desktop.exe'], { timeoutMs: 10_000 })
      quiet = left.stdout.includes('baton-desktop') ? 0 : quiet + 1
    }
  } else {
    for (const name of ['baton-desktop', 'tauri-driver', 'WebKitWebDriver']) {
      await run('pkill', ['-x', name], { timeoutMs: 10_000 })
    }
    for (const name of ['WebKitWebProcess', 'WebKitNetworkProcess']) {
      await run('pkill', ['-x', name], { timeoutMs: 10_000 })
    }
    // 4444 が空くまで待つ（前の tauri-driver が残っていると次のセッションが張れない）
    const started = Date.now()
    while (Date.now() - started < 20_000) {
      const probe = await run('sh', ['-c', 'ss -ltn 2>/dev/null | grep -q ":4444 " && echo busy || echo free'], { timeoutMs: 10_000 })
      if (probe.stdout.trim() === 'free') break
      await sleep(1000)
    }
  }
  await sleep(1500)
}

async function screenshot(label) {
  shotIndex += 1
  const path = join(shotsDir, `${process.platform}-update-${String(shotIndex).padStart(2, '0')}-${label}.png`)
  try {
    await driver.screenshot(path)
    console.log(`    │ shot: ${path}`)
  } catch (error) {
    console.log(`    │ shot failed: ${String(error?.message ?? error)}`)
  }
  return path
}

async function openSettings() {
  const button = await driver.waitForElement('[data-testid="settings-button"]', { timeoutMs: 20_000 })
  if (button === undefined) throw new Error('settings-button が無い')
  await driver.click(button)
  const dialog = await driver.waitForElement('[data-testid="settings-dialog"]', { timeoutMs: 20_000 })
  if (dialog === undefined) throw new Error('settings-dialog が出ない')
  return dialog
}

async function closeSettings() {
  // Escape はアプリ全体のショートカットに拾われることがあるので、戻る（action-cancel）を押す。
  if (await present('action-cancel')) {
    await clickTestId('action-cancel', { timeoutMs: 10_000 })
  } else {
    await safeJs(
      `if (document.querySelector('[data-testid="settings-dialog"]')) { window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true } return false`,
    )
  }
  await waitFor(async () => (await driver.js(`return document.querySelector('[data-testid="settings-dialog"]') === null`)) === true, {
    timeoutMs: 10_000,
    intervalMs: 300,
  })
}

/** WebKitWebDriver はたまに 20 秒で切れる。読み取り系は 1 回だけやり直す。 */
async function safeJs(script, args = []) {
  for (let attempt = 0; ; attempt += 1) {
    try {
      return await driver.js(script, args)
    } catch (error) {
      if (attempt >= 1) throw error
      console.log(`    │ js retry: ${String(error?.message ?? error)}`)
      await sleep(800)
    }
  }
}

async function textOf(testid) {
  return safeJs(`var el = document.querySelector('[data-testid="${testid}"]'); return el ? el.innerText : ''`)
}

async function present(testid) {
  return safeJs(`return document.querySelector('[data-testid="${testid}"]') !== null`)
}

// アプリが入れ替わる（更新の適用）と WebDriver のセッションは切れる。それは失敗ではなく
// 「更新が走った」の合図なので、そういう段では切れたことを許して繋ぎ直しに進む。
const SESSION_DEAD =
  /invalid session id|session deleted|session terminated|browser has closed|not connected to devtools|disconnected|no such window|chrome not reachable|target closed|page crash/i

function isSessionDead(error) {
  return SESSION_DEAD.test(String(error?.message ?? error))
}

async function clickTestId(name, { timeoutMs = 20_000, tolerateExit = false } = {}) {
  try {
    const element = await driver.waitForElement(`[data-testid="${name}"]`, { timeoutMs })
    if (element === undefined) throw new Error(`data-testid="${name}" が見つからない`)
    for (let attempt = 0; ; attempt += 1) {
      try {
        await driver.click(element)
        return 'clicked'
      } catch (error) {
        if (tolerateExit && isSessionDead(error)) {
          log(`${name} を押した後にセッションが切れた（アプリが入れ替わる）`)
          return 'exited'
        }
        if (attempt >= 1) throw error
        console.log(`    │ click retry (${name}): ${String(error?.message ?? error)}`)
        await sleep(800)
      }
    }
  } catch (error) {
    if (tolerateExit && isSessionDead(error)) {
      log(`${name} の前にセッションが切れた（アプリが入れ替わる）`)
      return 'exited'
    }
    throw error
  }
}

/** present の耐性版。セッションが切れていたら 'dead' を返す。 */
async function presentOrDead(testid) {
  try {
    return await present(testid)
  } catch (error) {
    if (isSessionDead(error)) return 'dead'
    throw error
  }
}

async function readVersion() {
  const text = (await textOf('settings-dialog')) || ''
  const match = /version:\s*([0-9][0-9.]*)/.exec(text)
  if (match === null) throw new Error(`設定に版が出ない: ${text.slice(0, 200)}`)
  return match[1]
}

/** 更新の結果を待つ。banner（ready）か、アプリが落ちて入れ替わる（Windows の NSIS）か。 */
async function waitForUpdateOutcome(timeoutMs) {
  const started = Date.now()
  while (Date.now() - started < timeoutMs) {
    try {
      if (await present('update-banner')) return 'banner'
    } catch {
      // セッションが切れた = アプリが終了してインストーラに交代した
      return 'exited'
    }
    if (process.platform === 'win32') {
      const alive = await fetch('http://127.0.0.1:9222/json/version')
        .then((response) => response.ok)
        .catch(() => false)
      if (!alive) return 'exited'
    }
    await sleep(1000)
  }
  throw new Error('update-banner もプロセスの入れ替わりも起きない')
}

/** 更新のあとでアプリに繋ぎ直す（Windows は devtools、Linux は AppImage を起動し直す）。 */
async function reattachAfterInstall() {
  await stopDriverOnly()
  await waitForAppQuiet(8, 150_000)
  if (process.platform === 'win32') {
    let devtools = await waitDevtools(60_000)
    if (devtools === undefined) {
      // インストーラが再起動した場合は引数が無く DevTools が開かない。single-instance の
      // 邪魔をしないよう一度落としてから、こちらの引数で起動し直す。
      log('再起動後の WebView2 が無い → いったん落として起動し直す')
      await run('taskkill', ['/IM', 'baton-desktop.exe', '/F'], { timeoutMs: 10_000 })
      await sleep(1500)
      appProcess = launchGui(resolve(appPath), {
        configDir: work,
        env: { WIN_DEV_E2E: '1' },
        args: ['--remote-debugging-port=9222'],
      })
      devtools = await waitDevtools(90_000)
    }
    if (devtools === undefined) throw new Error('再起動後の WebView2 に繋がらない')
    nativeDriver = await startMsedgedriver(resolve(process.env.TAURI_NATIVE_DRIVER), {
      log: (entry) => console.log(JSON.stringify(entry)),
    })
    driver = nativeDriver.driver
    await driver.newEdgeSession('127.0.0.1:9222')
  } else {
    // AppImage はファイルが置き換わる。旧プロセスを落として差し替わった AppImage を起動し直す。
    // 差し替えは「終了してから書く」ので、ファイルが変わるまで待つ（直後に読むと旧版を掴む）。
    await stopApp()
    const target = appImagePath ? resolve(appImagePath) : resolve(appPath)
    const replaced = await waitFor(
      () => {
        try {
          return readFileSync(target).equals(baseline) ? undefined : true
        } catch {
          return undefined
        }
      },
      { timeoutMs: 90_000, intervalMs: 1000 },
    )
    if (replaced !== true) throw new Error('AppImage が置き換わっていない（更新が適用されていない）')
    await startApp()
  }
  await driver.waitForElement('[data-testid="cmd-input"]', { timeoutMs: 60_000 })
}

async function expectVersion(expected, label) {
  await openSettings()
  const got = await readVersion()
  await screenshot(label)
  await closeSettings()
  if (got !== expected) throw new Error(`版が ${got}（期待 ${expected}）`)
}

// ── 本体 ───────────────────────────────────────────────────────
async function main() {
  writeConfig()
  baseline = readFileSync(appImagePath ? resolve(appImagePath) : resolve(appPath))
  server = await startServer(updatesDir)
  log(`serving ${resolve(updatesDir)} on http://127.0.0.1:${port}`)

  // 1. 改ざんされた更新（署名は本物・中身が違う）
  useManifest(versionAuto, 'tampered')
  // 配信の自己チェック（アプリを起動する前に、latest.json が本当に返ることを確かめる）
  const probe = await fetch(`http://127.0.0.1:${port}/latest.json`)
  log(`probe latest.json: ${probe.status}`)
  if (probe.status !== 200) throw new Error(`配信の自己チェックに失敗（${probe.status}）`)
  await step('1. 改ざんされた更新は適用されない', async () => {
    await startApp()
    const message = await waitFor(
      async () => {
        if (await present('update-banner')) return '__banner__'
        await openSettings()
        const text = (await textOf('settings-update-message')) || (await textOf('update-status'))
        console.log(`    │ status: ${String(text).replace(/\s+/g, ' ').slice(0, 120)}`)
        await closeSettings()
        return text && text.trim() !== '' && /失敗|署名|検証|signature|verify/i.test(text) ? text.trim() : undefined
      },
      { timeoutMs: 180_000, intervalMs: 2000 },
    )
    if (message === '__banner__') throw new Error('改ざんされたのに update-banner が出た（署名検証が効いていない）')
    if (message === undefined) throw new Error('失敗の理由が設定に出ない')
    await openSettings()
    await screenshot('settings-tampered')
    const retry = await present('update-retry')
    await closeSettings()
    if (!retry) throw new Error('update-retry が出ない')
    return `banner なし / 理由: ${message.replace(/\s+/g, ' ').slice(0, 100)} / update-retry あり`
  })
  await stopApp()

  // 2. 自動の流れ
  useManifest(versionAuto, 'good')
  await step(`2. 自動: 起動時の確認 → v${versionAuto}`, async () => {
    await stopApp()
    await startApp()
    const outcome = await waitForUpdateOutcome(300_000)
    if (outcome === 'banner') {
      const bannerText = await driver.textContent('[data-testid="update-banner"]')
      if (!bannerText.includes(versionAuto)) throw new Error(`banner の版が違う: ${bannerText}`)
      await screenshot('banner')
      await clickTestId('update-restart', { timeoutMs: 30_000, tolerateExit: true })
      await sleep(3000)
      await reattachAfterInstall()
    } else {
      // Windows の NSIS はダウンロード後に自分でアプリを落として入れ替える（banner は出ない）
      log('アプリが入れ替わった（インストーラが再起動する）')
      await reattachAfterInstall()
    }
    if (await present('update-banner')) throw new Error('更新後も banner が残っている')
    await expectVersion(versionAuto, 'settings-after-auto')
    return `v${versionAuto}（${outcome === 'banner' ? 'banner → 再起動' : 'インストーラが入れ替え'}）`
  })

  // 3. 手動の流れ（自動で上がった版 → もう 1 段上）
  await step(`3. 手動: 確認 → download → progress → v${versionManual}`, async () => {
    useManifest(versionManual, 'good')
    // 手動の流れを見るので、起動時の自動確認は切っておく（次の起動に効く）。
    writeConfig({ updateCheck: false })
    // 段 2 から動いているアプリをそのまま使う（再起動すると単一インスタンスと競合する）。
    if (driver === undefined) throw new Error('段 2 のアプリに繋がっていない')
    await openSettings()

    // パレットの更新コマンド
    await closeSettings()
    const input = await driver.find('[data-testid="cmd-input"]')
    await driver.clear(input)
    await driver.type(input, 'update')
    await sleep(600)
    const updateRow = await safeJs(`return document.querySelector('[data-testid="cmd-row"][data-id="update"]') !== null`)
    if (!updateRow) throw new Error('パレットに update の行が無い')
    await screenshot('palette-update')
    await driver.clear(input)
    await sleep(400)

    await openSettings()
    await clickTestId('settings-update-check')

    // 確認 → available（版と notes）
    await waitFor(async () => (await present('update-download')) === true, { timeoutMs: 90_000, intervalMs: 500 })
    const status = (await textOf('update-status')) || ''
    if (!status.includes(versionManual)) throw new Error(`update-status に版が出ない: ${status}`)
    if (((await textOf('update-notes')) || '').trim() === '') throw new Error('update-notes が出ない')
    await screenshot('settings-available')

    // ダウンロード。進捗が見えたら控える。
    await clickTestId('update-download')
    let sawProgress = false
    const started = Date.now()
    let outcome = undefined
    while (Date.now() - started < 300_000) {
      // Windows の NSIS はダウンロード後に自分でアプリを落として入れ替える。DOM を読む前に
      // DevTools の生存を見て、落ちていたら「入れ替えが走った」として扱う（読むとセッションが死ぬ）。
      if (process.platform === 'win32') {
        const alive = await fetch('http://127.0.0.1:9222/json/version')
          .then((response) => response.ok)
          .catch(() => false)
        if (!alive) {
          outcome = 'exited'
          break
        }
      }
      const progress = await presentOrDead('update-progress')
      if (progress === 'dead') {
        outcome = 'exited'
        break
      }
      if (progress) {
        if (!sawProgress) await screenshot('settings-progress')
        sawProgress = true
      }
      const ready = await presentOrDead('update-restart')
      if (ready === 'dead') {
        outcome = 'exited'
        break
      }
      if (ready) {
        outcome = 'banner'
        break
      }
      await sleep(400)
    }
    if (outcome === undefined) throw new Error('ダウンロードが終わらない（ready も入れ替わりも起きない）')

    if (outcome === 'banner') {
      // 取得済みでもう一度確認しても二重に落とさない
      await clickTestId('settings-update-check')
      await sleep(2500)
      if (await present('update-progress')) throw new Error('取得済みなのに再ダウンロードが始まった')
      if (!(await present('update-restart'))) throw new Error('再確認で ready が消えた')
      await screenshot('settings-ready')
      await closeSettings()
      await clickTestId('update-restart', { timeoutMs: 30_000, tolerateExit: true })
      await sleep(3000)
      await reattachAfterInstall()
    } else {
      await reattachAfterInstall()
    }
    if (await present('update-banner')) throw new Error('更新後も banner が残っている')
    await expectVersion(versionManual, 'settings-after-manual')
    return `v${versionManual} / progress 観測=${sawProgress} / ${outcome === 'banner' ? 'ready → 再起動' : 'インストーラが入れ替え'}`
  })

  await stopApp()

  const pass = results.filter((r) => r.status === 'pass').length
  const fail = results.filter((r) => r.status === 'fail').length
  console.log('')
  for (const r of results) console.log(`  ${r.name.padEnd(52)} ${r.status.toUpperCase()}  ${r.detail}`)
  console.log(`update pass=${pass} fail=${fail} / platform=${process.platform}`)
  const resultPath = process.env.UPDATE_RESULT || join(process.cwd(), 'update-result.json')
  writeFileSync(
    resultPath,
    `${JSON.stringify({ mode: 'update', platform: process.platform, versions: [versionAuto, versionManual], pass, fail, results }, null, 2)}\n`,
  )
  console.log(`result json: ${resultPath}`)
  return fail === 0 ? 0 : 1
}

main()
  .then(async (code) => {
    await cleanup()
    process.exit(code)
  })
  .catch(async (error) => {
    console.error(`FAIL: ${String(error?.stack ?? error)}`)
    await cleanup()
    process.exit(1)
  })

async function cleanup() {
  if (cleaned) return
  cleaned = true
  await stopApp()
  try {
    server?.close()
  } catch {
    /* 同上 */
  }
  try {
    await run('pkill', ['-f', 'Baton'], { timeoutMs: 10_000 })
  } catch {
    /* 同上 */
  }
}
