#!/usr/bin/env node
// 更新試験用の配信ディレクトリを作る。
//
//   node e2e/lib/update-fixture.mjs <dir> <version> <platform> <bundle> <sig>
//
// 作るもの:
//   <dir>/<bundle 名>            … 正しい更新ファイル
//   <dir>/tampered-<bundle 名>   … 1 バイトだけ書き換えた更新ファイル（署名は正しいまま）
//   <dir>/latest.good.json       … 正しい version / signature / url
//   <dir>/latest.tampered.json   … 上と同じで url だけ tampered- を指す
//
// 試験側は latest.json をこの 2 つから差し替えて、署名検証の成否を見る。
// 本物の鍵で署名された .sig をそのまま使うので、鍵の値は扱わない。

import { copyFileSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'

const [dir, version, platform, bundle, sigFile] = process.argv.slice(2)
if (!dir || !version || !platform || !bundle || !sigFile) {
  console.error('usage: update-fixture.mjs <dir> <version> <platform> <bundle> <sig>')
  process.exit(2)
}

const name = basename(bundle)
const tamperedName = `tampered-${name}`
copyFileSync(bundle, join(dir, name))

const bytes = readFileSync(bundle)
const copy = Buffer.from(bytes)
// 真ん中の 1 バイトを反転する（署名の対象を確実に変える）
const index = Math.floor(copy.length / 2)
copy[index] = copy[index] ^ 0xff
writeFileSync(join(dir, tamperedName), copy)

const signature = readFileSync(sigFile, 'utf8').trim()
if (signature === '') {
  console.error(`empty signature: ${sigFile}`)
  process.exit(1)
}

const base = `http://127.0.0.1:${process.env.UPDATE_PORT || 8787}`
const manifest = (file) => ({
  version,
  notes: `Baton v${version}（更新試験）`,
  pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
  platforms: {
    [platform]: {
      signature,
      url: `${base}/${encodeURIComponent(file)}`,
    },
  },
})

// 版ごとに latest.<版>.good.json / latest.<版>.tampered.json を置く。
// 試験側が latest.json にコピーして配信を切り替える（1 つのサーバで複数版を扱う）。
writeFileSync(join(dir, `latest.${version}.good.json`), `${JSON.stringify(manifest(name), null, 2)}\n`)
writeFileSync(join(dir, `latest.${version}.tampered.json`), `${JSON.stringify(manifest(tamperedName), null, 2)}\n`)
console.log(`prepared ${dir}: ${name} + ${tamperedName} (${bytes.length} bytes) for ${platform} v${version}`)
