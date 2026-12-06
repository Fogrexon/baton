// 3 言語（ja / en / zh）で主要画面を撮る。Xvfb + tauri-driver。
//
//   node i18n-shots.mjs --app <baton-desktop> --cli <baton> --out <dir> --work <dir>
//
// 撮る状態: startup / settings / pairing（失敗の案内）/ update（新着あり）/ error（署名の検証に失敗）
// 言語は設定ファイルの `language` で切り替える（UI は navigator.language より設定を優先）。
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
const CLI = opt('cli')
const OUT = opt('out')
const WORK = opt('work')
const PREFIX = opt('prefix', 'design-0.6.0')
const LANGS = opt('langs', 'ja,en,zh').split(',')

const env = { ...process.env, DISPLAY: process.env.DISPLAY || ':99' }
const sh = (cmd, argv, opts = {}) =>
  execFileSync(cmd, argv, { env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], ...opts })

const E2E = process.env.BATON_E2E_DIR || '../../../../e2e'
const { startTauriDriver } = await import(process.env.BATON_WEBDRIVER || `${E2E}/lib/webdriver.mjs`)
const { startRelay } = await import(`${E2E}/lib/relay.mjs`)
const { startMockHost } = await import(`${E2E}/lib/mock-host.mjs`)
const { runCli } = await import(`${E2E}/lib/proc.mjs`)
// ws は e2e 側の node_modules にしかない（アプリ側には依存を足さない）。
const { WebSocketServer } = await import(
  process.env.BATON_WS || `${E2E}/node_modules/ws/wrapper.mjs`
)

const PORT = 8140
const ENDPOINT = `http://127.0.0.1:${PORT}/latest.json`

const NOTES = {
  ja: '## Baton v0.6.99（試験用）\n\n- 3 言語（日本語・英語・簡体字）に対応\n- 言語は設定からいつでも切り替え\n- 更新の確認とダウンロードも言語に追従\n',
  en: '## Baton v0.6.99 (test build)\n\n- Japanese, English and Simplified Chinese\n- Switch the language any time in Settings\n- Update checks and downloads follow the language\n',
  zh: '## Baton v0.6.99（测试版）\n\n- 支持日语、英语和简体中文\n- 可随时在设置中切换语言\n- 更新检查和下载也会跟随语言\n',
}

let manifest = 'latest.latest.json'

// 接続だけ受けて何も返さない中継。pair の 10 秒タイムアウトを再現する。
const HOLE_PORT = 8150
const hole = new WebSocketServer({ host: '127.0.0.1', port: HOLE_PORT, path: '/hole/v1/link' })
hole.on('connection', () => {})
// 生成した時点で listen が始まるので、待ち合わせはここで作っておく。
const holeReady = new Promise((resolve) => hole.once('listening', resolve))

function holeUri(uri) {
  const parsed = new URL(uri.replace('dsbot://', 'http://'))
  parsed.searchParams.set('server', `ws://127.0.0.1:${HOLE_PORT}/hole/v1/link`)
  return `dsbot://${parsed.host}${parsed.search}`
}
const server = http.createServer((request, response) => {
  if (request.url === '/latest.json') {
    const body = readFileSync(join(WORK, manifest))
    response.writeHead(200, { 'content-type': 'application/json', 'content-length': body.length })
    response.end(body)
    return
  }
  if (request.url === '/payload') {
    const body = Buffer.alloc(64 * 1024, 7)
    response.writeHead(200, { 'content-type': 'application/octet-stream', 'content-length': body.length })
    response.end(body)
    return
  }
  response.writeHead(404).end()
})

function writeManifests() {
  for (const lang of ['ja', 'en', 'zh']) {
    const good = {
      version: '0.6.99',
      notes: NOTES[lang],
      pub_date: '2026-12-06T00:00:00Z',
      platforms: {
        'linux-x86_64': { url: `http://127.0.0.1:${PORT}/payload`, signature: 'invalid-signature' },
        'linux-x86_64-appimage': {
          url: `http://127.0.0.1:${PORT}/payload`,
          signature: 'invalid-signature',
        },
      },
    }
    writeFileSync(join(WORK, `latest.good.${lang}.json`), `${JSON.stringify(good, null, 2)}\n`)
    const bad = { ...good, version: '0.6.98' }
    writeFileSync(join(WORK, `latest.bad.${lang}.json`), `${JSON.stringify(bad, null, 2)}\n`)
  }
  writeFileSync(
    join(WORK, 'latest.latest.json'),
    `${JSON.stringify(
      {
        version: '0.6.0',
        notes: '',
        pub_date: '2026-12-06T00:00:00Z',
        platforms: {
          'linux-x86_64': { url: `http://127.0.0.1:${PORT}/payload`, signature: 'invalid-signature' },
        },
      },
      null,
      2,
    )}\n`,
  )
}

function configDir(lang) {
  return join(WORK, `config-${lang}`)
}

function writeConfig(lang) {
  const dir = configDir(lang)
  rmSync(dir, { recursive: true, force: true })
  mkdirSync(dir, { recursive: true })
  writeFileSync(
    join(dir, 'config.json'),
    `${JSON.stringify(
      {
        version: 1,
        identity: null,
        host: null,
        paired_at: null,
        theme: 'dark',
        language: lang,
        update_check: false,
        update_apply: true,
      },
      null,
      2,
    )}\n`,
  )
}

function startEnv() {
  for (const name of ['baton-desktop', 'baton-deskt', 'tauri-driver', 'WebKitWebDriver']) {
    try { sh('pkill', ['-x', name]) } catch {}
  }
  try { sh('pkill', ['-x', 'Xvfb']) } catch {}
  mkdirSync(join(process.env.HOME || '/root', '.config/openbox'), { recursive: true })
  try {
    sh('cp', [
      '/etc/xdg/openbox/rc.xml',
      join(process.env.HOME || '/root', '.config/openbox/rc.xml'),
    ])
  } catch {}
  spawn('Xvfb', [':99', '-screen', '0', '1600x1000x24'], { env, stdio: 'ignore', detached: true }).unref()
  sleep(1500).then(() => {
    spawn('openbox', [], { env: { ...env, DISPLAY: ':99' }, stdio: 'ignore', detached: true }).unref()
  })
}

let driver
let started

async function openSession(lang, pairing) {
  await sleep(1500)
  // 更新の配信元を localhost に差し替える（BATON_E2E=1 と対）。
  process.env.BATON_E2E = '1'
  process.env.BATON_UPDATE_ENDPOINT = ENDPOINT
  process.env.APPIMAGE = join(WORK, 'Baton.AppImage')
  process.env.BATON_CONFIG_DIR = configDir(lang)
  started = await startTauriDriver({ port: 4680, log: () => {} })
  driver = started.driver
  await driver.newSession(APP)
  const input = await driver.waitForElement('[data-testid="cmd-input"]', { timeoutMs: 90_000 })
  if (input === undefined) throw new Error(`${lang}: UI が描画されない`)
  await driver.js('window.__TAURI_INTERNALS__.invoke("show_window"); return true')
  await sleep(2500)
  // 設定画面の準備に使う URI（コードは CLI で先に使っておく＝GUI では期限切れ扱いになる）。
  if (pairing !== undefined) {
    const paired = await runCli(CLI, ['pair', pairing.uri], { configDir: configDir(lang) })
    if (paired.code !== 0) console.log(`[${lang}] CLI pair failed: ${paired.stderr.slice(0, 200)}`)
  }
  return driver
}

async function closeSession() {
  try { await driver?.deleteSession() } catch {}
  try { started?.stop() } catch {}
  for (const name of ['baton-desktop', 'baton-deskt']) {
    try { sh('pkill', ['-x', name]) } catch {}
  }
  await sleep(800)
}

function capture(tag) {
  const path = join(OUT, `${PREFIX}-${tag}.png`)
  return driver.screenshot(path).then(() => {
    console.log('shot', tag)
    return path
  })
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

const text = async (selector) =>
  (await driver.js(
    'const el = document.querySelector(arguments[0]); return el ? el.textContent : ""',
    [selector],
  )) || ''

async function openSettings() {
  await click('[data-testid="settings-button"]')
  await driver.waitForElement('[data-testid="settings-dialog"]', { timeoutMs: 20_000 })
  await sleep(400)
}

async function closeSettings() {
  await driver.js('window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })); return true')
  await waitFor(
    async () => driver.js('return document.querySelector(\'[data-testid="settings-dialog"]\') === null'),
    { label: '閉じる', timeoutMs: 10_000 },
  )
}

async function main() {
  mkdirSync(OUT, { recursive: true })
  mkdirSync(WORK, { recursive: true })
  startEnv()
  writeManifests()
  copyFileSync(APP, join(WORK, 'Baton.AppImage'))
  try { sh('chmod', ['+x', join(WORK, 'Baton.AppImage')]) } catch {}
  await new Promise((resolve) => server.listen(PORT, '127.0.0.1', resolve))
  await holeReady

  const relay = await startRelay({})
  const host = await startMockHost({ relayUrl: relay.url })

  const results = []
  for (const lang of LANGS) {
    console.log(`── ${lang} ──`)
    writeConfig(lang)
    manifest = 'latest.latest.json'
    const pairing = host.newPairing()
    const step = async (name, fn) => {
      try {
        const detail = await fn()
        results.push({ lang, name, status: 'pass', detail: detail ?? '' })
        console.log(`PASS ${lang}/${name}`)
      } catch (error) {
        const body = await driver
          .js('return document.body ? document.body.innerText.slice(0, 400) : ""')
          .catch(() => '')
        results.push({ lang, name, status: 'fail', detail: `${error.message} / body: ${body}` })
        console.log(`FAIL ${lang}/${name}: ${error.message}`)
        console.log(`    body: ${String(body).replace(/\n/g, ' | ').slice(0, 300)}`)
      }
    }

    await openSession(lang, pairing)

    await step('startup', async () => {
      await sleep(1200)
      await capture(`${lang}-startup`)
    })

    await step('settings', async () => {
      await openSettings()
      await driver.js(
        'const el = document.querySelector(\'[data-testid="settings-language"]\'); if (el) el.scrollIntoView({ block: "center" }); return true',
      )
      await sleep(500)
      await capture(`${lang}-settings`)
      await closeSettings()
    })

    await step('pairing', async () => {
      // 使用済みコードで pair → 10 秒で案内（pairing-hint）が出る。
      // UI の pair 経路（入力欄に `pair <uri>` して Enter）で始める。
      // そうしないと pairingRef が立たず、失敗の案内が出ない。
      const input = await driver.waitForElement('[data-testid="cmd-input"]', { timeoutMs: 20_000 })
      await driver.clear(input)
      await driver.type(input, `pair ${holeUri(pairing.uri)}`)
      await sleep(200)
      await driver.keys(input, ['\uE007'])
      await waitFor(
        async () => driver.js('return document.querySelector(\'[data-testid="pairing-hint"]\') !== null'),
        { label: 'pairing-hint', timeoutMs: 40_000 },
      )
      // 失敗のトーストが案内の上に重なるので、消えるまで待ってから撮る。
      await sleep(5500)
      await capture(`${lang}-pairing`)
      await sleep(1000)
    })

    await step('update', async () => {
      await openSettings()
      manifest = `latest.good.${lang}.json`
      await click('[data-testid="settings-update-check"]')
      await waitFor(async () => (await text('[data-testid="update-status"]')).includes('0.6.99'), {
        label: 'v0.6.99 があります',
        timeoutMs: 30_000,
      })
      await driver.js(
        'const el = document.querySelector(\'[data-testid="update-status"]\'); if (el) el.scrollIntoView({ block: "center" }); return true',
      )
      await sleep(500)
      await capture(`${lang}-update`)
    })

    await step('error', async () => {
      manifest = `latest.bad.${lang}.json`
      await click('[data-testid="settings-update-check"]')
      await waitFor(async () => (await text('[data-testid="update-status"]')).includes('0.6.98'), {
        label: 'v0.6.98 があります',
        timeoutMs: 30_000,
      })
      await click('[data-testid="update-download"]')
      await waitFor(
        async () => {
          const status = await text('[data-testid="update-status"]')
          return /失敗|failed|失败/.test(status) ? status : undefined
        },
        { label: '署名の検証に失敗', timeoutMs: 60_000 },
      )
      await driver.js(
        'const el = document.querySelector(\'[data-testid="update-status"]\'); if (el) el.scrollIntoView({ block: "center" }); return true',
      )
      await sleep(400)
      await capture(`${lang}-error`)
    })

    await closeSession()
  }

  server.close()
  hole.close()
  writeFileSync(join(OUT, `${PREFIX}-results.json`), `${JSON.stringify(results, null, 2)}\n`)
  const failed = results.filter((item) => item.status === 'fail')
  console.log(failed.length === 0 ? 'all ok' : `${failed.length} failed`)
  process.exit(failed.length === 0 ? 0 : 1)
}

main().catch((error) => {
  console.error(error)
  process.exit(1)
})
