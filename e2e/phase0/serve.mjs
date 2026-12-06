#!/usr/bin/env node
// Phase 0 の検証用: ディレクトリを localhost で配るだけの静的サーバ。
//
//   node e2e/phase0/serve.mjs <dir> <port>
//
// latest.json と更新ファイル（NSIS / .app.tar.gz）を置いたディレクトリをそのまま返す。

import { createServer } from 'node:http'
import { createReadStream, existsSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'

const [dir, portText] = process.argv.slice(2)
if (!dir || !portText) {
  console.error('usage: serve.mjs <dir> <port>')
  process.exit(2)
}
const root = resolve(dir)
const port = Number(portText)

createServer((request, response) => {
  const name = decodeURIComponent((request.url || '/').split('?')[0]).replace(/^\/+/, '')
  const path = join(root, name)
  if (!path.startsWith(root) || !existsSync(path) || !statSync(path).isFile()) {
    console.log(`404 ${request.url}`)
    response.writeHead(404, { 'content-type': 'text/plain' })
    response.end('not found')
    return
  }
  console.log(`200 ${request.url} (${statSync(path).size} bytes)`)
  response.writeHead(200, {
    'content-type': name.endsWith('.json') ? 'application/json' : 'application/octet-stream',
    'content-length': statSync(path).size,
  })
  createReadStream(path).pipe(response)
}).listen(port, '127.0.0.1', () => console.log(`serving ${root} on http://127.0.0.1:${port}`))
