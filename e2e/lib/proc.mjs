// 子プロセス実行の共通部品（E2E / GUI スモーク両方で使う）。

import { spawn } from 'node:child_process'

/**
 * コマンドを実行して {code, stdout, stderr, timedOut} を返す。
 * show を渡すと、実行したコマンドと出力をそのまま表示する（CI のログを証跡にする）。
 */
export function run(command, args, { env = {}, timeoutMs = 120_000, show, redact } = {}) {
  const printable = [command, ...args].map((part) => (redact === undefined ? part : redact(part))).join(' ')
  show?.(`$ ${printable}`)
  return new Promise((resolve) => {
    let child
    try {
      child = spawn(command, args, { env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] })
    } catch (error) {
      resolve({ code: -1, stdout: '', stderr: String(error), timedOut: false })
      return
    }
    let stdout = ''
    let stderr = ''
    let timedOut = false
    const timer = setTimeout(() => {
      timedOut = true
      child.kill('SIGKILL')
    }, timeoutMs)
    child.stdout.on('data', (data) => (stdout += data.toString('utf8')))
    child.stderr.on('data', (data) => (stderr += data.toString('utf8')))
    child.on('error', (error) => {
      clearTimeout(timer)
      resolve({ code: -1, stdout, stderr: `${stderr}${error.message}`, timedOut })
    })
    child.on('close', (code) => {
      clearTimeout(timer)
      resolve({ code, stdout, stderr, timedOut })
    })
  })
}

/** win-dev CLI を 1 回動かす。設定ディレクトリは WIN_DEV_CONFIG_DIR で差し替える。 */
export function runCli(binPath, args, { configDir, env = {}, timeoutMs = 120_000, show, redact } = {}) {
  return run(binPath, args, {
    env: { ...(configDir === undefined ? {} : { WIN_DEV_CONFIG_DIR: configDir }), ...env },
    timeoutMs,
    show,
    redact,
  })
}

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

/** 条件が満たされるまで待つ。 */
export async function waitFor(check, { timeoutMs = 20_000, intervalMs = 250 } = {}) {
  const started = Date.now()
  for (;;) {
    const value = await check()
    if (value) return value
    if (Date.now() - started > timeoutMs) return undefined
    await sleep(intervalMs)
  }
}
