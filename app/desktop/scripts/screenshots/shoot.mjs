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
const PREFIX = opt('prefix', 'design-0.5.0')
const WORK = opt('work')
const HERE = new URL('.', import.meta.url).pathname

const CONFIG_DIR = join(process.env.HOME || '/root', '.config', 'win-dev')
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

async function capture(driver, tag) {
  const path = join(OUT, `${PREFIX}-${tag}.png`)
  // 初回描画直後はスクショが失敗することがあるので数回試す。
  for (let attempt = 0; attempt < 4; attempt += 1) {
    try {
      await driver.screenshot(path)
      console.log('shot', tag)
      return path
    } catch {
      await sleep(600)
    }
  }
  try {
    // 念のため X のウィンドウ取り込みにフォールバック。
    // --onlyvisible で見つからない場合は、名前で拾って map してから撮る。
    let id
    try {
      id = sh('xdotool', ['search', '--name', 'win-dev']).trim().split('\n').filter(Boolean)
        .map((candidate) => candidate.trim())
        .find((candidate) => sh('xdotool', ['getwindowname', candidate]).trim() === 'win-dev')
    } catch {}
    if (id === undefined) throw new Error('win-dev window not found')
    try { sh('xdotool', ['windowmap', id]) } catch {}
    try { sh('xdotool', ['windowraise', id]) } catch {}
    await sleep(800)
    sh('import', ['-window', id, path])
    console.log('shot', tag)
    return path
  } catch (error) {
    throw new Error(`screenshot failed: ${tag}: ${error.message}`)
  }
}

/* ---------- 1 状態ぶんの操作 ---------- */
const INPUT = '[data-testid="cmd-input"]'
const row = (kind, id) => `[data-testid="cmd-row"][data-kind="${kind}"]${id ? `[data-id="${id}"]` : ''}`

async function bodyText(driver) {
  return (await driver.bodyText()) || ''
}

async function waitText(driver, needle, timeoutMs = 20_000) {
  const text = await driver.waitForText(needle, { timeoutMs })
  if (text !== undefined) return text
  const tail = (await bodyText(driver)).slice(0, 300)
  throw new Error(`text not found: ${needle} / body: ${tail}`)
}

/**
 * 残骸を落とす。アプリ（single-instance が 2 本目を即終了させる）に加えて、
 * tauri-driver / WebKitWebDriver も落とす。前回の失敗で driver が残っていると、
 * 新しい tauri-driver が 4444 に bind できず、古い driver が応答して新規セッションが固まる。
 */
async function ensureNoInstance() {
  // 注意: Linux の comm は 15 文字で切られる。'win-dev-desktop' は 16 文字なので
  // `pkill -x win-dev-desktop` は一致しない（= この環境で最初に踏んだ罠）。
  // 15 文字に切った名前で完全一致させる。自分（bash/node）は巻き込まない。
  // リレーと模擬ホストはこのスクリプトが管理しているので、ここでは殺さない。
  const exacts = ['win-dev-deskt', 'tauri-driver', 'WebKitWebDriver']
  const patterns = []
  for (let i = 0; i < 40; i += 1) {
    for (const name of exacts) {
      try { sh('pkill', ['-x', name]) } catch {}
    }
    for (const pattern of patterns) {
      try { sh('pkill', ['-f', pattern]) } catch {}
    }
    let left = ''
    for (const name of exacts) {
      try { left += sh('pgrep', ['-x', name]).trim() } catch {}
    }
    for (const pattern of patterns) {
      try { left += sh('pgrep', ['-f', pattern]).trim() } catch {}
    }
    if (left === '') return
    await sleep(250)
  }
  throw new Error('前回のプロセスが終了しない')
}

/** セッションが中身のあるページを見ているかを出す（描画されない時の切り分け）。 */
async function diagnose(driver, label) {
  const info = await driver.js(`return {
    readyState: document.readyState,
    href: location.href,
    title: document.title,
    rootLength: (document.querySelector('#root') || {}).innerHTML ? document.querySelector('#root').innerHTML.length : -1,
    hasInput: document.querySelector('[data-testid="cmd-input"]') !== null,
    bodyTextLength: (document.body ? document.body.textContent : '').length,
  }`)
  console.log('[diagnose]', label, JSON.stringify(info))
  return info
}

/** 画面外だとクリックが失敗するので、必ず中央にスクロールしてから押す。 */
async function clickElement(driver, selector, options = {}) {
  const elementId = await driver.waitForElement(selector, options)
  await driver.js(
    'const el = document.querySelector(arguments[0]); if (el) el.scrollIntoView({ block: "center", inline: "center" }); return true',
    [selector],
  )
  await sleep(150)
  await driver.click(elementId)
}

async function setInput(driver, text) {
  const el = await driver.waitForElement(INPUT)
  await driver.clear(el)
  if (text) await driver.type(el, text)
}

async function runStates(driver, tag) {
  // 1 状態が失敗しても次へ進む（最後にまとめてどれが駄目だったか出す）。
  const failures = []
  const step = async (name, fn) => {
    try {
      await fn()
    } catch (error) {
      failures.push(`${name}: ${error.message}`)
      console.log(`[state-failed] ${name}: ${error.message}`)
    }
  }

  await step('wait-input', () => driver.waitForElement(INPUT, { timeoutMs: 30_000 }))

  await step('01-empty', async () => {
    await capture(driver, `${tag}-01-empty`)
  })

  await step('02-typing', async () => {
    await setInput(driver, 'check the tally for today')
    await sleep(400)
    const value = await driver.js(`return document.querySelector('${INPUT}').value`)
    if (value !== 'check the tally for today') throw new Error(`input value: ${value}`)
    await capture(driver, `${tag}-02-typing`)
  })

  await step('03-mention', async () => {
    await setInput(driver, '@')
    await driver.waitForElement(row('bot'), { timeoutMs: 15_000 })
    await capture(driver, `${tag}-03-mention`)
  })

  await step('04-status', async () => {
    await setInput(driver, 'status')
    await sleep(300)
    await clickElement(driver, row('action', 'status'), { timeoutMs: 15_000 })
    await waitText(driver, 'revision', 20_000)
    await sleep(600)
    await capture(driver, `${tag}-04-status`)
  })

  await step('05-waiting', async () => {
    await setInput(driver, 'show the agenda')
    await sleep(300)
    await clickElement(driver, row('action', 'send'), { timeoutMs: 15_000 })
    await waitText(driver, '処理中', 10_000)
    await capture(driver, `${tag}-05-waiting`)
  })

  await step('06-reply', async () => {
    const reply = await driver.waitForElement(row('reply'), { timeoutMs: 30_000 })
    await driver.click(reply)
    await driver.waitForElement('[data-testid="detail-back"]', { timeoutMs: 10_000 })
    await waitText(driver, '返信', 10_000)
    await sleep(500)
    await capture(driver, `${tag}-06-reply`)
    await clickElement(driver, '[data-testid="detail-back"]', { timeoutMs: 10_000 })
  })

  await step('07-cards', async () => {
    await driver.waitForElement(row('card', 'question-multi'), { timeoutMs: 20_000 })
    await sleep(500)
    await capture(driver, `${tag}-07-cards`)
  })

  await step('08-card-multi', async () => {
    await clickElement(driver, row('card', 'question-multi'), { timeoutMs: 15_000 })
    await driver.waitForElement('[data-testid="action-submit"]', { timeoutMs: 10_000 })
    await driver.waitForElement('[data-testid="card-option"]', { timeoutMs: 10_000 })
    await sleep(400)
    await capture(driver, `${tag}-08-card-multi`)
    await clickElement(driver, '[data-testid="detail-back"]', { timeoutMs: 10_000 })
  })

  await step('09-card-form', async () => {
    await clickElement(driver, row('card', 'view-form'), { timeoutMs: 15_000 })
    await driver.waitForElement('[data-testid="form-field-name"]', { timeoutMs: 10_000 })
    await sleep(400)
    await capture(driver, `${tag}-09-card-form`)
    await clickElement(driver, '[data-testid="detail-back"]', { timeoutMs: 10_000 })
  })

  await step('10-settings', async () => {
    await clickElement(driver, '[data-testid="settings-button"]', { timeoutMs: 10_000 })
    await driver.waitForElement('[data-testid="settings-dialog"]', { timeoutMs: 10_000 })
    await sleep(500)
    await capture(driver, `${tag}-10-settings`)
    await driver.js('window.__TAURI_INTERNALS__.invoke; return true')
  })

  if (failures.length > 0) {
    writeFileSync(join(OUT, `design-0.4.2-${tag}-failures.txt`), failures.join('\n') + '\n')
    console.log(`[states] ${tag}: ${failures.length} 件失敗`)
  } else {
    console.log(`[states] ${tag}: all ok`)
  }
  return failures
}

/* ---------- テーマごとの実行 ---------- */
async function openSession(tag) {
  await ensureNoInstance()
  const port = 4500 + Math.floor(Math.random() * 400)
  const started = await startTauriDriver({ port, log: () => {} })
  const driver = started.driver
  await driver.newSession(APP)
  // フロントの描画完了を待つ（readyState=interactive の時点ではまだ空）。
  const ready = await driver.waitForElement(INPUT, { timeoutMs: 60_000 })
  if (ready === undefined) throw new Error('UI が描画されない（cmd-input が現れない）')
  await sleep(3000) // React の初回描画とウィンドウ生成を待つ
  const info = await diagnose(driver, tag)
  if (info.readyState === 'loading') {
    await sleep(1200)
    await diagnose(driver, `${tag}-after-wait`)
  }
  // 窓は visible:false で作られる。同じプロセスに show_window を送って出す。
  // invoke は Promise を返す。execute/sync に Promise を返すと
  // "Could not parse script result" になるので、投げっぱなしにして true を返す。
  await driver.js('window.__TAURI_INTERNALS__.invoke("show_window"); return true')
  await sleep(800)
  return started
}

async function runTheme(theme) {
  const uri = await startHost()
  // アプリと CLI の両方が同じ既定ディレクトリを見る（env 依存を無くす）。
  const cfg = CONFIG_DIR
  rmSync(cfg, { recursive: true, force: true })
  mkdirSync(cfg, { recursive: true })
  writeFileSync(
    join(cfg, 'config.json'),
    JSON.stringify({
      version: 1, identity: null, host: null, paired_at: null, hotkey: 'Alt+Space',
      watch_bot: '総指揮', default_bot: '総指揮', autostart: false, accent: 'blue', theme,
    }),
  )
  // ホストがリレーに繋がる前に pair すると HOST_OFFLINE になるので、少し粘る。
  let paired = false
  let lastError
  for (let attempt = 0; attempt < 10 && !paired; attempt += 1) {
    try {
      sh(CLI, ['pair', uri], { env })
      paired = true
    } catch (error) {
      lastError = error
      await sleep(1000)
    }
  }
  if (!paired) throw lastError

  if (process.env.ONLY === 'pair') {
    console.log('[only] pair')
  } else {
  const driver = await openSession(theme)
  try {
    await runStates(driver.driver, theme)
  } finally {
    await driver.driver.deleteSession()
    await driver.stop()
    try { sh('pkill', ['-x', 'baton-desktop']) } catch {}
    await sleep(800)
  }
  }

  // 11: ペアリング画面（未ペアリングの設定で起動し直す）
  rmSync(cfg, { recursive: true, force: true })
  mkdirSync(cfg, { recursive: true })
  writeFileSync(
    join(cfg, 'config.json'),
    JSON.stringify({
      version: 1, identity: null, host: null, paired_at: null, hotkey: 'Alt+Space',
      watch_bot: '総指揮', default_bot: '総指揮', autostart: false, accent: 'blue', theme,
    }),
  )
  // ペアリングは host のコードが使い切りなので、QR の前に新しいコードを出す。
  const pairUri = await startHost()
  sh('qrencode', ['-o', join(WORK, 'pair.png'), '-s', '8', '-m', '4', '-l', 'M', pairUri])
  const xclip = spawn('xclip', ['-selection', 'clipboard', '-t', 'image/png', '-i', join(WORK, 'pair.png')], {
    env, stdio: 'ignore', detached: true,
  })
  xclip.unref()
  await sleep(800)
  process.env.WIN_DEV_NO_AUTOHIDE = '1'
  const pairDriver = await openSession(`${theme}-pair`)
  try {
    await pairDriver.driver.waitForElement(INPUT)
    await setInput(pairDriver.driver, 'pair')
    await sleep(300)
    await clickElement(pairDriver.driver, row('action', 'send'))
    await sleep(1500)
    const errors = await pairDriver.driver.js('return window.__winDevErrors || []')
    console.log('[pair-errors]', JSON.stringify(errors).slice(0, 2000))
    const after = await pairDriver.driver.js('return { text: (document.body||{}).textContent || "", root: (document.querySelector("#root")||{}).innerHTML ? document.querySelector("#root").innerHTML.length : -1 }')
    console.log('[pair-after]', JSON.stringify(after).slice(0, 600))
    await waitText(pairDriver.driver, 'paired:')
    await waitText(pairDriver.driver, 'host:')
    await sleep(1500)
    await capture(pairDriver.driver, `${theme}-11-pair`)
  } finally {
    await pairDriver.driver.deleteSession()
    await pairDriver.stop()
    try { sh('pkill', ['-x', 'win-dev-desktop']) } catch {}
    try { sh('pkill', ['-x', 'xclip']) } catch {}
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
