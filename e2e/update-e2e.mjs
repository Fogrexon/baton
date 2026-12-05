#!/usr/bin/env node
// 自動更新の実機試験（v0.5.1 → v0.5.99）。
//
//   node e2e/update-e2e.mjs
//
// 前提（CI の update-e2e job が用意する）:
//   WIN_DEV_BIN         … 更新される側（旧版）のアプリ。Windows は setup.exe を入れた exe、
//                         Linux は AppImage。
//   UPDATE_DIR          … latest.json と更新ファイル（新版のインストーラ）を置いたディレクトリ。
//   UPDATE_PORT         … 配信を待つ localhost のポート（既定 8787）
//   TAURI_NATIVE_DRIVER … msedgedriver.exe（Windows）/ WebKitWebDriver（Linux）
//   WIN_DEV_CONFIG_DIR  … 設定ディレクトリ（試験用の一時ディレクトリ）
//
// 流れ:
//   1. 改ざんした版（latest.json の signature は本物、ファイルは 1 バイト書き換え）を配る
//      → banner が出ない・設定の更新欄に理由が出る ことを確かめる
//   2. 正しい版を配り直して起動 → update-banner → update-restart → 再起動後の版が 0.5.99
//
// アプリ側の不具合（BATON_UPDATE_ENDPOINT が updater に効かない）があるため、配信元は
// ビルド時に tauri.conf.json へ埋めてある（release.yml の update-e2e job）。env も渡すが、
// 効くようになればそのまま同じ経路で動く。

import { createServer } from 'node:http'
import { copyFileSync, createReadStream, existsSync, mkdirSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

import { run, sleep, waitFor } from './lib/proc.mjs'
import { startMsedgedriver, startTauriDriver, WebDriverError } from './lib/webdriver.mjs'
import { launchGui } from './lib/gui/os.mjs'

const appPath = process.env.WIN_DEV_BIN
if (typeof appPath !== 'string' || appPath.trim() === '') {
  console.error('WIN_DEV_BIN is required (the installed old-version app)')
  process.exit(2)
}
const updatesDir = process.env.UPDATE_DIR
if (typeof updatesDir !== 'string' || updatesDir.trim() === '') {
  console.error('UPDATE_DIR is required (directory with latest.json and the new bundle)')
  process.exit(2)
}
const version = process.env.UPDATE_VERSION || '0.5.99'
const port = Number(process.env.UPDATE_PORT || 8787)
const targetVersion = process.env.UPDATE_TARGET || version

const shotsDir = process.env.GUI_SHOTS || join(process.cwd(), 'update-shots')
mkdirSync(shotsDir, { recursive: true })
const work = mkdtempSync(join(tmpdir(), 'baton-update-'))
process.env.BATON_CONFIG_DIR = work
process.env.WIN_DEV_CONFIG_DIR = work
process.env.BATON_E2E = '1'

const results = []
let driver
let nativeDriver
let tauriDriver
let appProcess
let server
let phase = 'setup'
let cleaned = false
let shotIndex = 0

function writeConfig() {
  const config = {
    version: 1,
    identity: null,
    host: null,
    pairedAt: null,
    theme: 'dark',
    updateCheck: true,
    updateApply: true,
  }
  writeFileSync(join(work, 'config.json'), `${JSON.stringify(config, null, 2)}\n`)
}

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
    return false
  }
}

// ── 配信（localhost の静的サーバ） ─────────────────────────────
const MIME = { '.json': 'application/json', '.exe': 'application/octet-stream', '.AppImage': 'application/octet-stream' }

function startServer(dir) {
  return new Promise((resolvePromise, reject) => {
    const instance = createServer((request, response) => {
      const name = decodeURIComponent((request.url || '/').split('?')[0]).replace(/^\/+/, '')
      const path = join(dir, name)
      if (!path.startsWith(resolve(dir)) || !existsSync(path) || !statSync(path).isFile()) {
        response.writeHead(404, { 'content-type': 'text/plain' })
        response.end('not found')
        return
      }
      const size = statSync(path).size
      response.writeHead(200, {
        'content-type': MIME[name.slice(name.lastIndexOf('.'))] || 'application/octet-stream',
        'content-length': size,
      })
      createReadStream(path).pipe(response)
    })
    instance.on('error', reject)
    instance.listen(port, '127.0.0.1', () => resolvePromise(instance))
  })
}

const endpoint = `http://127.0.0.1:${port}/latest.json`

/** 配信する latest.json を差し替える（改ざん版 → 正しい版）。 */
function useManifest(name) {
  copyFileSync(join(updatesDir, name), join(updatesDir, 'latest.json'))
  log(`latest.json <- ${name}`)
}

// ── アプリの起動と WebDriver 接続 ─────────────────────────────
async function waitDevtools(timeoutMs = 45_000) {
  return waitFor(
    async () => {
      try {
        const response = await fetch(`http://127.0.0.1:9222/json/version`)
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

async function startApp() {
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
    tauriDriver = await startTauriDriver({
      nativeDriver: process.env.TAURI_NATIVE_DRIVER || undefined,
      log: (entry) => console.log(JSON.stringify(entry)),
    })
    driver = tauriDriver.driver
    await driver.newSession(resolve(appPath))
  }
  // 画面が出るまで（cmd-input は起動直後からある）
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
  if (process.platform !== 'win32') {
    for (const name of ['baton-desktop', 'tauri-driver', 'WebKitWebDriver']) {
      await run('pkill', ['-x', name], { timeoutMs: 10_000 })
    }
  } else {
    await run('taskkill', ['/IM', 'baton-desktop.exe', '/F'], { timeoutMs: 10_000 })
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
  await driver.js(`if (document.querySelector('[data-testid="settings-dialog"]')) { window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true } return false`)
  await driver.waitForElement('[data-testid="settings-dialog"]', { timeoutMs: 1_000 }).catch(() => undefined)
  await driver.js(`return document.querySelector('[data-testid="settings-dialog"]') === null`)
}

async function settingsText() {
  return driver.textContent('[data-testid="settings-dialog"]')
}

async function readVersion() {
  const text = (await settingsText()) || ''
  const match = /version:\s*([0-9][0-9.]*)/.exec(text)
  if (match === null) throw new Error(`設定に版が出ない: ${text.slice(0, 200)}`)
  return match[1]
}

function bannerPresent() {
  return driver.js(`return document.querySelector('[data-testid="update-banner"]') !== null`)
}

async function updateMessage() {
  return driver.js(
    `var el = document.querySelector('[data-testid="settings-update-message"]'); return el ? el.textContent : ''`,
  )
}

// ── 本体 ───────────────────────────────────────────────────────
async function main() {
  writeConfig()
  const before = readFileSync(resolve(appPath))
  const beforeSize = before.length

  server = await startServer(updatesDir)
  log(`serving ${resolve(updatesDir)} on ${endpoint}`)

  // 1. 改ざんされた版: 署名検証で止まり、banner が出ないこと
  phase = 'tampered'
  useManifest('latest.tampered.json')
  const tamperedOk = await step('1. 改ざんされた更新は適用されない', async () => {
    await startApp()
    const message = await waitFor(
      async () => {
        if (await bannerPresent()) return '__banner__'
        await openSettings()
        const text = await updateMessage()
        await closeSettings()
        return text && text.trim() !== '' ? text.trim() : undefined
      },
      { timeoutMs: 150_000, intervalMs: 3000 },
    )
    if (message === '__banner__') throw new Error('改ざんされたのに update-banner が出た（署名検証が効いていない）')
    if (message === undefined) throw new Error('更新の失敗理由が設定に出ない')
    if (!/失敗|署名|signature|検証|verify/i.test(message)) {
      throw new Error(`失敗理由が想定と違う: ${message}`)
    }
    await openSettings()
    await screenshot('settings-tampered')
    await closeSettings()
    return `banner なし / 設定の理由: ${message.slice(0, 120)}`
  })

  await stopApp()

  // 2. 正しい版: banner → 再起動 → 版が上がる
  phase = 'apply'
  useManifest('latest.good.json')
  const applyOk = await step(`2. update-banner → update-restart → v${targetVersion}`, async () => {
    await startApp()
    const banner = await driver.waitForElement('[data-testid="update-banner"]', { timeoutMs: 180_000 })
    if (banner === undefined) throw new Error('update-banner が出ない')
    const bannerText = await driver.textContent('[data-testid="update-banner"]')
    if (!bannerText.includes(targetVersion)) {
      throw new Error(`banner の版が違う: ${bannerText}`)
    }
    await screenshot('banner')

    await openSettings()
    await screenshot('settings-update')
    await closeSettings()

    const restart = await driver.waitForElement('[data-testid="update-restart"]', { timeoutMs: 20_000 })
    if (restart === undefined) throw new Error('update-restart が無い')
    await driver.click(restart)

    // 再起動（Windows は同じ引数で立ち上がり直す。Linux は tauri-driver の外に出る）
    await sleep(3000)
    await stopDriverOnly()
    await waitFor(
      async () => {
        try {
          await fetch(`http://127.0.0.1:9222/json/version`)
          return true
        } catch {
          return undefined
        }
      },
      { timeoutMs: 30_000, intervalMs: 1000 },
    ).catch(() => undefined)

    if (process.platform === 'win32') {
      // 新しいプロセスに繋ぎ直す。NSIS の更新は自前で立ち上げ直さないことがあるので、
      // ポートが戻らなければ同じ exe を起動し直す（インストール自体は終わっている）。
      let devtools = await waitDevtools(90_000)
      if (devtools === undefined) {
        log('再起動後の WebView2 が無い → インストール済みの exe を起動し直す')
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
      // AppImage はファイルが置き換わる。旧プロセスを落として新しい AppImage を起動し直す。
      await stopApp()
      const after = readFileSync(resolve(appPath))
      if (after.length === beforeSize && after.equals(before)) {
        throw new Error('AppImage が置き換わっていない（更新が適用されていない）')
      }
      await startApp()
    }

    await driver.waitForElement('[data-testid="cmd-input"]', { timeoutMs: 60_000 })
    await driver.waitForElement('[data-testid="update-banner"]', { timeoutMs: 5_000 }).catch(() => undefined)
    if (await bannerPresent()) throw new Error('更新後も banner が残っている')
    await openSettings()
    const got = await readVersion()
    await screenshot('settings-after')
    await closeSettings()
    if (got !== targetVersion) throw new Error(`再起動後の版が ${got}（期待 ${targetVersion}）`)
    return `版 ${got} / banner は消えた`
  })

  await stopApp()

  const pass = results.filter((r) => r.status === 'pass').length
  const fail = results.filter((r) => r.status === 'fail').length
  console.log('')
  for (const r of results) {
    console.log(`  ${r.name.padEnd(46)} ${r.status.toUpperCase()}  ${r.detail}`)
  }
  console.log(`update pass=${pass} fail=${fail} / platform=${process.platform} / tamperedOk=${tamperedOk} applyOk=${applyOk}`)
  const resultPath = process.env.UPDATE_RESULT || join(process.cwd(), 'update-result.json')
  writeFileSync(
    resultPath,
    `${JSON.stringify({ mode: 'update', platform: process.platform, version: targetVersion, pass, fail, results }, null, 2)}\n`,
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
