// v0.6.2 の見た目の崩れ（窓と描画領域・角丸）の証跡。
//
//   node window-shots.mjs --app <baton-desktop> --cli <baton> --out <dir> --work <dir> --tag normal
//   node window-shots.mjs ... --tag rows --rows 10
//   node window-shots.mjs ... --tag dpi  --dpi 2 --display :98 --screen 1920x1200
//
// 窓の実サイズ（WebDriver の window rect）と、WebView が描画している領域
// （inner / client / .baton-panel）を測って JSON に残し、スクショを撮る。

import { execFileSync, spawn } from "node:child_process"
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { setTimeout as sleep } from "node:timers/promises"

const { startTauriDriver } = await import(process.env.BATON_WEBDRIVER || "../../../../e2e/lib/webdriver.mjs")
const { startRelay } = await import(process.env.BATON_E2E_DIR ? `${process.env.BATON_E2E_DIR}/lib/relay.mjs` : "../../../../e2e/lib/relay.mjs")
const { startMockHost } = await import(process.env.BATON_E2E_DIR ? `${process.env.BATON_E2E_DIR}/lib/mock-host.mjs` : "../../../../e2e/lib/mock-host.mjs")
const { runCli } = await import(process.env.BATON_E2E_DIR ? `${process.env.BATON_E2E_DIR}/lib/proc.mjs` : "../../../../e2e/lib/proc.mjs")

const args = process.argv.slice(2)
const opt = (name, fallback) => {
  const i = args.indexOf(`--${name}`)
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback
}
const APP = opt("app")
const CLI = opt("cli")
const OUT = opt("out")
const WORK = opt("work")
const TAG = opt("tag", "normal")
const DISPLAY = opt("display", ":99")
const SCREEN = opt("screen", "1600x1000")
const DPI = opt("dpi", "")
const PREFIX = opt("prefix", "design-0.6.2-window")
const ROWS = Number(opt("rows", "0"))

// tauri-driver / WebKitWebDriver / アプリは process.env を継承するので、
// ここで DISPLAY と GDK_SCALE を確定させる（コマンドラインで env を渡さなくてよい）。
process.env.DISPLAY = DISPLAY
if (DPI !== "") process.env.GDK_SCALE = DPI
const env = { ...process.env }
const sh = (cmd, argv, opts = {}) =>
  execFileSync(cmd, argv, { env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], ...opts })

const INPUT = '[data-testid="cmd-input"]'

function startEnv() {
  for (const name of ["baton-desktop", "baton-deskt", "tauri-driver", "WebKitWebDriver"]) {
    try { sh("pkill", ["-x", name]) } catch {}
  }
  try { sh("pkill", ["-x", "Xvfb"]) } catch {}
  mkdirSync(join(process.env.HOME || "/root", ".config/openbox"), { recursive: true })
  try { sh("cp", ["/etc/xdg/openbox/rc.xml", join(process.env.HOME || "/root", ".config/openbox/rc.xml")]) } catch {}
  spawn("Xvfb", [DISPLAY, "-screen", "0", `${SCREEN}x24`], { env, stdio: "ignore", detached: true }).unref()
  sleep(1500).then(() => {
    spawn("openbox", [], { env, stdio: "ignore", detached: true }).unref()
  })
}

function writeConfig(dir, extra = {}) {
  rmSync(dir, { recursive: true, force: true })
  mkdirSync(dir, { recursive: true })
  writeFileSync(
    join(dir, "config.json"),
    `${JSON.stringify({ version: 1, identity: null, host: null, paired_at: null, theme: "dark", language: "ja", ...extra }, null, 2)}\n`,
  )
}

let driver
let started
let host
let relay
let work

async function openSession(configDir) {
  process.env.BATON_CONFIG_DIR = configDir
  process.env.WIN_DEV_CONFIG_DIR = configDir
  process.env.WIN_DEV_NO_AUTOHIDE = "1"
  started = await startTauriDriver({ port: 4692, log: () => {} })
  driver = started.driver
  await driver.newSession(APP)
  const input = await driver.waitForElement(INPUT, { timeoutMs: 90_000 })
  if (input === undefined) throw new Error("UI が描画されない")
  await driver.js('window.__TAURI_INTERNALS__.invoke("show_window"); return true')
  await sleep(2500)
}

async function closeSession() {
  try { await driver?.deleteSession() } catch {}
  try { started?.stop() } catch {}
  for (const name of ["baton-desktop", "baton-deskt"]) {
    try { sh("pkill", ["-x", name]) } catch {}
  }
  await sleep(500)
}

async function measure() {
  const dom = await driver.js(`return (() => {
    const panel = document.querySelector('.baton-panel')
    const rect = panel ? panel.getBoundingClientRect() : null
    return {
      dpr: window.devicePixelRatio,
      inner: [window.innerWidth, window.innerHeight],
      outer: [window.outerWidth, window.outerHeight],
      client: [document.documentElement.clientWidth, document.documentElement.clientHeight],
      panel: rect ? [Math.round(rect.width * 100) / 100, Math.round(rect.height * 100) / 100] : null,
      panelRadius: panel ? getComputedStyle(panel).borderTopLeftRadius : null,
      rows: document.querySelectorAll('[data-testid="cmd-row"]').length,
    }
  })()`)
  // WebDriver の window rect は「実際の窓」の大きさ（CSS px）。outer/inner と突き合わせる。
  let windowRect = null
  try {
    // WebDriver の /window/rect（e2e/lib/webdriver.mjs はまだ公開していないので直接叩く）。
    windowRect = await driver.request("GET", driver.path("/window/rect"))
  } catch (error) {
    windowRect = { error: String(error.message ?? error) }
  }
  const [cw, ch] = dom.client
  const [pw, ph] = dom.panel ?? [0, 0]
  return {
    ...dom,
    windowRect,
    gap: { width: Math.round((cw - pw) * 100) / 100, height: Math.round((ch - ph) * 100) / 100 },
  }
}

async function capture(tag) {
  const path = join(OUT, `${PREFIX}-${tag}.png`)
  try {
    await driver.screenshot(path)
  } catch (error) {
    const id = sh("xdotool", ["search", "--name", "Baton"]).trim().split("\n")[0]
    sh("import", ["-window", id, path])
  }
  console.log("shot", path)
  return path
}

async function main() {
  mkdirSync(OUT, { recursive: true })
  mkdirSync(WORK, { recursive: true })
  startEnv()
  relay = await startRelay({})
  host = await startMockHost({ relayUrl: relay.url })
  const pairing = host.newPairing()
  const configDir = join(WORK, "config")
  writeConfig(configDir)
  const paired = await runCli(CLI, ["pair", pairing.uri], { configDir })
  if (paired.code !== 0) throw new Error(`CLI pair failed: ${paired.stderr}`)
  writeConfig(configDir, JSON.parse(readFileSync(join(configDir, "config.json"), "utf8")))
  await openSession(configDir)

  const result = { tag: TAG, dpi: DPI || "1", screen: SCREEN }
  const input = await driver.waitForElement(INPUT, { timeoutMs: 20_000 })

  if (TAG === "rows" || ROWS > 0) {
    // 返信を積んで一覧を伸ばす（最大 560 で頭打ちになることを見る）。
    for (let i = 0; i < Math.max(ROWS, 6); i += 1) {
      host.postBotMessage(`見積もりの ${i + 1} 件目です。この行は一覧の高さを伸ばすためのものです。`)
    }
    await sleep(13_000)
  }

  if (TAG === "normal" || TAG === "dpi" || TAG === "after-normal" || TAG === "after-dpi") {
    // 行が少ない状態（補完候補が 1 件）にして、窓とパネルの差を見る。
    await driver.click(input)
    await driver.clear(input)
    await driver.type(input, "@秘")
    await sleep(1500)
  } else {
    await sleep(800)
  }

  result.before = await measure()
  result.screenshot = await capture(TAG)
  console.log(JSON.stringify(result))
  writeFileSync(join(OUT, `${PREFIX}-${TAG}.json`), `${JSON.stringify(result, null, 2)}\n`)

  await closeSession()
  await relay.close()
}

main().catch(async (error) => {
  console.error("failed:", error.message)
  await closeSession()
  process.exit(1)
})
