// GUI を OS の外側から操作するアダプタ。
//
// 返り値の約束:
//   {ok: true, ...}   その操作ができた
//   {ok: false, reason} この環境では原理的にできない → 呼び側はその段を skip にする
//
// 「操作できたのに期待した結果にならない」は skip ではなく fail（run 側で判定する）。

import { spawn } from 'node:child_process'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { run } from '../proc.mjs'

const here = dirname(fileURLToPath(import.meta.url))
const WIN_KILLER = 'win-dev'
const APPLESCRIPT = 'osascript'

function lines(text) {
  return text
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '')
}

async function powershell(action, extra = []) {
  return run('powershell.exe', ['-NoProfile', '-NonInteractive', '-STA', '-ExecutionPolicy', 'Bypass', '-File', join(here, 'win-ui.ps1'), '-Action', action, ...extra], { timeoutMs: 60_000 })
}

async function osascript(script, { timeoutMs = 60_000 } = {}) {
  return run(APPLESCRIPT, ['-e', script], { timeoutMs })
}

function failure(reason) {
  return { ok: false, reason }
}

// ───────────────────────────── Windows ─────────────────────────────

const windows = {
  name: 'windows',

  async screenSize() {
    const result = await powershell('screenSize')
    const value = lines(result.stdout)[0] ?? ''
    const [width, height] = value.split(/\s+/).map(Number)
    if (result.code !== 0 || !Number.isFinite(width) || !Number.isFinite(height)) {
      return failure(`画面サイズを取れない: ${result.stderr.trim()}`)
    }
    return { ok: true, width, height }
  },

  async window() {
    const result = await powershell('window')
    const value = lines(result.stdout)[0] ?? 'none'
    if (value === 'none') return { ok: true, visible: false, rect: undefined }
    const [left, top, width, height, visible] = value.split(/\s+/).map(Number)
    return { ok: true, visible: visible === 1, rect: { left, top, width, height } }
  },

  async focus() {
    const result = await powershell('focus')
    return result.code === 0 ? { ok: true } : failure(`フォーカスできない: ${result.stderr.trim()}`)
  },

  async hotkey() {
    const result = await powershell('hotkey')
    return result.code === 0 ? { ok: true } : failure(`Alt+Space を送れない: ${result.stderr.trim()}`)
  },

  async typeText(text) {
    const result = await powershell('type', ['-Text', text])
    return result.code === 0 ? { ok: true } : failure(`文字を送れない: ${result.stderr.trim()}`)
  },

  async key(name) {
    const result = await powershell('key', ['-Key', name])
    return result.code === 0 ? { ok: true } : failure(`${name} を送れない: ${result.stderr.trim()}`)
  },

  async click(x, y) {
    const result = await powershell('click', ['-X', String(Math.round(x)), '-Y', String(Math.round(y))])
    return result.code === 0 ? { ok: true } : failure(`クリックできない: ${result.stderr.trim()}`)
  },

  async foreground() {
    const result = await powershell('foreground')
    const name = lines(result.stdout)[0]
    return result.code === 0 && typeof name === 'string' ? name : undefined
  },

  async screenshot(path) {
    const result = await powershell('shot', ['-Path', path])
    return result.code === 0 ? { ok: true } : failure(`スクショを撮れない: ${result.stderr.trim()}`)
  },

  async alive() {
    const result = await powershell('alive')
    return lines(result.stdout)[0] === 'yes'
  },

  async kill() {
    await powershell('kill')
  },
}

// ───────────────────────────── macOS ─────────────────────────────

const macos = {
  name: 'macos',

  async screenSize() {
    const result = await osascript('tell application "Finder" to get bounds of window of desktop')
    const numbers = (lines(result.stdout)[0] ?? '').split(',').map((part) => Number(part.trim()))
    if (result.code !== 0 || numbers.length !== 4 || numbers.some((value) => !Number.isFinite(value))) {
      return failure(`画面サイズを取れない: ${result.stderr.trim()}`)
    }
    return { ok: true, width: numbers[2] - numbers[0], height: numbers[3] - numbers[1] }
  },

  async window() {
    const result = await osascript(
      'tell application "System Events" to tell process "win-dev" to get {position, size} of window 1',
    )
    if (result.code !== 0) {
      return failure(`ウィンドウを取れない: ${result.stderr.trim()}`)
    }
    const numbers = (lines(result.stdout)[0] ?? '').split(',').map((part) => Number(part.trim()))
    if (numbers.length !== 4 || numbers.some((value) => !Number.isFinite(value))) {
      return { ok: true, visible: false, rect: undefined }
    }
    return {
      ok: true,
      visible: true,
      rect: { left: numbers[0], top: numbers[1], width: numbers[2], height: numbers[3] },
    }
  },

  async focus() {
    const result = await osascript('tell application "System Events" to set frontmost of process "win-dev" to true')
    return result.code === 0 ? { ok: true } : failure(`フォーカスできない: ${result.stderr.trim()}`)
  },

  async hotkey() {
    // key code 49 = space
    const result = await osascript('tell application "System Events" to key code 49 using option down')
    return result.code === 0 ? { ok: true } : failure(`Alt+Space を送れない: ${result.stderr.trim()}`)
  },

  async typeText(text) {
    const escaped = text.replaceAll('\\', '\\\\').replaceAll('"', '\\"')
    const result = await osascript(`tell application "System Events" to keystroke "${escaped}"`)
    return result.code === 0 ? { ok: true } : failure(`文字を送れない: ${result.stderr.trim()}`)
  },

  async key(name) {
    const code = name === 'enter' ? 36 : name === 'escape' ? 53 : name === 'tab' ? 48 : name === 'space' ? 49 : undefined
    if (code === undefined) return failure(`未対応のキー: ${name}`)
    const result = await osascript(`tell application "System Events" to key code ${code}`)
    return result.code === 0 ? { ok: true } : failure(`${name} を送れない: ${result.stderr.trim()}`)
  },

  async click(x, y) {
    const result = await osascript(
      `tell application "System Events" to click at {${Math.round(x)}, ${Math.round(y)}}`,
    )
    return result.code === 0 ? { ok: true } : failure(`クリックできない: ${result.stderr.trim()}`)
  },

  async screenshot(path) {
    const result = await run('screencapture', ['-x', path], { timeoutMs: 60_000 })
    return result.code === 0 ? { ok: true } : failure(`スクショを撮れない: ${result.stderr.trim()}`)
  },

  async alive() {
    const result = await run('pgrep', ['-x', WIN_KILLER], { timeoutMs: 15_000 })
    return result.code === 0
  },

  async kill() {
    await run('pkill', ['-x', WIN_KILLER], { timeoutMs: 15_000 })
  },
}

// ───────────────────────────── Linux ─────────────────────────────
// CI の matrix には入れない。手元（Pod の Xvfb）で同じ harness を回すための実装。

const linux = {
  name: 'linux',

  async screenSize() {
    const result = await run('xdpyinfo', [], { timeoutMs: 20_000 })
    const match = /dimensions:\s+(\d+)x(\d+) pixels/.exec(result.stdout)
    if (match === null) return failure(`画面サイズを取れない: ${result.stderr.trim()}`)
    return { ok: true, width: Number(match[1]), height: Number(match[2]) }
  },

  async window() {
    const result = await run('xdotool', ['search', '--onlyvisible', '--name', '^win-dev$'], { timeoutMs: 20_000 })
    const id = lines(result.stdout)[0]
    if (id === undefined) return { ok: true, visible: false, rect: undefined }
    const geometry = await run('xdotool', ['getwindowgeometry', '--shell', id], { timeoutMs: 20_000 })
    const values = Object.fromEntries(
      lines(geometry.stdout).map((line) => {
        const [key, value] = line.split('=')
        return [key, Number(value)]
      }),
    )
    return {
      ok: true,
      visible: true,
      rect: { left: values.X ?? 0, top: values.Y ?? 0, width: values.WIDTH ?? 0, height: values.HEIGHT ?? 0 },
    }
  },

  async focus() {
    const result = await run('xdotool', ['search', '--onlyvisible', '--name', '^win-dev$', 'windowactivate', '--sync'], {
      timeoutMs: 20_000,
    })
    return result.code === 0 ? { ok: true } : failure(`フォーカスできない: ${result.stderr.trim()}`)
  },

  async hotkey() {
    const result = await run('xdotool', ['key', 'alt+space'], { timeoutMs: 20_000 })
    return result.code === 0 ? { ok: true } : failure(`Alt+Space を送れない: ${result.stderr.trim()}`)
  },

  async typeText(text) {
    const result = await run('xdotool', ['type', '--delay', '40', '--', text], { timeoutMs: 30_000 })
    return result.code === 0 ? { ok: true } : failure(`文字を送れない: ${result.stderr.trim()}`)
  },

  async key(name) {
    const keyName = name === 'enter' ? 'Return' : name === 'escape' ? 'Escape' : name === 'tab' ? 'Tab' : name === 'space' ? 'space' : undefined
    if (keyName === undefined) return failure(`未対応のキー: ${name}`)
    const result = await run('xdotool', ['key', keyName], { timeoutMs: 20_000 })
    return result.code === 0 ? { ok: true } : failure(`${name} を送れない: ${result.stderr.trim()}`)
  },

  async click(x, y) {
    const result = await run('xdotool', ['mousemove', String(Math.round(x)), String(Math.round(y)), 'click', '1'], {
      timeoutMs: 20_000,
    })
    return result.code === 0 ? { ok: true } : failure(`クリックできない: ${result.stderr.trim()}`)
  },

  async screenshot(path) {
    const result = await run('scrot', ['-o', path], { timeoutMs: 30_000 })
    return result.code === 0 ? { ok: true } : failure(`スクショを撮れない: ${result.stderr.trim()}`)
  },

  async alive() {
    // Linux の comm は 15 文字で切られるので、実行ファイル名で引く。
    const result = await run('pgrep', ['-f', 'win-dev-linux-x86_64'], { timeoutMs: 15_000 })
    return result.code === 0
  },

  async kill() {
    await run('pkill', ['-f', 'win-dev-linux-x86_64'], { timeoutMs: 15_000 })
  },
}

export function platformGui() {
  switch (process.platform) {
    case 'win32':
      return windows
    case 'darwin':
      return macos
    case 'linux':
      return linux
    default:
      return undefined
  }
}

/** GUI を引数なしで起動する（detached）。 */
export function launchGui(binPath, { configDir, env = {}, args = [] }) {
  const child = spawn(binPath, args, {
    env: { ...process.env, WIN_DEV_CONFIG_DIR: configDir, ...env },
    stdio: ['ignore', 'pipe', 'pipe'],
    detached: false,
  })
  const captured = { stdout: '', stderr: '' }
  child.stdout.on('data', (data) => (captured.stdout += data.toString('utf8')))
  child.stderr.on('data', (data) => (captured.stderr += data.toString('utf8')))
  return { child, captured }
}
