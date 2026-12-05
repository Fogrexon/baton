// 手動更新の 5 状態を WebDriver で作って撮る（Linux / Xvfb / tauri-driver）。
//
//   node update-shots.mjs --app <baton-desktop> --out <dir> --work <dir>
//
// <work> に latest.latest.json / latest.good.json / latest.bad.json と payload.bin を置く。
// localhost の HTTP サーバが payload.bin をわざと遅く流し、進捗バーを撮れるようにする。
// 署名は本物の鍵で作る（.sig は latest.*.json に入っている）。
import { execFileSync, spawn } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

const args = process.argv.slice(2)
const opt = (name, fallback) => {
  const i = args.indexOf(`--${name}`)
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback
}
const APP = opt('app')
const OUT = opt('out')
const WORK = opt('work')
const PREFIX = opt('prefix', 'design-0.5.1-update')
const HERE = new URL('.', import.meta.url).pathname

const env = { ...process.env, DISPLAY: process.env.DISPLAY || ':99' }
const sh = (cmd, argv, opts = {}) =>
  execFileSync(cmd, argv, { env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], ...opts })

const PORT = 8130
const ENDPOINT = `http://127.0.0.1:${PORT}/latest.json`
const CONFIG_DIR = join(WORK, 'config')
const APPIMAGE = join(WORK, 'Baton.AppImage')

// 起動するアプリに渡す試験用の設定（tauri-driver は process.env を継承する）。
process.env.BATON_CONFIG_DIR = CONFIG_DIR
process.env.BATON_E2E = '1'
process.env.BATON_UPDATE_ENDPOINT = ENDPOINT
process.env.APPIMAGE = APPIMAGE

const webdriver = process.env.BATON_WEBDRIVER || '../../../../e2e/lib/webdriver.mjs'
const { startTauriDriver } = await import(webdriver)

/* ---------------- 配信サーバ ---------------- */
let manifestFile = 'latest.latest.json'
const server = http.createServer(async (request, response) => {
  if (request.url === '/latest.json') {
    const body = readFileSync(join(WORK, manifestFile))
    response.writeHead(200, { 'content-type': 'application/json', 'content-length': body.length })
    response.end(body)
    return
  }
  if (request.url === '/payload') {
    const body = readFileSync(join(WORK, 'payload.bin'))
    response.writeHead(200, {
      'content-type': 'application/octet-stream',
      'content-length': body.length,
    })
    const step = 48 * 1024
    for (let offset = 0; offset < body.length; offset += step) {
      if (response.destroyed) return
      response.write(body.subarray(offset, offset + step))
      // 約 1.5 MB/s。進捗バーを撮れるだけの時間を稼ぐ。
      await sleep(30)
    }
    response.end()
    return
  }
  response.writeHead(404).end()
})

function startEnv() {
  for (const name of ['baton-desktop', 'baton-deskt', 'tauri-driver', 'WebKitWebDriver']) {
    try { sh('pkill', ['-x', name]) } catch {}
  }
  try { sh('pkill', ['-x', 'Xvfb']) } catch {}
  mkdirSync(join(process.env.HOME || '/root', '.config/openbox'), { recursive: true })
  try { sh('cp', ['/etc/xdg/openbox/rc.xml', join(process.env.HOME || '/root', '.config/openbox/rc.xml')]) } catch {}
  spawn('Xvfb', [':99', '-screen', '0', '1600x1000x24'], { env, stdio: 'ignore', detached: true }).unref()
  sleep(1500).then(() => {
    spawn('openbox', [], { env: { ...env, DISPLAY: ':99' }, stdio: 'ignore', detached: true }).unref()
  })
}

function writeConfig() {
  rmSync(CONFIG_DIR, { recursive: true, force: true })
  mkdirSync(CONFIG_DIR, { recursive: true })
  writeFileSync(
    join(CONFIG_DIR, 'config.json'),
    `${JSON.stringify(
      {
        // 設定ファイルは snake_case（アプリの Config は rename_all を付けていない）。
        version: 1,
        identity: null,
        host: null,
        paired_at: null,
        theme: 'dark',
        // 自動で確認しない（撮る状態をこちらで決める）。
        update_check: false,
        update_apply: true,
      },
      null,
      2,
    )}\n`,
  )
}

let driver
let started

async function openSession() {
  started = await startTauriDriver({
    port: 4670,
    log: (entry) => {
      if (entry && entry.level === 'error') console.log('[tauri-driver]', entry.message)
    },
  })
  driver = started.driver
  await driver.newSession(APP)
  const input = await driver.waitForElement('[data-testid="cmd-input"]', { timeoutMs: 90_000 })
  if (input === undefined) throw new Error('UI が描画されない（cmd-input が出ない）')
  await driver.js('window.__TAURI_INTERNALS__.invoke("show_window"); return true')
  await sleep(2500)
  return driver
}

async function closeSession() {
  try { await driver?.deleteSession() } catch {}
  try { started?.close() } catch {}
}

function capture(tag) {
  const path = join(OUT, `${PREFIX}-${tag}.png`)
  return driver.screenshot(path).then(() => {
    console.log('shot', tag)
    return path
  })
}

function row(kind, id) {
  return `[data-testid="cmd-row"][data-kind="${kind}"]${id ? `[data-id="${id}"]` : ''}`
}

async function click(selector, timeoutMs = 20_000) {
  const element = await driver.waitForElement(selector, { timeoutMs })
  if (element === undefined) throw new Error(`要素が無い: ${selector}`)
  await driver.js(
    'const el = document.querySelector(arguments[0]); if (el) el.scrollIntoView({ block: "center" }); return true',
    [selector],
  )
  await sleep(150)
  await driver.click(element)
}

async function waitFor(predicate, { timeoutMs = 60_000, intervalMs = 300, label = 'condition' } = {}) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    const value = await predicate()
    if (value) return value
    await sleep(intervalMs)
  }
  throw new Error(`時間切れ: ${label}`)
}

const text = async (selector) => {
  const found = await driver.js(
    'const el = document.querySelector(arguments[0]); return el ? el.textContent : ""',
    [selector],
  )
  return typeof found === 'string' ? found.trim() : ''
}

async function updateState(label) {
  try {
    const raw = await driver.jsAsync(
      'const done = arguments[arguments.length - 1]; window.__TAURI_INTERNALS__.invoke("update_status").then((s) => done(JSON.stringify(s))).catch((e) => done("ERR " + e));',
      [],
    )
    console.log(`[state] ${label}: ${raw}`)
    return raw
  } catch (error) {
    console.log(`[state] ${label}: 取得できず ${error.message}`)
    return undefined
  }
}

async function openSettings() {
  await click('[data-testid="settings-button"]')
  await driver.waitForElement('[data-testid="settings-dialog"]', { timeoutMs: 20_000 })
  await sleep(400)
}

async function closeSettings() {
  await driver.js(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true`)
  await waitFor(async () => (await driver.js(`return document.querySelector('[data-testid="settings-dialog"]') === null`)), {
    label: '閉じる',
    timeoutMs: 10_000,
  })
}

async function scrollToUpdatePanel() {
  await driver.js(
    `const el = document.querySelector('[data-testid="update-status"]'); if (el) el.scrollIntoView({ block: 'center' }); return true`,
  )
  await sleep(400)
}

async function checkForUpdate() {
  await click('[data-testid="settings-update-check"]')
}

async function main() {
  mkdirSync(OUT, { recursive: true })
  startEnv()
  await sleep(2000)
  writeConfig()
  copyFileSync(APP, APPIMAGE)
  sh('chmod', ['+x', APPIMAGE])
  await new Promise((resolve) => server.listen(PORT, '127.0.0.1', resolve))
  console.log(`serving ${WORK} on ${ENDPOINT}`)

  const results = []
  const step = async (name, fn) => {
    try {
      const detail = await fn()
      results.push({ name, status: 'pass', detail: detail ?? '' })
      console.log(`PASS ${name} ${detail ?? ''}`)
    } catch (error) {
      results.push({ name, status: 'fail', detail: error.message })
      console.log(`FAIL ${name}: ${error.message}`)
    }
  }

  await openSession()
  await updateState('startup')
  await openSettings()
  await updateState('settings-open')

  await step('latest', async () => {
    manifestFile = 'latest.latest.json'
    await checkForUpdate()
    await sleep(1500)
    await updateState('after-check-latest')
    await waitFor(async () => (await text('[data-testid="update-status"]')).includes('最新です'), {
      label: '最新です',
    })
    await scrollToUpdatePanel()
    await capture('latest')
    return text('[data-testid="update-status"]')
  })

  await step('available', async () => {
    manifestFile = 'latest.good.json'
    await checkForUpdate()
    await sleep(1500)
    await updateState('after-check-good')
    await waitFor(async () => (await text('[data-testid="update-status"]')).includes('0.5.99'), {
      label: 'v0.5.99 があります',
      timeoutMs: 30_000,
    })
    await driver.waitForElement('[data-testid="update-notes"]', { timeoutMs: 10_000 })
    await scrollToUpdatePanel()
    await capture('available')
    return text('[data-testid="update-status"]')
  })

  await step('downloading', async () => {
    await click('[data-testid="update-download"]')
    await driver.waitForElement('[data-testid="update-progress"]', { timeoutMs: 30_000 })
    await waitFor(
      async () => {
        const progress = await text('[data-testid="update-progress"]')
        const percent = Number((/(\d+)%/.exec(progress) || [0, 0])[1])
        if (percent >= 15 && percent < 90) {
          await scrollToUpdatePanel()
          await capture('downloading')
          return progress
        }
        return undefined
      },
      { label: '進捗 15% 以上', intervalMs: 250, timeoutMs: 60_000 },
    )
  })

  await step('ready', async () => {
    await waitFor(
      async () => (await driver.js(`return document.querySelector('[data-testid="update-restart"]') !== null`)),
      { label: 'update-restart', timeoutMs: 120_000, intervalMs: 500 },
    )
    await scrollToUpdatePanel()
    await capture('ready')
    return text('[data-testid="update-status"]')
  })

  await step('banner', async () => {
    await closeSettings()
    await driver.waitForElement('[data-testid="update-banner"]', { timeoutMs: 20_000 })
    await sleep(500)
    await capture('banner')
  })

  await step('error', async () => {
    manifestFile = 'latest.bad.json'
    await openSettings()
    await scrollToUpdatePanel()
    await checkForUpdate()
    await waitFor(async () => (await text('[data-testid="update-status"]')).includes('0.5.98'), {
      label: 'v0.5.98 があります',
      timeoutMs: 30_000,
    })
    await click('[data-testid="update-download"]')
    await waitFor(async () => (await text('[data-testid="update-status"]')).includes('署名'), {
      label: '署名の検証に失敗',
      timeoutMs: 90_000,
    })
    await scrollToUpdatePanel()
    await capture('error')
    return text('[data-testid="update-status"]')
  })

  // tauri-driver が握っているアプリの stderr（診断用）。
  console.log(`[driver-stderr] ${(started.output?.stderr || '').split('\n').slice(-6).join(' | ')}`)
  await closeSession()
  server.close()
  writeFileSync(join(OUT, `${PREFIX}-results.json`), `${JSON.stringify(results, null, 2)}\n`)
  const failed = results.filter((item) => item.status === 'fail')
  console.log(failed.length === 0 ? 'all ok' : `${failed.length} failed`)
  process.exit(failed.length === 0 ? 0 : 1)
}

main().catch((error) => {
  console.error(error)
  process.exit(1)
})
