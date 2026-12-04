// WebDriver で win-dev-desktop を操作し、11 状態を撮る。
// tauri-driver + WebKitWebDriver（Linux）。座標やキー合成は使わず、
// data-testid で要素を取ってクリック/入力し、DOM で状態を確認してから撮る。
//
// 使い方: node shoot.mjs --themes dark light --app <bin> --cli <bin> --out <dir> --work <dir>
import { execFileSync, spawn } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

const { startTauriDriver } = await import('../../../../e2e/lib/webdriver.mjs')

const args = process.argv.slice(2)
const opt = (name, fallback) => {
  const i = args.indexOf(`--${name}`)
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback
}
const themes = []
for (let i = 0; i < args.length; i += 1) {
  if (args[i] === '--themes') {
    i += 1
    while (i < args.length && !args[i].startsWith('--')) themes.push(args[i++])
    i -= 1
  }
}
const APP = opt('app')
const CLI = opt('cli')
const OUT = opt('out')
const WORK = opt('work')
const HERE = new URL('.', import.meta.url).pathname

const env = { ...process.env, DISPLAY: process.env.DISPLAY || ':99' }
const sh = (cmd, argv, opts = {}) =>
  execFileSync(cmd, argv, { env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], ...opts })

/* ---------- 環境（Xvfb / openbox / dunst / relay / mock host）---------- */
function startEnv() {
  try { sh('pkill', ['-x', 'win-dev-desktop']) } catch {}
  try { sh('pkill', ['-x', 'Xvfb']) } catch {}
  mkdirSync(join(process.env.HOME, '.config/openbox'), { recursive: true })
  try { sh('cp', ['/etc/xdg/openbox/rc.xml', join(process.env.HOME, '.config/openbox/rc.xml')]) } catch {}
  spawn('Xvfb', [':99', '-screen', '0', '1600x1000x24'], { env, stdio: 'ignore', detached: true }).unref()
  sleep(1200).then(() => {
    spawn('openbox', [], { env, stdio: 'ignore', detached: true }).unref()
    spawn('dunst', [], { env, stdio: 'ignore', detached: true }).unref()
  })
  sleep(2500)
  spawn('node', [join(WORK, 'relay.mjs')], { env: { ...env, RELAY_SECRET: 'testrelay' }, stdio: 'ignore', detached: true }).unref()
  sleep(1200)
}

let host
async function startHost() {
  if (host) { try { process.kill(-host.pid) } catch {} }
  try { sh('pkill', ['-f', join(WORK, 'mock-host.mjs')]) } catch {}
  rmSync(join(WORK, 'pairing.txt'), { force: true })
  host = spawn('node', [join(WORK, 'mock-host.mjs')], {
    env: { ...env, PAIRING_FILE: join(WORK, 'pairing.txt'), RELAY_URL: 'ws://127.0.0.1:8101/testrelay/v1/link' },
    stdio: ['ignore', 'pipe', 'pipe'],
    detached: true,
  })
  host.unref()
  const log = []
  host.stdout.on('data', (d) => log.push(d.toString()))
  host.stderr.on('data', (d) => log.push(d.toString()))
  setTimeout(() => writeFileSync(join(WORK, 'host.log'), log.join('')), 60_000)
  for (let i = 0; i < 60; i += 1) {
    if (existsSync(join(WORK, 'pairing.txt'))) {
      const text = readFileSync(join(WORK, 'pairing.txt'), 'utf8').trim()
      if (text) return text
    }
    await sleep(250)
  }
  return undefined
}

async function windowId() {
  for (let i = 0; i < 30; i += 1) {
    try {
      const out = sh('xdotool', ['search', '--onlyvisible', '--name', '^win-dev$']).trim()
      if (out) return out.split('\n')[0]
    } catch {}
    await sleep(300)
  }
  throw new Error('win-dev window not found')
}

async function capture(tag) {
  const path = join(OUT, `design-0.4.2-${tag}.png`)
  sh('import', ['-window', await windowId(), path])
  console.log('shot', tag)
  return path
}

/* ---------- 1 状態ぶんの操作 ---------- */
const INPUT = '[data-testid="cmd-input"]'
const row = (kind, id) => `[data-testid="cmd-row"][data-kind="${kind}"]${id ? `[data-id="${id}"]` : ''}`

async function bodyText(driver) {
  return await driver.js('return document.body ? document.body.innerText : ""')
}

async function waitText(driver, needle, timeoutMs = 20_000) {
  const started = Date.now()
  while (Date.now() - started < timeoutMs) {
    const text = await bodyText(driver)
    if (text.includes(needle)) return text
    await sleep(300)
  }
  const tail = (await bodyText(driver)).slice(0, 300)
  throw new Error(`text not found: ${needle} / body: ${tail}`)
}

async function setInput(driver, text) {
  const el = await driver.waitForElement(INPUT)
  await driver.clear(el)
  if (text) await driver.type(el, text)
}

async function runStates(driver, tag) {
  await driver.waitForElement(INPUT)
  await capture(`${tag}-01-empty`)

  await setInput(driver, 'check the tally for today')
  await sleep(400)
  const value = await driver.js(`return document.querySelector('${INPUT}').value`)
  if (value !== 'check the tally for today') throw new Error(`input value: ${value}`)
  await capture(`${tag}-02-typing`)

  await setInput(driver, '@')
  await driver.waitForElement(row('bot'))
  await capture(`${tag}-03-mention`)

  await setInput(driver, 'status')
  await sleep(300)
  await driver.click(await driver.waitForElement(row('action', 'status')))
  await waitText(driver, 'revision')
  await sleep(600)
  await capture(`${tag}-04-status`)

  await setInput(driver, 'show the agenda')
  await sleep(300)
  await driver.click(await driver.waitForElement(row('action', 'send')))
  await waitText(driver, '処理中', 8000)
  await capture(`${tag}-05-waiting`)

  const reply = await driver.waitForElement(row('reply'), { timeoutMs: 30_000 })
  await driver.click(reply)
  await driver.waitForElement('[data-testid="detail-back"]')
  await waitText(driver, '返信')
  await sleep(500)
  await capture(`${tag}-06-reply`)

  await driver.click(await driver.waitForElement('[data-testid="detail-back"]'))
  await driver.waitForElement(row('card', 'question-multi'))
  await sleep(500)
  await capture(`${tag}-07-cards`)

  await driver.click(await driver.waitForElement(row('card', 'question-multi')))
  await driver.waitForElement('[data-testid="action-submit"]')
  await driver.waitForElement('[data-testid="card-option"]')
  await sleep(400)
  await capture(`${tag}-08-card-multi`)

  await driver.click(await driver.waitForElement('[data-testid="detail-back"]'))
  await driver.click(await driver.waitForElement(row('card', 'view-form')))
  await driver.waitForElement('[data-testid="form-field-name"]')
  await sleep(400)
  await capture(`${tag}-09-card-form`)

  await driver.click(await driver.waitForElement('[data-testid="detail-back"]'))
  await driver.click(await driver.waitForElement('[data-testid="settings-button"]'))
  await driver.waitForElement('[data-testid="settings-dialog"]')
  await sleep(500)
  await capture(`${tag}-10-settings`)
}

/* ---------- テーマごとの実行 ---------- */
async function runTheme(theme) {
  const uri = await startHost()
  const cfg = join(WORK, `cfg-${theme}`)
  rmSync(cfg, { recursive: true, force: true })
  mkdirSync(cfg, { recursive: true })
  writeFileSync(
    join(cfg, 'config.json'),
    JSON.stringify({
      version: 1, identity: null, host: null, paired_at: null, hotkey: 'Alt+Space',
      watch_bot: '総指揮', autostart: false, accent: 'blue', theme,
    }),
  )
  sh(CLI, ['pair', uri], { env: { ...env, WIN_DEV_CONFIG_DIR: cfg } })

  // 11: ペアリング画面（空の設定 + クリップボードの QR）
  const pairCfg = join(WORK, `cfg-${theme}-pair`)
  rmSync(pairCfg, { recursive: true, force: true })
  mkdirSync(pairCfg, { recursive: true })
  writeFileSync(
    join(pairCfg, 'config.json'),
    JSON.stringify({
      version: 1, identity: null, host: null, paired_at: null, hotkey: 'Alt+Space',
      watch_bot: '総指揮', autostart: false, accent: 'blue', theme,
    }),
  )
  sh('qrencode', ['-o', join(WORK, 'pair.png'), '-s', '8', '-m', '4', '-l', 'M', uri])
  const xclip = spawn('xclip', ['-selection', 'clipboard', '-t', 'image/png', '-i', join(WORK, 'pair.png')], {
    env, stdio: 'ignore', detached: true,
  })
  xclip.unref()
  await sleep(800)

  process.env.WIN_DEV_CONFIG_DIR = pairCfg
  process.env.WIN_DEV_NO_AUTOHIDE = '1'
  const pairDriver = await startTauriDriver({ port: 4444, log: () => {} })
  try {
    await pairDriver.driver.newSession(APP, { args: ['--show'] })
    await pairDriver.driver.waitForElement(INPUT)
    await setInput(pairDriver.driver, 'pair')
    await sleep(300)
    await pairDriver.driver.click(await pairDriver.driver.waitForElement(row('action', 'send')))
    await waitText(pairDriver.driver, 'paired')
    await sleep(1500)
    await capture(`${theme}-11-pair`)
  } finally {
    await pairDriver.driver.deleteSession()
    await pairDriver.stop()
    try { sh('pkill', ['-x', 'win-dev-desktop']) } catch {}
    try { sh('pkill', ['-x', 'xclip']) } catch {}
    await sleep(800)
  }

  process.env.WIN_DEV_CONFIG_DIR = cfg
  const driver = await startTauriDriver({ port: 4444, log: () => {} })
  try {
    await driver.driver.newSession(APP, { args: ['--show'] })
    await runStates(driver.driver, theme)
  } finally {
    await driver.driver.deleteSession()
    await driver.stop()
    try { sh('pkill', ['-x', 'win-dev-desktop']) } catch {}
    await sleep(800)
  }
}

/* ---------- main ---------- */
mkdirSync(WORK, { recursive: true })
copyFileSync(join(HERE, 'mock-host.mjs'), join(WORK, 'mock-host.mjs'))
copyFileSync(join(HERE, 'relay.mjs'), join(WORK, 'relay.mjs'))
const LINK = process.env.DS_BOT_LINK || join(process.env.HOME, '.dsh/profiles/web/node_modules/ds-bot/link.js')
copyFileSync(LINK, join(WORK, 'link.js'))
if (!existsSync(join(WORK, 'node_modules/ws'))) {
  sh('npm', ['init', '-y'], { cwd: WORK })
  sh('npm', ['i', 'ws'], { cwd: WORK })
}

startEnv()
for (const theme of themes) {
  console.log('===', theme, '===')
  await runTheme(theme)
}
try { process.kill(-host.pid) } catch {}
try { sh('pkill', ['-x', 'Xvfb']) } catch {}
console.log('done')
