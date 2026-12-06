// v0.6.2 の送信先（一時宛先 → 既定へ戻る）の証跡。
//
//   node target-shots.mjs --tag default --default-bot 総指揮
//   node target-shots.mjs --tag unset   --default-bot ""
//
// 1 セッションで「@ で選んだ直後」と「送信が成功した後」を撮る。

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
  return i >= 0 && args[i + 1] !== undefined ? args[i + 1] : fallback
}
const APP = opt("app")
const CLI = opt("cli")
const OUT = opt("out")
const WORK = opt("work")
const TAG = opt("tag", "default")
const DEFAULT_BOT = opt("default-bot", "総指揮")
const DISPLAY = opt("display", ":99")

process.env.DISPLAY = DISPLAY
const env = { ...process.env }
const sh = (cmd, argv, opts = {}) =>
  execFileSync(cmd, argv, { env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], ...opts })

const INPUT = '[data-testid="cmd-input"]'
const CHIP = '[data-testid="target-chip"]'

function startEnv() {
  for (const name of ["baton-desktop", "baton-deskt", "tauri-driver", "WebKitWebDriver"]) {
    try { sh("pkill", ["-x", name]) } catch {}
  }
  try { sh("pkill", ["-x", "Xvfb"]) } catch {}
  mkdirSync(join(process.env.HOME || "/root", ".config/openbox"), { recursive: true })
  try { sh("cp", ["/etc/xdg/openbox/rc.xml", join(process.env.HOME || "/root", ".config/openbox/rc.xml")]) } catch {}
  spawn("Xvfb", [DISPLAY, "-screen", "0", "1600x1000x24"], { env, stdio: "ignore", detached: true }).unref()
  sleep(1500).then(() => {
    spawn("openbox", [], { env, stdio: "ignore", detached: true }).unref()
  })
}

let driver
let started
let host
let relay

async function capture(tag) {
  const path = join(OUT, `design-0.6.2-target-${TAG}-${tag}.png`)
  try {
    await driver.screenshot(path)
  } catch {
    const id = sh("xdotool", ["search", "--name", "Baton"]).trim().split("\n")[0]
    sh("import", ["-window", id, path])
  }
  console.log("shot", path)
  return path
}

const chipText = () =>
  driver.js(`const el = document.querySelector('${CHIP}'); return el ? el.innerText : ''`)

async function main() {
  mkdirSync(OUT, { recursive: true })
  mkdirSync(WORK, { recursive: true })
  startEnv()
  relay = await startRelay({})
  host = await startMockHost({ relayUrl: relay.url })
  const pairing = host.newPairing()
  const configDir = join(WORK, "config")
  rmSync(configDir, { recursive: true, force: true })
  mkdirSync(configDir, { recursive: true })
  writeFileSync(join(configDir, "config.json"), '{ "version": 1 }\n')
  const paired = await runCli(CLI, ["pair", pairing.uri], { configDir })
  if (paired.code !== 0) throw new Error(`CLI pair failed: ${paired.stderr}`)
  // 既定の送信先を決める（空なら未設定のまま）。
  const config = JSON.parse(readFileSync(join(configDir, "config.json"), "utf8"))
  config.theme = "dark"
  config.language = "ja"
  config.default_bot = DEFAULT_BOT === "" ? null : DEFAULT_BOT
  writeFileSync(join(configDir, "config.json"), `${JSON.stringify(config, null, 2)}\n`)

  process.env.BATON_CONFIG_DIR = configDir
  process.env.WIN_DEV_CONFIG_DIR = configDir
  process.env.WIN_DEV_NO_AUTOHIDE = "1"
  started = await startTauriDriver({ port: 4693, log: () => {} })
  driver = started.driver
  await driver.newSession(APP)
  const input = await driver.waitForElement(INPUT, { timeoutMs: 90_000 })
  if (input === undefined) throw new Error("UI が描画されない")
  await driver.js('window.__TAURI_INTERNALS__.invoke("show_window"); return true')
  await sleep(2500)

  await driver.click(input)
  await driver.clear(input)
  await driver.type(input, "@秘")
  const deadline = Date.now() + 15_000
  while (Date.now() < deadline) {
    const list = await driver.js(
      'return [...document.querySelectorAll(\'[data-testid="cmd-row"][data-kind="bot"]\')].map((el) => el.getAttribute("data-id"))',
    )
    if (Array.isArray(list) && list.length === 1 && list[0] === "秘書") break
    await sleep(300)
  }
  await driver.keys(input, ["\uE007"]) // 候補（秘書）を選ぶ = 今回の宛先
  await sleep(800)
  const temporary = await chipText()
  await driver.type(input, "今日の予定を教えて")
  await sleep(500)
  const first = await capture("temporary")

  await driver.keys(input, ["\uE007"]) // 送信
  const received = await (async () => {
    const end = Date.now() + 30_000
    while (Date.now() < end) {
      if (host.sent().includes("今日の予定を教えて")) return true
      await sleep(400)
    }
    return false
  })()
  if (!received) throw new Error("模擬ホストが送信を受け取らない")
  await sleep(2500)
  const reverted = await chipText()
  const second = await capture("reverted")
  const saved = JSON.parse(readFileSync(join(configDir, "config.json"), "utf8")).default_bot
  console.log(JSON.stringify({ tag: TAG, defaultBot: DEFAULT_BOT, temporary, reverted, saved, shots: [first, second] }, null, 2))
  writeFileSync(
    join(OUT, `design-0.6.2-target-${TAG}.json`),
    `${JSON.stringify({ tag: TAG, defaultBot: DEFAULT_BOT, temporary, reverted, saved }, null, 2)}\n`,
  )

  try { await driver.deleteSession() } catch {}
  try { started.stop() } catch {}
  await relay.close()
}

main().catch(async (error) => {
  console.error("failed:", error.message)
  try { await driver?.deleteSession() } catch {}
  try { started?.stop() } catch {}
  process.exit(1)
})
