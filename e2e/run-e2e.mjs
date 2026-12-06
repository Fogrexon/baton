#!/usr/bin/env node
// win-dev 相互接続 E2E。1 本のプロセスで
//   ローカルリレー → 模擬ホスト(link.js HostLink) → 実バイナリ(win-dev)
// を繋ぎ、pair / status / send / NOT_PAIRED / QR / clipboard を順に確かめる。
//
// 使い方:
//   WIN_DEV_BIN=/path/to/win-dev node e2e/run-e2e.mjs
//   (Linux のクリップボード段まで見るなら xvfb-run -a node e2e/run-e2e.mjs、xclip が必要)
//
// 終了コード: 0 = 全段 pass（skip は許す）/ 1 = fail あり。

import { spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { startRelay } from './lib/relay.mjs'
import { fixedReply, startMockHost } from './lib/mock-host.mjs'
import { writePairingQr } from './lib/qr.mjs'
import { setClipboardDibv5, setClipboardImage } from './lib/clipboard.mjs'

const here = dirname(fileURLToPath(import.meta.url))
const binary = process.env.WIN_DEV_BIN
if (typeof binary !== 'string' || binary.trim() === '') {
  console.error('WIN_DEV_BIN is required (path to the win-dev binary for this OS)')
  process.exit(2)
}
const binPath = resolve(binary)

const work = mkdtempSync(join(tmpdir(), 'win-dev-e2e-'))
const resultPath = process.env.E2E_RESULT || join(process.cwd(), 'e2e-result.json')

const startedAt = new Date()
const logs = []
const log = (entry) => {
  logs.push({ at: new Date().toISOString(), ...entry })
}

/** 段の記録。pass / fail / skip のどれか。 */
const results = []
let current = null

function paint(text, color) {
  const codes = { red: 31, green: 32, yellow: 33, dim: 90, bold: 1 }
  return process.stdout.isTTY ? `\u001b[${codes[color] ?? 0}m${text}\u001b[0m` : text
}

function assert(condition, message) {
  if (!condition) throw new Error(message)
}

/** 途中の出力をそのまま出す（CI のログが証跡になる）。 */
function show(label, text) {
  if (current !== null) current.output.push({ label, text })
  const body = text.trimEnd()
  if (body === '') return
  for (const line of body.split('\n')) console.log(`    │ ${line}`)
}

function redact(text) {
  // ペアリングコードは有効な間だけの秘密。ログに残さない。
  return String(text).replace(/([?&]code=)[^&\s"']+/g, '$1<redacted>')
}

function runCli(args, { configDir, env = {}, timeoutMs = 120_000 } = {}) {
  const printable = redact([binPath, ...args].join(' '))
  console.log(`    $ ${printable}`)
  if (current !== null) current.commands.push(printable)
  return new Promise((resolvePromise) => {
    const child = spawn(binPath, args, {
      // 段 8/9 は日本語の案内文を確かめる。runner の LANG が en でも日本語になるよう固定する
      // （アプリの言語解決は 上書き → 設定 language → LC_ALL/LC_MESSAGES/LANG → 既定 ja）。
      env: { ...process.env, LANG: 'ja_JP.UTF-8', LC_ALL: 'ja_JP.UTF-8', WIN_DEV_CONFIG_DIR: configDir, ...env },
      stdio: ['ignore', 'pipe', 'pipe'],
    })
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
      resolvePromise({ code: -1, stdout, stderr: `${stderr}${error.message}`, timedOut })
    })
    child.on('close', (code) => {
      clearTimeout(timer)
      resolvePromise({ code, stdout, stderr, timedOut })
    })
  })
}

async function step(name, fn) {
  current = { name, status: 'running', commands: [], output: [], detail: '', reason: '' }
  const started = Date.now()
  console.log('')
  console.log(`── ${name} ${'─'.repeat(Math.max(0, 60 - name.length))}`)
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
    record = { ...current, status: 'fail', detail: error.message }
    console.log(`  ${paint('FAIL', 'red')}: ${record.detail}`)
  }
  record.startedAt = new Date(started).toISOString()
  record.ms = Date.now() - started
  results.push(record)
  current = null
  return record
}

function freshConfig(name) {
  const dir = join(work, `cfg-${name}`)
  mkdirSync(dir, { recursive: true })
  return dir
}

function expectPaired(run) {
  assert(run.timedOut !== true, 'コマンドが時間切れになった')
  assert(run.code === 0, `終了コードが ${run.code}（期待 0）。stderr: ${run.stderr.trim()}`)
  assert(/^paired$/m.test(run.stdout), `"paired" が出力に無い: ${run.stdout.trim()}`)
  assert(/bots:\s+3/m.test(run.stdout), `ペアリング直後の Bot 数が 3 でない:\n${run.stdout.trim()}`)
}

let relay
let host
let exiting = false

async function cleanup() {
  if (exiting) return
  exiting = true
  try {
    if (host !== undefined) await host.stop()
  } catch {
    /* 停止の失敗は結果に影響させない */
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
  console.log(`win-dev E2E — binary: ${binPath}`)
  console.log(`platform: ${process.platform} ${process.arch} / node ${process.version}`)
  const versionRun = await new Promise((resolvePromise) => {
    const child = spawn(binPath, ['--version'], { stdio: ['ignore', 'pipe', 'pipe'] })
    let stdout = ''
    child.stdout.on('data', (data) => (stdout += data.toString('utf8')))
    child.on('error', () => resolvePromise('<実行できない>'))
    child.on('close', () => resolvePromise(stdout.trim()))
  })
  console.log(`version: ${versionRun}`)

  relay = await startRelay({ log })
  console.log(`relay: ${relay.url}`)
  host = await startMockHost({ relayUrl: relay.url, log })
  console.log(`mock host: ${host.stats().deviceId}`)

  // ── 1. pair ────────────────────────────────────────────────
  let pairedConfig
  let firstUri
  await step('1. pair (dsbot:// URI)', async () => {
    const pairing = host.newPairing()
    firstUri = pairing.uri
    show('pairing uri', redact(pairing.uri))
    pairedConfig = freshConfig('paired')
    const run = await runCli(['pair', pairing.uri], { configDir: pairedConfig })
    show('stdout', run.stdout)
    show('stderr', run.stderr)
    expectPaired(run)
    return { detail: 'paired, bots: 3' }
  })

  // ── 2. status ──────────────────────────────────────────────
  await step('2. status (Bot 3 体の一致)', async () => {
    assert(pairedConfig !== undefined, 'ペアリングが成立していないので status を試せない')
    const run = await runCli(['status'], { configDir: pairedConfig })
    show('stdout', run.stdout)
    show('stderr', run.stderr)
    assert(run.code === 0, `終了コードが ${run.code}（期待 0）`)
    assert(/^connected$/m.test(run.stdout), '"connected" が無い')
    assert(/bots \(3\):/.test(run.stdout), 'Bot 一覧が 3 体になっていない')
    for (const name of ['総指揮', '秘書', 'pilot']) {
      assert(run.stdout.includes(name), `Bot ${name} が一覧に無い`)
    }
    assert(/mock-host/.test(run.stdout), 'ホスト名 mock-host が出ていない')
    return { detail: '3 Bots (総指揮 / 秘書 / pilot)' }
  })

  // ── 3. send + 固定返信 ─────────────────────────────────────
  await step('3. send --to 総指揮 (固定返信の受信)', async () => {
    assert(pairedConfig !== undefined, 'ペアリングが成立していないので send を試せない')
    const text = 'e2e ping'
    const run = await runCli(['send', '--to', '総指揮', '--timeout', '60', text], {
      configDir: pairedConfig,
    })
    show('stdout', run.stdout)
    show('stderr', run.stderr)
    assert(run.code === 0, `終了コードが ${run.code}（期待 0）`)
    assert(/sent to 総指揮/.test(run.stdout), '送信の表示が無い')
    assert(/--- reply ---/.test(run.stdout), '返信ブロックが無い')
    const expected = fixedReply(text)
    assert(run.stdout.includes(expected), `固定返信と一致しない（期待 "${expected}"）`)
    assert(host.sent().includes(text), '模擬ホストに届いていない')
    return { detail: `reply: ${expected}` }
  })

  // ── 4. 未ペア鍵 → NOT_PAIRED ───────────────────────────────
  await step('4. 未ペア鍵は NOT_PAIRED で拒否', async () => {
    assert(firstUri !== undefined, 'ペアリング URI が無い')
    // 新しい端末（別の鍵）で、コードだけ間違えた URI を使う = 未登録の鍵。
    const wrong = firstUri.replace(/([?&]code=)[^&]*/, '$1e2e-wrong-code')
    const unpairedConfig = freshConfig('unpaired')
    const run = await runCli(['pair', wrong], { configDir: unpairedConfig, timeoutMs: 60_000 })
    show('stderr', run.stderr)
    show('stdout', run.stdout)
    assert(run.code !== 0, '未ペアなのに成功してしまった')
    const combined = `${run.stdout}\n${run.stderr}`
    assert(/NOT_PAIRED/.test(combined), `NOT_PAIRED で拒否されていない:\n${combined.trim()}`)
    return { detail: 'NOT_PAIRED で拒否' }
  })

  // ── 5. QR (pair --qr <png>) ────────────────────────────────
  await step('5. QR 画像から pair --qr', async () => {
    const pairing = host.newPairing()
    const png = join(work, 'pair-qr.png')
    await writePairingQr(pairing.uri, png)
    show('qr', png)
    const configDir = freshConfig('qr')
    const run = await runCli(['pair', '--qr', png], { configDir })
    show('stdout', run.stdout)
    show('stderr', run.stderr)
    expectPaired(run)
    return { detail: `qr -> ${png}` }
  })

  // ── 6. clipboard (pair --clipboard) ────────────────────────
  await step('6. クリップボード画像から pair --clipboard', async () => {
    const pairing = host.newPairing()
    const png = join(work, 'pair-clipboard.png')
    await writePairingQr(pairing.uri, png)
    const clipboard = await setClipboardImage(png)
    if (clipboard.ok !== true) {
      return { skip: true, reason: clipboard.reason }
    }
    show('clipboard targets', (clipboard.targets ?? []).join(' '))
    const configDir = freshConfig('clipboard')
    try {
      const run = await runCli(['pair', '--clipboard'], { configDir })
      show('stdout', run.stdout)
      show('stderr', run.stderr)
      expectPaired(run)
      return { detail: 'clipboard -> paired' }
    } finally {
      clipboard.release?.()
    }
  })

  // ── 8. pair が時間切れ → QR の出し直しを促す案内 ───────────
  // 本物の DS Bot は「受付中に誤ったコード」だと拒否フレームを返さずトンネルを切る。
  // 模擬ホストも同じ動き（link.js の authorize が false → dropTunnel）なので、そのまま再現できる。
  await step('8. 誤ったコードの pair は案内つきで失敗', async () => {
    // 本番のリレー越しでは拒否フレームが届かず、ホストは黙る（W201 の実測）。
    host.silentWrongCode(true)
    try {
      const pairing = host.newPairing()
      const wrong = pairing.uri.replace(/([?&]code=)[^&]*/, '$1e2e-stale-code')
      const configDir = freshConfig('stale')
      const started = Date.now()
      const run = await runCli(['pair', wrong], { configDir, timeoutMs: 60_000 })
      const ms = Date.now() - started
      show('stdout', run.stdout)
      show('stderr', run.stderr)
      const combined = `${run.stdout}\n${run.stderr}`
      assert(run.code !== 0, '誤ったコードなのに成功してしまった')
      assert(ms < 15_000, `15 秒以内に終わらない（${ms}ms）`)
      assert(combined.includes('QR コードが古い'), '案内文（QR コードが古い…）が無い')
      assert(combined.includes('設定 → Connect → Phone'), '案内文（設定 → Connect → Phone）が無い')
      return { detail: `${ms}ms で失敗、案内つき` }
    } finally {
      host.silentWrongCode(false)
    }
  })

  // ── 9. send の時間切れは従来の文言のまま（回帰） ─────────
  await step('9. send の時間切れは案内を出さない（回帰）', async () => {
    assert(pairedConfig !== undefined, 'ペアリングが成立していない')
    host.stallHandshake(true)
    try {
      const started = Date.now()
      const run = await runCli(['send', '--to', '総指揮', '--timeout', '10', 'e2e stall'], {
        configDir: pairedConfig,
        timeoutMs: 90_000,
      })
      const ms = Date.now() - started
      show('stdout', run.stdout)
      show('stderr', run.stderr)
      const combined = `${run.stdout}\n${run.stderr}`
      assert(run.code !== 0, '時間切れなのに成功してしまった')
      assert(/did not answer in time/.test(combined), 'タイムアウトの文言が従来と違う')
      assert(!combined.includes('QR コードが古い'), 'send なのに案内文が出た')
      assert(!combined.includes('設定 → Connect → Phone'), 'send なのに案内文が出た')
      return { detail: `${ms}ms で失敗、従来の文言のみ` }
    } finally {
      host.stallHandshake(false)
    }
  })

  // ── 10. 小さい QR（192px のスクショ相当）──
  // Windows 実機で失敗した画像と同じ性質（1 マス 3px 未満）の固定データを `pair --qr` に渡す。
  // 今のアプリは前処理なしで rqrr にかけるので読めない。2 倍に拡大すると読める（e2e/fixtures/README.md）。
  await step('10. 小さい QR を pair --qr で読む', async () => {
    const fixture = fileURLToPath(new URL('./fixtures/small-qr-192.png', import.meta.url))
    const configDir = freshConfig('small-qr')
    const run = await runCli(['pair', '--qr', fixture], { configDir, timeoutMs: 60_000 })
    show('stdout', run.stdout)
    show('stderr', run.stderr)
    const combined = `${run.stdout}\n${run.stderr}`
    assert(
      !combined.includes('QR コードが見つかりません'),
      '小さい QR を読めていない（前処理なしの rqrr が失敗）',
    )
    // 固定データの server は 127.0.0.1:1（どこにも繋がらない）ので、復号できれば接続で失敗する。
    assert(run.code !== 0, 'ダミーの server に繋がってしまった')
    return { detail: '復号できた（接続先が無いので pair 自体は失敗）' }
  })

  // ── 11. Windows: CF_DIBV5 のクリップボード ──────────────
  // Win+Shift+S の切り取りは CF_DIBV5 を置く。PowerShell の SetImage（CF_BITMAP）ではなく
  // DIBV5 を直接置いて、arboard の読み込み（向き・alpha）を確かめる。
  await step('11. Windows: CF_DIBV5 の画像から pair --clipboard', async () => {
    if (process.platform !== 'win32') {
      return { skip: true, reason: 'CF_DIBV5 は Windows 専用（Win+Shift+S の形式）' }
    }
    const fixture = fileURLToPath(new URL('./fixtures/small-qr-192.png', import.meta.url))
    const placed = await setClipboardDibv5(fixture)
    if (placed.ok !== true) return { skip: true, reason: placed.reason }
    try {
      const configDir = freshConfig('dibv5')
      const run = await runCli(['pair', '--clipboard'], { configDir, timeoutMs: 60_000 })
      show('stdout', run.stdout)
      show('stderr', run.stderr)
      const combined = `${run.stdout}\n${run.stderr}`
      assert(
        !combined.includes('クリップボードに画像がありません'),
        `DIBV5 を画像として読めていない（${placed.readback ?? 'readback 不明'}）`,
      )
      assert(!combined.includes('QR コードが見つかりません'), 'DIBV5 経由の小さい QR を読めていない')
      assert(run.code !== 0, 'ダミーの server に繋がってしまった')
      return { detail: 'DIBV5 として読め、QR も復号できた（接続先が無いので pair は失敗）' }
    } finally {
      placed.release?.()
    }
  })
} catch (error) {
  console.error('')
  console.error(`E2E harness error: ${error.stack ?? error}`)
  results.push({
    name: 'harness',
    status: 'fail',
    detail: String(error.message ?? error),
    commands: [],
    output: [],
    reason: '',
    ms: 0,
  })
} finally {
  const failed = summary()
  const payload = {
    binary: binPath,
    platform: process.platform,
    arch: process.arch,
    node: process.version,
    startedAt: startedAt.toISOString(),
    finishedAt: new Date().toISOString(),
    pass: results.filter((result) => result.status === 'pass').length,
    fail: results.filter((result) => result.status === 'fail').length,
    skip: results.filter((result) => result.status === 'skip').length,
    steps: results,
    host: host === undefined ? null : host.stats(),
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
