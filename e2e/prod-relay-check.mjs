#!/usr/bin/env node
// 本番リレー経路の疎通試験。
//
//   アプリ/CLI ──wss──> relay.fogrex.work (Cloudflare Tunnel → dsh-gw の Caddy → dsh-relay.mvm:8101)
//
// 模擬ホスト（e2e/lib/mock-host.mjs の HostLink）を本番リレーに繋ぎ、同じ Pod の中の CLI で
// pair → status → send（固定返信の受信）まで通す。続けて、未ペア鍵・秘密なし・誤った秘密が
// 弾かれることを確かめる。
//
// 秘密は環境変数 WIN_DEV_PROD_RELAY_URL（wss://relay.fogrex.work/<secret>/v1/link）で受け取り、
// 出力・証跡・ログには必ず *** に伏せる。本物の DS Bot には繋がない（模擬ホストの鍵は Pod 内生成）。
//
// 使い方:
//   WIN_DEV_PROD_RELAY_URL='wss://relay.fogrex.work/<secret>/v1/link' \
//   WIN_DEV_BIN=/path/to/win-dev-linux-x86_64 node e2e/prod-relay-check.mjs

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { WebSocket } from 'ws'

import { fixedReply, startMockHost } from './lib/mock-host.mjs'
import { run, runCli, sleep } from './lib/proc.mjs'

const relayUrl = process.env.WIN_DEV_PROD_RELAY_URL
if (typeof relayUrl !== 'string' || !/^wss:\/\//.test(relayUrl)) {
  console.error('WIN_DEV_PROD_RELAY_URL (wss://relay.fogrex.work/<secret>/v1/link) が必要')
  process.exit(2)
}
const binPath = process.env.WIN_DEV_BIN
if (typeof binPath !== 'string' || binPath.trim() === '') {
  console.error('WIN_DEV_BIN が必要')
  process.exit(2)
}

// ── 秘密の伏せ字 ───────────────────────────────────────────
const parts = new URL(relayUrl.replace(/^wss:/, 'https:'))
const secret = parts.pathname.split('/').filter(Boolean)[0] ?? ''
const origin = `wss://${parts.host}`
const originHttp = `https://${parts.host}`
function redact(text) {
  let out = String(text)
  if (secret !== '') out = out.split(secret).join('***')
  return out
}
const show = (label, text) => {
  const body = redact(text).trimEnd()
  if (body === '') return
  for (const line of body.split('\n')) console.log(`    │ ${label}: ${line}`)
}

const shots = process.env.OUT_DIR || join(process.cwd(), 'relay-prod')
mkdirSync(shots, { recursive: true })
const resultPath = join(shots, 'relay-prod-result.json')
const work = mkdtempSync(join(tmpdir(), 'win-dev-prodrelay-'))

const results = []
const assert = (condition, message) => {
  if (!condition) throw new Error(message)
}

async function step(name, fn) {
  const started = Date.now()
  console.log('')
  console.log(`── ${name} ${'─'.repeat(Math.max(0, 50 - name.length))}`)
  try {
    const outcome = (await fn()) ?? {}
    if (outcome.skip === true) {
      console.log(`  SKIP: ${outcome.reason}`)
      results.push({ name, status: 'skip', detail: outcome.reason ?? '', ms: Date.now() - started })
    } else {
      console.log(`  PASS${outcome.detail ? `: ${redact(outcome.detail)}` : ''}`)
      results.push({ name, status: 'pass', detail: outcome.detail ?? '', ms: Date.now() - started })
    }
  } catch (error) {
    console.log(`  FAIL: ${redact(error.message ?? error)}`)
    results.push({ name, status: 'fail', detail: String(error.message ?? error), ms: Date.now() - started })
  }
}

/** WebSocket のハンドシェイクだけ試す（秘密は伏せる）。 */
async function probe(label, url, timeoutMs = 20_000) {
  const started = Date.now()
  const outcome = await new Promise((resolvePromise) => {
    const socket = new WebSocket(url, { handshakeTimeout: timeoutMs })
    const timer = setTimeout(() => {
      try {
        socket.terminate()
      } catch {
        /* 無視 */
      }
      resolvePromise({ ok: false, reason: 'timeout' })
    }, timeoutMs)
    socket.on('open', () => {
      clearTimeout(timer)
      socket.close()
      resolvePromise({ ok: true })
    })
    socket.on('error', (error) => {
      clearTimeout(timer)
      resolvePromise({ ok: false, reason: String(error.message ?? error) })
    })
  })
  const ms = Date.now() - started
  show(label, `${outcome.ok ? 'open（101）' : `拒否: ${outcome.reason}`} / ${ms}ms / ${redact(url)}`)
  return { ...outcome, ms }
}

let host
try {
  console.log(`prod relay check — cli: ${binPath}`)
  console.log(`relay: ${redact(relayUrl)}`)
  const version = await runCli(binPath, ['--version'], { timeoutMs: 60_000 })
  console.log(`cli version: ${version.stdout.trim() || version.stderr.trim()}`)

  // ── 0. DNS / TLS / リレーの入口（curl で 101 まで） ───────
  await step('0. DNS / TLS / Caddy の 101', async () => {
    const safe = originHttp
    const timing = await run('curl', [
      '-sS',
      '-o',
      '/dev/null',
      '-m',
      '20',
      '-w',
      'dns=%{time_namelookup} connect=%{time_connect} tls=%{time_appconnect} total=%{time_total} http=%{http_code}',
      `${safe}/`,
    ])
    show('https /', `${timing.stdout.trim()}`)
    assert(timing.code === 0, `curl が失敗: ${timing.stderr.trim()}`)
    // 101（Switching Protocols）そのものは段 1 の HostLink online で確認する（curl は wss を話せない）。
    return { detail: `dns/tls ok, http=${timing.stdout.trim()}` }
  })

  // ── 1. 模擬ホストを本番リレーに繋ぐ ─────────────────────
  await step('1. 模擬ホスト（HostLink）が本番リレーに online', async () => {
    const started = Date.now()
    host = await Promise.race([
      startMockHost({ relayUrl, log: (entry) => console.log(`    │ host ${JSON.stringify(entry)}`) }),
      sleep(45_000).then(() => undefined),
    ])
    assert(host !== undefined, '模擬ホストが 45 秒以内に online にならない')
    show('online', `${Date.now() - started}ms / deviceId=${host.deviceId.slice(0, 12)}…`)
    return { detail: `${Date.now() - started}ms で online` }
  })

  // ── 2. pair ────────────────────────────────────────────
  let pairedConfig
  let firstUri
  await step('2. pair（本番リレー経由のペアリング）', async () => {
    const pairing = host.newPairing()
    firstUri = pairing.uri
    show('pairing uri', pairing.uri)
    pairedConfig = join(work, 'paired')
    const started = Date.now()
    const result = await runCli(binPath, ['pair', pairing.uri], { configDir: pairedConfig, timeoutMs: 90_000 })
    show('pair', `${Date.now() - started}ms\n${result.stdout}${result.stderr}`)
    assert(result.code === 0, `pair が失敗（exit ${result.code}）`)
    assert(/paired|接続|ok/i.test(`${result.stdout}${result.stderr}`), 'pair の成功表示が無い')
    return { detail: `${Date.now() - started}ms で paired` }
  })

  // ── 3. status ──────────────────────────────────────────
  await step('3. status（Bot 3 体）', async () => {
    assert(pairedConfig !== undefined, 'ペアリングが成立していない')
    const started = Date.now()
    const result = await runCli(binPath, ['status'], { configDir: pairedConfig, timeoutMs: 90_000 })
    show('status', `${Date.now() - started}ms\n${result.stdout}${result.stderr}`)
    assert(result.code === 0, `status が失敗（exit ${result.code}）`)
    assert(/^connected$/m.test(result.stdout), '"connected" が無い')
    assert(/bots \(3\):/.test(result.stdout), 'Bot が 3 体になっていない')
    for (const name of ['総指揮', '秘書', 'pilot']) {
      assert(result.stdout.includes(name), `Bot ${name} が一覧に無い`)
    }
    return { detail: 'connected / bots (3)' }
  })

  // ── 4. send + 固定返信 ─────────────────────────────────
  await step('4. send --to 総指揮（固定返信の受信）', async () => {
    assert(pairedConfig !== undefined, 'ペアリングが成立していない')
    const text = 'prod relay ping'
    const started = Date.now()
    const result = await runCli(binPath, ['send', '--to', '総指揮', '--timeout', '60', text], {
      configDir: pairedConfig,
      timeoutMs: 120_000,
    })
    show('send', `${Date.now() - started}ms\n${result.stdout}${result.stderr}`)
    assert(result.code === 0, `send が失敗（exit ${result.code}）`)
    assert(result.stdout.includes(fixedReply(text)), `固定返信と一致しない（期待 "${fixedReply(text)}"）`)
    assert(host.sent().includes(text), '模擬ホストに届いていない')
    return { detail: `reply: ${fixedReply(text)}` }
  })

  // ── 5. 未ペア鍵 → NOT_PAIRED ───────────────────────────
  // 段 2 で使い切った（open な pairing が無い）コードを、別の鍵で使う = 未ペアの端末。
  await step('5. 未ペア鍵は NOT_PAIRED で拒否', async () => {
    assert(firstUri !== undefined, 'ペアリング URI が無い')
    const wrong = firstUri.replace(/([?&]code=)[^&]*/, '$1prod-wrong-code')
    const configDir = join(work, 'unpaired')
    const result = await runCli(binPath, ['pair', wrong], { configDir, timeoutMs: 90_000 })
    show('unpaired', `exit=${result.code}\n${result.stdout}${result.stderr}`)
    assert(result.code !== 0, '未ペアなのに成功してしまった')
    assert(/NOT_PAIRED/.test(`${result.stdout}${result.stderr}`), 'NOT_PAIRED で拒否されていない')
    return { detail: 'NOT_PAIRED' }
  })

  // ── 5b. 参考: pairing が開いている最中の誤ったコード ────────
  // ホストは admits（トンネル開通）を「pairing が開いているか」だけで判定し、コードの照合は
  // Noise ハンドシェイク後の authorize で行う。外れた場合ホストはトンネルを黙って落とすので、
  // クライアントは NOT_PAIRED を受け取らずタイムアウトする（配布物の挙動。合否には数えない）。
  await step('5b. 参考: 開いた pairing に誤ったコード', async () => {
    const pairing = host.newPairing()
    const wrong = pairing.uri.replace(/([?&]code=)[^&]*/, '$1prod-wrong-code-2')
    const configDir = join(work, 'wrong-code')
    const started = Date.now()
    const result = await runCli(binPath, ['pair', wrong], { configDir, timeoutMs: 90_000 })
    const ms = Date.now() - started
    const combined = `${result.stdout}${result.stderr}`
    show('wrong code', `exit=${result.code} ${ms}ms\n${combined}`)
    const code = /NOT_PAIRED/.test(combined) ? 'NOT_PAIRED' : /did not answer in time/.test(combined) ? 'timeout' : 'other'
    return { detail: `${code}（${ms}ms, exit=${result.code}）` }
  })

  // ── 6. 秘密なし → 拒否 ─────────────────────────────────
  await step('6. 秘密なしの URL は拒否', async () => {
    const outcome = await probe('wss /v1/link', `${origin}/v1/link`)
    assert(outcome.ok === false, '秘密なしで WebSocket が開いてしまった')
    return { detail: `拒否（${outcome.reason}）` }
  })

  // ── 7. 誤った秘密 → 拒否 ───────────────────────────────
  await step('7. 誤った秘密の URL は拒否', async () => {
    const bogus = Array.from({ length: 32 }, () => 'abcdefghijklmnopqrstuvwxyz0123456789'[Math.floor(Math.random() * 36)]).join('')
    const outcome = await probe('wss /<wrong>/v1/link', `${origin}/${bogus}/v1/link`)
    assert(outcome.ok === false, '誤った秘密で WebSocket が開いてしまった')
    return { detail: `拒否（${outcome.reason}）` }
  })
} catch (error) {
  console.error('')
  console.error(`prod relay harness error: ${redact(error.stack ?? error)}`)
  results.push({ name: 'harness', status: 'fail', detail: String(error.message ?? error), ms: 0 })
} finally {
  const failed = results.filter((r) => r.status === 'fail').length
  const skipped = results.filter((r) => r.status === 'skip').length
  console.log('')
  console.log('=== 合否 ===')
  for (const result of results) {
    console.log(`  ${result.name.padEnd(38)} ${result.status.toUpperCase()}  ${redact(result.detail).slice(0, 160)}`)
  }
  console.log('')
  console.log(`pass=${results.filter((r) => r.status === 'pass').length} fail=${failed} skip=${skipped}`)
  const payload = {
    relay: redact(relayUrl),
    origin,
    cli: binPath,
    finishedAt: new Date().toISOString(),
    results: results.map((r) => ({ ...r, detail: redact(r.detail) })),
    host: host?.stats?.(),
  }
  try {
    writeFileSync(resultPath, `${JSON.stringify(payload, null, 2)}\n`)
    console.log(`result json: ${resultPath}`)
  } catch (error) {
    console.error(`could not write ${resultPath}: ${error.message}`)
  }
  try {
    await host?.stop()
  } catch {
    /* 無視 */
  }
  rmSync(work, { recursive: true, force: true })
  process.exit(failed === 0 ? 0 : 1)
}
