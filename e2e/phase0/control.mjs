#!/usr/bin/env node
// Phase 0 の検証用: egui 版の制御チャネル（127.0.0.1:41791）に 1 コマンド送る。
//
//   node e2e/phase0/control.mjs state
//   node e2e/phase0/control.mjs autostart on
//   node e2e/phase0/control.mjs state --wait 90   # 応答が来るまで待つ
//
// 出力は応答 JSON をそのまま 1 行で出す（呼び側が jq などで読む）。

import { connect } from 'node:net'

const args = process.argv.slice(2)
const cmd = args[0]
const waitIndex = args.indexOf('--wait')
const waitSec = waitIndex >= 0 ? Number(args[waitIndex + 1] ?? '30') : 3
const arg = args[1] && !args[1].startsWith('--') ? args[1] : undefined
if (!cmd) {
  console.error('usage: control.mjs <cmd> [arg] [--wait seconds]')
  process.exit(2)
}

const deadline = Date.now() + waitSec * 1000

function attempt() {
  return new Promise((resolve) => {
    const socket = connect({ host: '127.0.0.1', port: 41791 })
    let buffer = ''
    let settled = false
    const done = (value) => {
      if (settled) return
      settled = true
      socket.destroy()
      resolve(value)
    }
    socket.setTimeout(2000)
    socket.on('connect', () => socket.write(`${JSON.stringify({ cmd, arg })}\n`))
    socket.on('data', (chunk) => {
      buffer += chunk.toString('utf8')
      const newline = buffer.indexOf('\n')
      if (newline >= 0) done(buffer.slice(0, newline))
    })
    socket.on('timeout', () => done(undefined))
    socket.on('error', () => done(undefined))
    socket.on('close', () => done(undefined))
  })
}

for (;;) {
  const reply = await attempt()
  if (reply !== undefined) {
    console.log(reply)
    process.exit(0)
  }
  if (Date.now() > deadline) {
    console.error('control channel did not answer')
    process.exit(1)
  }
  await new Promise((r) => setTimeout(r, 700))
}
