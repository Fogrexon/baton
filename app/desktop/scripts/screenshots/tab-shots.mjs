// 既定の送信先（0.6.1）の画面を撮る。WebDriver + Xvfb + 模擬ホスト。
//
//   node default-bot-shots.mjs --app <baton-desktop> --cli <baton> --out <dir> --work <dir>
//
// 状態: 01-no-default / 02-guidance / 03-settings / 04-selected
import { execFileSync, spawn } from "node:child_process"
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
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
const PREFIX = opt("prefix", "design-0.6.2")

const env = { ...process.env, DISPLAY: process.env.DISPLAY || ":99" }
const sh = (cmd, argv, opts = {}) =>
  execFileSync(cmd, argv, { env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], ...opts })

const INPUT = '[data-testid="cmd-input"]'
const row = (kind, id) =>
  `[data-testid="cmd-row"][data-kind="${kind}"]${id ? `[data-id="${id}"]` : ""}`

function startEnv() {
  for (const name of ["baton-desktop", "baton-deskt", "tauri-driver", "WebKitWebDriver"]) {
    try { sh("pkill", ["-x", name]) } catch {}
  }
  try { sh("pkill", ["-x", "Xvfb"]) } catch {}
  mkdirSync(join(process.env.HOME || "/root", ".config/openbox"), { recursive: true })
  try {
    sh("cp", ["/etc/xdg/openbox/rc.xml", join(process.env.HOME || "/root", ".config/openbox/rc.xml")])
  } catch {}
  spawn("Xvfb", [":99", "-screen", "0", "1600x1000x24"], { env, stdio: "ignore", detached: true }).unref()
  sleep(1500).then(() => {
    spawn("openbox", [], { env: { ...env, DISPLAY: ":99" }, stdio: "ignore", detached: true }).unref()
  })
}

function writeConfig(dir, extra = {}) {
  rmSync(dir, { recursive: true, force: true })
  mkdirSync(dir, { recursive: true })
  const config = {
    version: 1,
    identity: null,
    host: null,
    paired_at: null,
    theme: "dark",
    language: "ja",
    // 既定の送信先は書かない（0.6.1 の既定なしを確かめる）。
    ...extra,
  }
  writeFileSync(join(dir, "config.json"), `${JSON.stringify(config, null, 2)}\n`)
}

let driver
let started
let host
let relay

async function openSession(configDir) {
  // tauri-driver は起動時に env を継承するので、先に設定ディレクトリを決める。
  process.env.BATON_CONFIG_DIR = configDir
  process.env.WIN_DEV_CONFIG_DIR = configDir
  // フォーカス喪失で隠れると WebDriver の操作とスクショが失敗する。
  process.env.WIN_DEV_NO_AUTOHIDE = "1"
  started = await startTauriDriver({ port: 4690, log: () => {} })
  driver = started.driver
  await driver.newSession(APP)
  const input = await driver.waitForElement(INPUT, { timeoutMs: 90_000 })
  if (input === undefined) throw new Error("UI が描画されない")
  await driver.js('window.__TAURI_INTERNALS__.invoke("show_window"); return true')
  await sleep(2500)
  return driver
}

async function closeSession() {
  try { await driver?.deleteSession() } catch {}
  try { started?.stop() } catch {}
  for (const name of ["baton-desktop", "baton-deskt"]) {
    try { sh("pkill", ["-x", name]) } catch {}
  }
  await sleep(600)
}

async function capture(tag) {
  const path = join(OUT, `${PREFIX}-${tag}.png`)
  try {
    await driver.screenshot(path)
    console.log("shot", tag)
    return path
  } catch (error) {
    console.log("screenshot fallback:", error.message)
  }
  const id = sh("xdotool", ["search", "--name", "Baton"]).trim().split("\n")[0]
  try { sh("xdotool", ["windowmap", id]) } catch {}
  try { sh("xdotool", ["windowraise", id]) } catch {}
  await sleep(600)
  sh("import", ["-window", id, path])
  console.log("shot", tag)
  return path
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

const bodyText = async () => (await driver.js("return document.body.innerText")) || ""

async function waitText(needle, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    const text = await bodyText()
    if (text.includes(needle)) return text
    await sleep(250)
  }
  throw new Error(`文言が出ない: ${needle}`)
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
  const current = JSON.parse(readFileSync(join(configDir, "config.json"), "utf8"))
  writeConfig(configDir, current)

  await openSession(configDir)
  const results = []
  const step = async (name, fn) => {
    try {
      const detail = await fn()
      results.push({ name, status: "pass", detail: detail ?? "" })
      console.log(`PASS ${name}`)
    } catch (error) {
      results.push({ name, status: "fail", detail: error.message })
      console.log(`FAIL ${name}: ${error.message}`)
      throw error
    }
  }

  const input = async () => {
    const element = await driver.waitForElement(INPUT, { timeoutMs: 20_000 })
    if (element === undefined) throw new Error("cmd-input が無い")
    return element
  }
  const value = async () =>
    await driver.js('return document.querySelector(\'[data-testid="cmd-input"]\').value')
  const botRows = async () =>
    await driver.js(
      'return [...document.querySelectorAll(\'[data-testid="cmd-row"][data-kind="bot"]\')]' +
        '.map((el) => el.getAttribute("data-id"))',
    )

  await step("01-mention", async () => {
    const element = await input()
    await driver.click(element)
    await driver.clear(element)
    await driver.type(element, "@")
    await sleep(1200)
    const bots = await botRows()
    console.log("candidates:", JSON.stringify(bots))
    await capture("01-mention")
    return `候補 ${bots.length} 件`
  })

  await step("02-cycle", async () => {
    const element = await input()
    await driver.keys(element, ["\uE004"]) // Tab（共通prefixが無いので先頭候補へ）
    // 窓の高さが内容に合わせて縮むので、落ち着いてから撮る。
    await sleep(1800)
    const text = await value()
    console.log("after tab:", text)
    await capture("02-cycle")
    return text
  })

  await step("03-confirm", async () => {
    const element = await input()
    await driver.clear(element)
    await driver.type(element, "@総")
    await sleep(700)
    await driver.keys(element, ["\uE004"]) // Tab（1 件なので確定）
    await sleep(1500)
    const text = await value()
    console.log("after tab(1 candidate):", JSON.stringify(text))
    const sendRow = await driver.waitForElement(
      '[data-testid="cmd-row"][data-kind="action"][data-id="send"]',
      { timeoutMs: 8_000 },
    )
    if (sendRow === undefined) throw new Error("送信行が出ない")
    // 補完後は mention の候補ではなく通常の Bot 一覧（全件）に戻る。
    const bots = await botRows()
    console.log("bots after confirm:", JSON.stringify(bots))
    await capture("03-confirm")
    return JSON.stringify(text)
  })

  await step("04-send-row", async () => {
    const element = await input()
    await driver.type(element, "今日の予定を教えて")
    await sleep(900)
    await capture("04-send-row")
    const text = await bodyText()
    if (!text.includes("総指揮 に送信")) throw new Error("送信行の宛先が総指揮になっていない")
    return "送信行の宛先 = 総指揮"
  })

  console.log(JSON.stringify(results, null, 2))
  await closeSession()
  await relay.close()
  process.exit(results.some((result) => result.status === "fail") ? 1 : 0)
}

main().catch(async (error) => {
  console.error("failed:", error.message)
  await closeSession()
  process.exit(1)
})
