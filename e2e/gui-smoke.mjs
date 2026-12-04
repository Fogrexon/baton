#!/usr/bin/env node
// GUI スモーク。実バイナリの GUI（引数なし起動）を OS の外側から操作して確かめる。
//
//   Windows: PowerShell（SendKeys / SetCursorPos+mouse_event / CopyFromScreen）
//   macOS  : osascript（System Events）と screencapture
//   Linux  : xdotool / scrot（CI のmatrix には入れない。手元の Xvfb 用）
//
// 段: 起動 → ホットキー → 入力して送信 → 回答カードに回答 → 通知（参考）
// その環境で原理的に操作できない段は skip にして理由を残す（黙って緑にしない）。
//
// 使い方: WIN_DEV_BIN=/path/to/win-dev node e2e/gui-smoke.mjs
// 終了コード: 0 = fail なし（skip は許す）/ 1 = fail あり

import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { run } from './lib/proc.mjs'
import { startRelay } from './lib/relay.mjs'
import { startMockHost } from './lib/mock-host.mjs'
import { runCli, sleep, waitFor } from './lib/proc.mjs'
import { launchGui, platformGui } from './lib/gui/os.mjs'

const here = dirname(fileURLToPath(import.meta.url))
const binary = process.env.WIN_DEV_BIN
if (typeof binary !== 'string' || binary.trim() === '') {
  console.error('WIN_DEV_BIN is required (path to the win-dev binary for this OS)')
  process.exit(2)
}
const binPath = resolve(binary)

const shotsDir = process.env.GUI_SHOTS || join(process.cwd(), 'gui-shots')
const resultPath = process.env.GUI_RESULT || join(process.cwd(), 'gui-smoke-result.json')
mkdirSync(shotsDir, { recursive: true })

const work = mkdtempSync(join(tmpdir(), 'win-dev-gui-'))
const gui = platformGui()
if (gui === undefined) {
  console.error(`GUI smoke is not implemented for ${process.platform}`)
  process.exit(2)
}

const results = []
let current = null
let shotIndex = 0

function paint(text, color) {
  const codes = { red: 31, green: 32, yellow: 33, bold: 1 }
  return process.stdout.isTTY ? `\u001b[${codes[color] ?? 0}m${text}\u001b[0m` : text
}

function show(label, text) {
  if (current !== null) current.output.push({ label, text })
  const body = String(text).trimEnd()
  if (body === '') return
  for (const line of body.split('\n')) console.log(`    │ ${line}`)
}

function assert(condition, message) {
  if (!condition) throw new Error(message)
}

async function screenshot(label) {
  shotIndex += 1
  const name = `${process.platform}-${String(shotIndex).padStart(2, '0')}-${label}.png`
  const path = join(shotsDir, name)
  const shot = await gui.screenshot(path)
  if (shot.ok !== true) {
    show('screenshot', shot.reason)
    return undefined
  }
  show('screenshot', path)
  if (current !== null) current.screenshots.push(path)
  return path
}


// Windows の runner には OpenGL 2.0 が無い（GDI の software GL は 1.1）ので、
// egui_glow が起動できない。テスト環境だけの回避策として、Mesa の llvmpipe を
// 実行ファイルの隣に置く（Windows の DLL 探索は exe のディレクトリが最優先）。
const MESA_VERSION = '26.3.1'
const MESA_URL = `https://github.com/pal1000/mesa-dist-win/releases/download/${MESA_VERSION}/mesa3d-${MESA_VERSION}-release-msvc.7z`

async function installSoftwareGl() {
  if (process.platform !== 'win32') return { ok: false, reason: 'Windows 以外' }
  const target = dirname(binPath)
  const archive = join(tmpdir(), `mesa-${MESA_VERSION}.7z`)
  const extracted = join(tmpdir(), `mesa-${MESA_VERSION}`)
  try {
    const response = await fetch(MESA_URL)
    if (!response.ok) return { ok: false, reason: `Mesa を取得できない: HTTP ${response.status}` }
    writeFileSync(archive, Buffer.from(await response.arrayBuffer()))
    const sevenZip = 'C:\\Program Files\\7-Zip\\7z.exe'
    const unzip = await run(sevenZip, ['x', archive, `-o${extracted}`, 'x64\\*.dll', '-y'], { timeoutMs: 180_000 })
    if (unzip.code !== 0) return { ok: false, reason: `7z で展開できない: ${unzip.stderr.trim()}` }
    const from = join(extracted, 'x64')
    const dlls = readdirSync(from).filter((name) => name.toLowerCase().endsWith('.dll'))
    if (dlls.length === 0) return { ok: false, reason: 'Mesa の DLL が見つからない' }
    for (const name of dlls) copyFileSync(join(from, name), join(target, name))
    return { ok: true, dlls }
  } catch (error) {
    return { ok: false, reason: `Mesa の導入で例外: ${error.message}` }
  }
}

async function step(name, fn) {
  current = { name, commands: [], output: [], screenshots: [], detail: '', reason: '' }
  const started = Date.now()
  console.log('')
  console.log(`── ${name} ${'─'.repeat(Math.max(0, 56 - name.length))}`)
  let record
  try {
    const outcome = (await fn()) ?? {}
    if (outcome.skip === true) {
      record = { ...current, status: 'skip', reason: outcome.reason ?? '理由の記録なし' }
      console.log(`  ${paint('SKIP', 'yellow')}: ${record.reason}`)
    } else {
      record = { ...current, status: 'pass', detail: outcome.detail ?? '' }
      console.log(`  ${paint('PASS', 'green')}${record.detail === '' ? '' : `: ${record.detail}`}`)
    }
  } catch (error) {
    record = { ...current, status: 'fail', detail: String(error.message ?? error) }
    console.log(`  ${paint('FAIL', 'red')}: ${record.detail}`)
  }
  record.ms = Date.now() - started
  results.push(record)
  current = null
  return record
}


/**
 * 窓をクリックしてフォーカスを取る（SetForegroundWindow は前面ロックで失敗することがある）。
 * 前面に来たことを確認できるまで数回試す。確認手段が無い OS では 1 回で true。
 */
async function focusByClick() {
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const window = await gui.window()
    if (window.ok !== true || window.rect === undefined) return false
    const x = window.rect.left + Math.min(200, Math.max(40, window.rect.width / 4))
    const y = window.rect.top + (attempt % 2 === 0 ? 60 : 20)
    const click = await gui.click(x, y)
    if (click.ok !== true) return false
    await sleep(700)
    if (gui.foreground === undefined) return true
    const front = await gui.foreground()
    if (front === 'win-dev') return true
  }
  return false
}

/** GUI の窓の位置。取れなければ画面サイズから中央寄せで推定する。 */
async function windowOrigin() {
  const window = await gui.window()
  if (window.ok === true && window.rect !== undefined) return { x: window.rect.left, y: window.rect.top }
  const screen = await gui.screenSize()
  if (screen.ok !== true) return undefined
  return { x: Math.max(0, Math.round((screen.width - 820) / 2)), y: Math.max(0, Math.round((screen.height - 720) / 2)) }
}

let relay
let host
let guiProcess
let cleanedUp = false

async function cleanup() {
  if (cleanedUp) return
  cleanedUp = true
  try {
    await gui.kill()
  } catch {
    /* 終了できなくても結果は変えない */
  }
  guiProcess?.child.kill('SIGKILL')
  try {
    if (host !== undefined) await host.stop()
  } catch {
    /* 同上 */
  }
  try {
    if (relay !== undefined) await relay.close()
  } catch {
    /* 同上 */
  }
  rmSync(work, { recursive: true, force: true })
}

for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, async () => {
    await cleanup()
    process.exit(130)
  })
}

function summary() {
  const width = Math.max(...results.map((result) => result.name.length), 8)
  console.log('')
  console.log('=== 合否 ===')
  for (const result of results) {
    const tag =
      result.status === 'pass'
        ? paint('PASS', 'green')
        : result.status === 'fail'
          ? paint('FAIL', 'red')
          : paint('SKIP', 'yellow')
    const tail = result.status === 'skip' ? result.reason : result.detail
    console.log(`  ${result.name.padEnd(width)}  ${tag}  ${tail}`)
  }
  const failed = results.filter((result) => result.status === 'fail').length
  const skipped = results.filter((result) => result.status === 'skip').length
  const passed = results.filter((result) => result.status === 'pass').length
  console.log('')
  console.log(`pass=${passed} fail=${failed} skip=${skipped} / platform=${process.platform} arch=${process.arch}`)
  return failed
}

try {
  console.log(`win-dev GUI smoke — binary: ${binPath}`)
  console.log(`platform: ${process.platform} ${process.arch} / node ${process.version}`)
  console.log(`config dir: ${work}`)

  relay = await startRelay({})
  host = await startMockHost({ relayUrl: relay.url })
  console.log(`relay: ${relay.url} / mock host: ${host.stats().deviceId}`)

  // ペアリング済みの設定を作る（GUI は config.json を読むだけ）。
  const pairing = host.newPairing()
  const paired = await runCli(binPath, ['pair', pairing.uri], { configDir: work, show: (line) => console.log(`    ${line}`) })
  assert(paired.code === 0, `CLI でのペアリングに失敗した: ${paired.stderr.trim()}`)
  console.log('paired (CLI)')

  // ── 1. 起動 + ホットキー ────────────────────────────────────
  await step('1. 起動（隠し）+ Alt+Space で窓が出る', async () => {
    guiProcess = launchGui(binPath, { configDir: work })
    await sleep(6000)
    if (!(await gui.alive())) {
      const logs = `${guiProcess.captured.stdout}${guiProcess.captured.stderr}`.trim()
      // Windows runner は OpenGL 1.1 しか無い。Mesa(llvmpipe) を隣に置いて 1 度だけ再試行する。
      if (/opengl/i.test(logs)) {
        show('launch failed', logs.split('\n').slice(-2).join(' '))
        const mesa = await installSoftwareGl()
        if (mesa.ok === true) {
          show('mesa', `${MESA_VERSION} の DLL を実行ファイルの隣に置いた: ${mesa.dlls.join(', ')}`)
          guiProcess = launchGui(binPath, { configDir: work })
          // llvmpipe の初期化は遅い。最初のフレームが出るまで待つ。
          await sleep(12000)
        } else {
          show('mesa', mesa.reason)
        }
      }
      if (!(await gui.alive())) {
        throw new Error(
          `GUI プロセスが起動していない（exit=${String(guiProcess.child.exitCode)} signal=${String(guiProcess.child.signalCode)}）: ` +
            (logs === '' ? '(標準出力・標準エラーは空)' : logs.slice(-1500)),
        )
      }
    }
    let before = await gui.window()
    show('window before hotkey', JSON.stringify(before))
    if (before.ok === false) {
      return { skip: true, reason: before.reason }
    }
    // 起動直後に見えている = ホットキーを登録できずに自分で出した可能性が高い。
    // 1 度だけ起動し直して、隠れた状態で立ち上がるか（＝登録できたか）を見る。
    let recovered = false
    if (before.visible === true) {
      show('launch', '起動直後から窓が見えている（ホットキー未登録の可能性）。1 度だけ起動し直す')
      await gui.kill()
      await sleep(2000)
      guiProcess = launchGui(binPath, { configDir: work })
      await sleep(12000)
      if (!(await gui.alive())) throw new Error('GUI を起動し直せなかった')
      before = await gui.window()
      show('window after relaunch', JSON.stringify(before))
      if (before.ok === false) return { skip: true, reason: before.reason }
    }
    if (before.visible === true) {
      // それでも可視なら、フォーカスを取って Escape で隠せるかを見る。
      await focusByClick()
      const escaped = await gui.key('escape')
      if (escaped.ok !== true) return { skip: true, reason: escaped.reason }
      await sleep(1500)
      if ((await gui.window()).visible === true) {
        return { skip: true, reason: '窓が可視のまま（ホットキーを登録できていない。Escape も効かない）' }
      }
      recovered = true
      show('note', '起動直後から見えていたので、Escape で隠してからホットキーを試す')
    }
    await screenshot('before-hotkey')
    // 1 回で出ないことがある（イベントループ初期化前の取りこぼし）ので、数回押す。
    let appeared
    for (let attempt = 1; attempt <= 3 && appeared === undefined; attempt += 1) {
      const hotkey = await gui.hotkey()
      if (hotkey.ok !== true) return { skip: true, reason: hotkey.reason }
      appeared = await waitFor(async () => {
        const window = await gui.window()
        return window.ok === true && window.visible === true ? window : undefined
      }, { timeoutMs: 7000, intervalMs: 500 })
      if (appeared === undefined && attempt < 3) {
        show('hotkey', `${attempt} 回目では出なかったのでもう一度押す`)
        await sleep(1500)
      }
    }
    await screenshot('after-hotkey')
    const logs = `${guiProcess?.captured.stdout ?? ''}${guiProcess?.captured.stderr ?? ''}`.trim()
    if (logs !== '') show('gui output', logs.slice(0, 2000))
    assert(appeared !== undefined, 'Alt+Space の後に窓が出てこない')
    return { detail: `window ${JSON.stringify(appeared.rect ?? {})}${recovered ? '（起動時から可視→隠して再表示）' : ''}` }
  })

  // ── 2. 入力して送信 ─────────────────────────────────────────
  await step('2. 入力して送信（模擬ホストが受信）', async () => {
    const text = 'e2e gui ping'
    // ホットキー段で窓が出なかった場合でも、残りの段は可視起動で確かめる。
    const current = await gui.window()
    if (current.ok === true && current.visible !== true) {
      show('note', '窓が隠れているので、可視起動（WIN_DEV_GUI_VISIBLE=1）で立ち上げ直して続ける')
      await gui.kill()
      await sleep(1500)
      guiProcess = launchGui(binPath, { configDir: work, env: { WIN_DEV_GUI_VISIBLE: '1' } })
      await sleep(12000)
      if (!(await gui.alive())) throw new Error('可視起動でも GUI が立ち上がらない')
    }
    const clicked = await focusByClick()
    if (clicked !== true) {
      const focus = await gui.focus()
      if (focus.ok !== true) return { skip: true, reason: focus.reason }
    }
    await sleep(800)
    const typed = await gui.typeText(text)
    if (typed.ok !== true) return { skip: true, reason: typed.reason }
    const entered = await gui.key('enter')
    if (entered.ok !== true) return { skip: true, reason: entered.reason }
    const received = await waitFor(() => host.sent().includes(text), { timeoutMs: 25_000, intervalMs: 500 })
    await sleep(2500)
    await screenshot('after-send')
    assert(received !== undefined, `模擬ホストが "${text}" を受信しない（入力が届いていない）`)
    return { detail: `host received "${text}"` }
  })

  // ── 3. 回答待ちカードに回答 ─────────────────────────────────
  await step('3. 回答待ちカードを出して回答', async () => {
    const before = host.answers().length
    host.askQuestion({ question: 'e2e から質問です。押して答えてください。', options: [{ label: 'はい' }] })
    show('card', 'ask_user 1 件を state.questions に置いた')
    // GUI の監視は 10 秒間隔で state を読む。
    await sleep(13_000)
    await screenshot('card')

    const answered = async () => host.answers().length > before

    // (a) キーボード: Tab でフォーカスを移してから Enter / Space
    for (const attempt of ['tab-enter', 'tab-space']) {
      await gui.key('tab')
      await sleep(300)
      await gui.key(attempt.endsWith('enter') ? 'enter' : 'space')
      if (await waitFor(answered, { timeoutMs: 2500, intervalMs: 250 })) {
        await sleep(1500)
        await screenshot('answered')
        return { detail: `answered via keyboard (${attempt})`, }
      }
    }

    // (b) 座標クリック: 窓の左上を基準に、カードのボタンがありそうな範囲を総当たりする。
    const origin = await windowOrigin()
    if (origin === undefined) return { skip: true, reason: '窓の位置が取れないのでクリックできない' }
    show('window origin', JSON.stringify(origin))
    for (const dy of [135, 150, 165, 180, 195]) {
      for (const dx of [25, 40, 55, 70]) {
        const click = await gui.click(origin.x + dx, origin.y + dy)
        if (click.ok !== true) return { skip: true, reason: click.reason }
        if (await waitFor(answered, { timeoutMs: 700, intervalMs: 200 })) {
          await sleep(1500)
          await screenshot('answered')
          return { detail: `answered via click (+${dx},+${dy})` }
        }
      }
    }
    await screenshot('card-unanswered')
    throw new Error('カードのボタンを押せなかった（キーボードもクリックも不発）')
  })

  // ── 4. 通知（参考） ─────────────────────────────────────────
  await step('4. 通知（隠している間の新着）', async () => {
    const hidden = await gui.key('escape')
    if (hidden.ok !== true) return { skip: true, reason: hidden.reason }
    await sleep(1200)
    host.postBotMessage('通知のテストです（GUI は隠れています）')
    show('host', '新着を 1 件積んだ。監視は 10 秒間隔。')
    await sleep(13_000)
    const shot = await screenshot('notify')
    assert(await gui.alive(), '通知の段で GUI プロセスが落ちた')
    return {
      detail:
        shot === undefined
          ? 'プロセスは生存（スクショは取れず）'
          : 'プロセスは生存。トーストの見た目はスクショで確認する（自動判定はしない）',
    }
  })
} catch (error) {
  console.error('')
  console.error(`GUI smoke harness error: ${error.stack ?? error}`)
  results.push({ name: 'harness', status: 'fail', detail: String(error.message ?? error), commands: [], output: [], screenshots: [], reason: '', ms: 0 })
} finally {
  const failed = summary()
  const payload = {
    binary: binPath,
    platform: process.platform,
    arch: process.arch,
    node: process.version,
    finishedAt: new Date().toISOString(),
    pass: results.filter((result) => result.status === 'pass').length,
    fail: results.filter((result) => result.status === 'fail').length,
    skip: results.filter((result) => result.status === 'skip').length,
    steps: results,
    screenshots: results.flatMap((result) => result.screenshots ?? []),
    host: host === undefined ? null : host.stats(),
    guiOutput: `${guiProcess?.captured.stdout ?? ''}${guiProcess?.captured.stderr ?? ''}`.slice(-4000),
  }
  try {
    writeFileSync(resultPath, `${JSON.stringify(payload, null, 2)}\n`)
    console.log(`result json: ${resultPath}`)
  } catch (error) {
    console.error(`could not write ${resultPath}: ${error.message}`)
  }
  await cleanup()
  process.exit(failed === 0 ? 0 : 1)
}
