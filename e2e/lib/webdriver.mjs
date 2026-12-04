// 最小の W3C WebDriver クライアント（tauri-driver 用）。
//
// tauri-driver が WebView2(Windows) / WebKitGTK(Linux) を WebDriver で操作する。
// 依存を増やしたくないので HTTP は fetch で直接叩く。

import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname } from 'node:path'

import { run, sleep, waitFor } from './proc.mjs'

export const ELEMENT_KEY = 'element-6066-11e4-a52e-4f735466cecf'

export class WebDriverError extends Error {
  constructor(message, { status, body } = {}) {
    super(message)
    this.status = status
    this.body = body
  }
}

export class WebDriver {
  constructor(base = 'http://127.0.0.1:4444') {
    this.base = base.replace(/\/$/, '')
    this.sessionId = undefined
  }

  async request(method, path, body, { timeoutMs = 20_000 } = {}) {
    // WebDriver が無応答のときに永久に待たない（execute/sync が詰まると撮影が固まる）。
    const response = await fetch(`${this.base}${path}`, {
      method,
      headers: { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(timeoutMs),
    })
    const text = await response.text()
    let payload
    try {
      payload = text === '' ? {} : JSON.parse(text)
    } catch {
      payload = { raw: text }
    }
    if (!response.ok) {
      const value = payload?.value ?? payload
      throw new WebDriverError(value?.message ?? `WebDriver ${method} ${path} failed (${response.status})`, {
        status: response.status,
        body: payload,
      })
    }
    return payload.value
  }

  /**
   * tauri-driver にセッションを作る。application には実行ファイルのパスを渡す。
   */
  async newSession(application, { args = [], timeoutMs = 120_000 } = {}) {
    // tauri-driver はセッション作成時に WebKitWebDriver の起動とアプリの起動を待つので長めに取る。
    const value = await this.request('POST', '/session', {
      capabilities: {
        alwaysMatch: {
          'tauri:options': { application, args },
        },
      },
    }, { timeoutMs })
    this.sessionId = value?.sessionId
    if (typeof this.sessionId !== 'string') throw new WebDriverError('no sessionId in the response')
    return this.sessionId
  }

  /** 既に起動している WebView2 に msedgedriver で繋ぐ（tauri-driver に起動させない）。 */
  async newEdgeSession(debuggerAddress, { timeoutMs = 60_000 } = {}) {
    const value = await this.request('POST', '/session', {
      capabilities: {
        alwaysMatch: {
          browserName: 'msedge',
          'ms:edgeOptions': { debuggerAddress },
        },
      },
    }, { timeoutMs })
    this.sessionId = value?.sessionId
    if (typeof this.sessionId !== 'string') throw new WebDriverError('no sessionId in the response')
    return this.sessionId
  }

  async deleteSession() {
    if (this.sessionId === undefined) return
    const id = this.sessionId
    this.sessionId = undefined
    try {
      await this.request('DELETE', `/session/${id}`)
    } catch {
      // アプリが落ちていると 404 になる。結果は変えない。
    }
  }

  path(suffix) {
    if (this.sessionId === undefined) throw new WebDriverError('no session')
    return `/session/${this.sessionId}${suffix}`
  }

  async find(selector, using = 'css selector') {
    const value = await this.request('POST', this.path('/element'), { using, value: selector })
    return value?.[ELEMENT_KEY]
  }

  async findAll(selector, using = 'css selector') {
    const value = await this.request('POST', this.path('/elements'), { using, value: selector })
    return Array.isArray(value) ? value.map((entry) => entry[ELEMENT_KEY]) : []
  }

  async waitForElement(selector, { timeoutMs = 15_000, using = 'css selector' } = {}) {
    return waitFor(async () => {
      try {
        return await this.find(selector, using)
      } catch {
        return undefined
      }
    }, { timeoutMs, intervalMs: 300 })
  }

  async click(elementId) {
    await this.request('POST', this.path(`/element/${elementId}/click`), {})
  }

  /** 要素へ文字を送る（DOM 経由なので OS の合成入力に依存しない）。 */
  async type(elementId, text) {
    await this.request('POST', this.path(`/element/${elementId}/value`), { text, value: [...text] })
  }

  /** 特殊キー（\uE007 = Return など）を送る。 */
  async keys(elementId, keys) {
    await this.request('POST', this.path(`/element/${elementId}/value`), { text: keys.join(''), value: keys })
  }

  async clear(elementId) {
    await this.request('POST', this.path(`/element/${elementId}/clear`), {})
  }

  async text(elementId) {
    return this.request('GET', this.path(`/element/${elementId}/text`))
  }

  async displayed(elementId) {
    return this.request('GET', this.path(`/element/${elementId}/displayed`))
  }

  /** 表示中のテキスト（innerText と textContent の長い方）。WebKitGTK は innerText が空のことがある。 */
  async bodyText() {
    return this.js(
      'const body = document.body; if (!body) return ""; ' +
        'const a = body.innerText || ""; const b = body.textContent || ""; ' +
        'return b.length > a.length ? b : a;',
    )
  }

  /** 指定セレクタの textContent（要素が無ければ null）。 */
  async textContent(selector) {
    return this.js(
      'const el = document.querySelector(arguments[0]); return el === null ? null : el.textContent;',
      [selector],
    )
  }

  /** 文字が出るまで待つ（CDP の待機に頼らず DOM を読む）。 */
  async waitForText(needle, { timeoutMs = 20_000, intervalMs = 300 } = {}) {
    const started = Date.now()
    for (;;) {
      const text = await this.bodyText()
      if (typeof text === 'string' && text.includes(needle)) return text
      if (Date.now() - started > timeoutMs) return undefined
      await new Promise((resolve) => setTimeout(resolve, intervalMs))
    }
  }

  /** JS を実行して値を返す。 */
  async js(script, args = []) {
    return this.request('POST', this.path('/execute/sync'), { script, args })
  }

  /** 非同期 JS（Promise を待つ）。execute/async を使う。 */
  async jsAsync(script, args = []) {
    return this.request('POST', this.path('/execute/async'), { script, args })
  }

  async source() {
    return this.request('GET', this.path('/source'))
  }

  /** WebView のスクショを PNG で保存する。 */
  async screenshot(path) {
    const base64 = await this.request('GET', this.path('/screenshot'))
    mkdirSync(dirname(path), { recursive: true })
    writeFileSync(path, Buffer.from(base64, 'base64'))
    return path
  }
}

/**
 * tauri-driver を起動して待つ。
 * nativeDriver を渡すと msedgedriver など OS 側のドライバを明示できる。
 */
export async function startTauriDriver({ port = 4444, nativeDriver, timeoutMs = 60_000, log = () => {} } = {}) {
  const args = ['--port', String(port)]
  if (nativeDriver !== undefined) args.push('--native-driver', nativeDriver)
  const child = spawn_tauri_driver(args)
  const output = { stdout: '', stderr: '' }
  child.stdout.on('data', (data) => (output.stdout += data.toString('utf8')))
  child.stderr.on('data', (data) => (output.stderr += data.toString('utf8')))
  child.on('exit', (code) => log({ event: 'tauri-driver.exit', code }))

  const base = `http://127.0.0.1:${port}`
  const ready = await waitFor(async () => {
    try {
      const response = await fetch(`${base}/status`)
      return response.ok
    } catch {
      return false
    }
  }, { timeoutMs, intervalMs: 500 })
  if (ready === undefined) {
    log({ event: 'tauri-driver.timeout', stdout: output.stdout.slice(-800), stderr: output.stderr.slice(-800) })
    child.kill('SIGKILL')
    throw new WebDriverError(`tauri-driver did not answer on ${base}`)
  }
  return {
    driver: new WebDriver(base),
    output,
    async stop() {
      child.kill('SIGTERM')
      await sleep(500)
      if (child.exitCode === null) child.kill('SIGKILL')
    },
  }
}

// spawn を直接使う（proc.run は完了を待つので常駐プロセスには使えない）。
import { spawn } from 'node:child_process'
function spawn_tauri_driver(args) {
  return spawn('tauri-driver', args, { stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env } })
}

/** msedgedriver を単体で起動する（WebView2 に debuggerAddress で繋ぐため）。 */
export async function startMsedgedriver(binaryPath, { port = 9515, timeoutMs = 30_000, log = () => {} } = {}) {
  const child = spawn(binaryPath, [`--port=${port}`], { stdio: ['ignore', 'pipe', 'pipe'] })
  const output = { stdout: '', stderr: '' }
  child.stdout.on('data', (data) => (output.stdout += data.toString('utf8')))
  child.stderr.on('data', (data) => (output.stderr += data.toString('utf8')))
  const base = `http://127.0.0.1:${port}`
  const ready = await waitFor(async () => {
    try {
      const response = await fetch(`${base}/status`)
      const payload = await response.json()
      return payload?.value?.ready === true || response.ok
    } catch {
      return false
    }
  }, { timeoutMs, intervalMs: 300 })
  if (ready === undefined) {
    child.kill('SIGKILL')
    throw new WebDriverError(`msedgedriver did not answer on ${base}: ${output.stderr.slice(-500)}`)
  }
  log({ event: 'msedgedriver.ready', port })
  return {
    driver: new WebDriver(base),
    output,
    async stop() {
      child.kill('SIGTERM')
      await sleep(400)
      if (child.exitCode === null) child.kill('SIGKILL')
    },
  }
}

/** コマンドが入っているか（無ければ skip の理由に使う）。 */
export async function hasCommand(command) {
  const probe = await run(command, ['--version'], { timeoutMs: 20_000 })
  return probe.code === 0 || probe.code === 2
}
