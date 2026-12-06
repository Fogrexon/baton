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
const PREFIX = opt("prefix", "design-0.6.1")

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
  // ペアリングで設定が書き換わるので、既定なし・ja を入れ直す。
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
    }
  }

  await step("01-no-default", async () => {
    await sleep(1500)
    const text = await bodyText()
    if (!text.includes("Bot を選ぶ")) throw new Error("既定なしの表示になっていない")
    await capture("01-no-default")
  })

  await step("02-guidance", async () => {
    const input = await driver.waitForElement(INPUT)
    await driver.clear(input)
    await driver.type(input, "今日の予定を教えて")
    await driver.keys(input, ["\uE007"])
    await waitText("送信先を @ または一覧から選んでください", 20_000)
    await sleep(300)
    await capture("02-guidance")
    if (host.sent().length > 0) throw new Error("送信先なしなのに送信された")
    return `mock-host への送信: ${host.sent().length} 件`
  })

  await step("03-settings", async () => {
    // 02 のトーストが消えるまで待ってから開く。
    await sleep(5500)
    await click("[data-testid='settings-button']")
    await driver.waitForElement("[data-testid='settings-dialog']", { timeoutMs: 15_000 })
    await driver.js(
      'const el = document.querySelector(\'[data-testid="settings-default-bot"]\'); if (el) el.scrollIntoView({ block: "center" }); return true',
    )
    await sleep(500)
    await capture("03-settings")
    await click("[data-testid='detail-back']")
    await driver.waitForElement("[data-testid='settings-dialog']", { timeoutMs: 2_000 }).catch(() => undefined)
    await sleep(500)
    if ((await driver.js('return document.querySelector(\'[data-testid="settings-dialog"]\') !== null'))) {
      throw new Error("設定を閉じられない")
    }
  })

  await step("04-selected", async () => {
    const input = await driver.waitForElement(INPUT)
    await driver.clear(input)
    await driver.type(input, "@")
    await driver.waitForElement(row("bot"), { timeoutMs: 15_000 })
    await click(row("bot", "総指揮"))
    await sleep(800)
    const saved = JSON.parse(readFileSync(join(configDir, "config.json"), "utf8"))
    if (saved.default_bot !== "総指揮") {
      throw new Error(`default_bot が保存されていない: ${JSON.stringify(saved.default_bot)}`)
    }
    await sleep(500)
    await capture("04-selected")
    return `default_bot=${saved.default_bot}`
  })

  await closeSession()
  writeFileSync(join(OUT, `${PREFIX}-results.json`), `${JSON.stringify(results, null, 2)}\n`)
  const failed = results.filter((item) => item.status === "fail")
  console.log(failed.length === 0 ? "all ok" : `${failed.length} failed`)
  try { await host?.stop() } catch {}
  try { await relay?.close() } catch {}
  process.exit(failed.length === 0 ? 0 : 1)
}

main().catch((error) => {
  console.error(error)
  process.exit(1)
})
