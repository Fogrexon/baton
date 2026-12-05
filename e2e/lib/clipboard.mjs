// OS のクリップボードに PNG 画像を置く。`win-dev pair --clipboard` の試験用。
//
// 返り値:
//   {ok: true, release()}      置けた（release で後始末）
//   {ok: false, reason}        この環境では置けない → 呼び側は skip にする（黙って緑にしない）
//
// どの OS も「置けたのにアプリが読めない」は fail 扱いにするため、置けたかどうかを
// 明確に区別している。

import { spawn, spawnSync } from 'node:child_process'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

function commandExists(command) {
  const probe = spawnSync(command, ['-version'], { stdio: 'ignore' })
  return probe.error === undefined
}

function run(command, args, { timeoutMs = 30_000 } = {}) {
  return new Promise((resolve) => {
    let child
    try {
      child = spawn(command, args, { stdio: ['ignore', 'pipe', 'pipe'] })
    } catch (error) {
      resolve({ code: -1, stdout: '', stderr: String(error) })
      return
    }
    let stdout = ''
    let stderr = ''
    const timer = setTimeout(() => child.kill('SIGKILL'), timeoutMs)
    child.stdout.on('data', (data) => (stdout += data.toString('utf8')))
    child.stderr.on('data', (data) => (stderr += data.toString('utf8')))
    child.on('error', (error) => {
      clearTimeout(timer)
      resolve({ code: -1, stdout, stderr: stderr + String(error) })
    })
    child.on('close', (code) => {
      clearTimeout(timer)
      resolve({ code, stdout, stderr })
    })
  })
}

async function onLinux(pngPath) {
  if (!process.env.DISPLAY) return { ok: false, reason: 'Linux: DISPLAY が無い（X が無いのでクリップボードに置けない）' }
  if (!commandExists('xclip')) return { ok: false, reason: 'Linux: xclip が無い' }

  // xclip は選択の持ち主として常駐する必要がある（終了すると中身が消える）。
  const child = spawn('xclip', ['-selection', 'clipboard', '-t', 'image/png', '-i', pngPath], {
    stdio: ['ignore', 'ignore', 'pipe'],
  })
  let stderr = ''
  child.stderr.on('data', (data) => (stderr += data.toString('utf8')))
  const failed = await new Promise((resolve) => {
    let settled = false
    const done = (value) => {
      if (settled) return
      settled = true
      resolve(value)
    }
    child.on('error', () => done(true))
    child.on('exit', (code) => done(code !== 0))
    setTimeout(() => done(false), 800)
  })
  if (failed) {
    child.kill('SIGKILL')
    return { ok: false, reason: `Linux: xclip が失敗した ${stderr.trim()}` }
  }
  const targets = await run('xclip', ['-selection', 'clipboard', '-t', 'TARGETS', '-o'])
  return {
    ok: true,
    targets: targets.stdout.split('\n').filter(Boolean),
    release() {
      child.kill('SIGTERM')
    },
  }
}

async function onMacos(pngPath) {
  const escaped = pngPath.replaceAll('\\', '\\\\').replaceAll('"', '\\"')
  const script = `set the clipboard to (read (POSIX file "${escaped}") as «class PNGf»)`
  const result = await run('osascript', ['-e', script])
  if (result.code !== 0) {
    return { ok: false, reason: `macOS: osascript が失敗した ${result.stderr.trim()}` }
  }
  return { ok: true, release() {} }
}

async function onWindows(pngPath) {
  const escaped = pngPath.replaceAll("'", "''")
  const script = [
    'Add-Type -AssemblyName System.Windows.Forms',
    'Add-Type -AssemblyName System.Drawing',
    `$image = [System.Drawing.Image]::FromFile('${escaped}')`,
    '[System.Windows.Forms.Clipboard]::SetImage($image)',
  ].join('; ')
  const result = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-STA', '-Command', script])
  if (result.code !== 0) {
    return { ok: false, reason: `Windows: PowerShell のクリップボード設定が失敗した ${result.stderr.trim()}` }
  }
  return { ok: true, release() {} }
}

export async function setClipboardImage(pngPath) {
  try {
    switch (process.platform) {
      case 'linux':
        return await onLinux(pngPath)
      case 'darwin':
        return await onMacos(pngPath)
      case 'win32':
        return await onWindows(pngPath)
      default:
        return { ok: false, reason: `未対応のプラットフォーム: ${process.platform}` }
    }
  } catch (error) {
    return { ok: false, reason: `クリップボード設定で例外: ${error.message}` }
  }
}

/**
 * Windows: PNG を CF_DIBV5 としてクリップボードに置く（Win+Shift+S と同じ形式）。
 * Clipboard.SetImage は CF_BITMAP になるので、DIBV5 を直接 SetClipboardData する。
 * 返り値は setClipboardImage と同じ約束。
 */
export async function setClipboardDibv5(pngPath) {
  if (process.platform !== 'win32') {
    return { ok: false, reason: 'CF_DIBV5 は Windows 専用' }
  }
  const script = join(dirname(fileURLToPath(import.meta.url)), 'clipboard-dibv5.ps1')
  const result = await run('powershell.exe', [
    '-NoProfile',
    '-NonInteractive',
    '-STA',
    '-ExecutionPolicy',
    'Bypass',
    '-File',
    script,
    '-Path',
    pngPath,
  ])
  if (result.code !== 0 || !/ok \d+x\d+/.test(result.stdout)) {
    return { ok: false, reason: `Windows: DIBV5 を置けなかった ${result.stderr.trim()} ${result.stdout.trim()}` }
  }
  const readback = /readback none/.test(result.stdout) ? 'readback 失敗（Windows 自身も読めない）' : 'readback 成功（Windows 自身は読める）'
  return { ok: true, detail: `${result.stdout.trim().replaceAll('\n', ' / ')} / ${readback}`, readback, release() {} }
}
