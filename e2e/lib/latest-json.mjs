#!/usr/bin/env node
// 自動更新のマニフェスト（latest.json）を dist/ から作る・検査する。
//
//   node e2e/lib/latest-json.mjs write  <dist> <version>
//   node e2e/lib/latest-json.mjs verify <dist> <version>
//
// signature は各 .sig の中身をそのまま入れる（改変しない）。url はこのリポジトリの
// Release のダウンロード URL。macOS は universal の app.tar.gz を aarch64 / x86_64 の
// 両方に指す。Release を出す前に、書いた内容と .sig が一致することを verify で確かめる。

import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const REPO = 'Fogrexon/baton'

const [command, dist, version] = process.argv.slice(2)
if (!['write', 'verify'].includes(command) || !dist || !version) {
  console.error('usage: latest-json.mjs <write|verify> <dist> <version>')
  process.exit(2)
}

const files = {
  'windows-x86_64': { sig: `Baton_${version}_x64-setup.exe.sig`, file: `Baton_${version}_x64-setup.exe` },
  'linux-x86_64': { sig: `Baton_${version}_amd64.AppImage.sig`, file: `Baton_${version}_amd64.AppImage` },
  'darwin-aarch64': { sig: 'Baton.app.tar.gz.sig', file: 'Baton.app.tar.gz' },
  'darwin-x86_64': { sig: 'Baton.app.tar.gz.sig', file: 'Baton.app.tar.gz' },
}

function signature(name) {
  const text = readFileSync(join(dist, name), 'utf8').trim()
  if (text === '') throw new Error(`empty signature file: ${name}`)
  return text
}

/** CHANGELOG の該当版の節。無ければ版だけ。 */
function notes() {
  try {
    const changelog = readFileSync('CHANGELOG.md', 'utf8')
    const match = new RegExp(`^## ${version.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?:[^\\n]*)\\n([\\s\\S]*?)(?=^## |\\Z)`, 'm').exec(
      changelog,
    )
    const body = match?.[1]?.trim()
    if (body) return body
  } catch {
    /* CHANGELOG が無くても出す */
  }
  return `Baton v${version}`
}

function manifest() {
  const base = `https://github.com/${REPO}/releases/download/v${version}`
  const platforms = {}
  for (const [platform, entry] of Object.entries(files)) {
    platforms[platform] = {
      signature: signature(entry.sig),
      url: `${base}/${entry.file}`,
    }
  }
  return {
    version,
    notes: notes(),
    pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
    platforms,
  }
}

if (command === 'write') {
  const value = manifest()
  writeFileSync(join(dist, 'latest.json'), `${JSON.stringify(value, null, 2)}\n`, 'utf8')
  console.log(JSON.stringify(value, null, 2))
} else {
  const actual = JSON.parse(readFileSync(join(dist, 'latest.json'), 'utf8'))
  if (actual.version !== version) throw new Error(`version ${actual.version} != ${version}`)
  const expected = Object.keys(files).sort()
  const got = Object.keys(actual.platforms ?? {}).sort()
  if (expected.join() !== got.join()) throw new Error(`platforms ${got.join()} != ${expected.join()}`)
  for (const [platform, entry] of Object.entries(files)) {
    const expectedSignature = signature(entry.sig)
    if (actual.platforms[platform].signature !== expectedSignature) {
      throw new Error(`signature mismatch for ${platform} (${entry.sig})`)
    }
    const url = actual.platforms[platform].url
    if (!url.startsWith(`https://github.com/${REPO}/releases/download/v${version}/`)) {
      throw new Error(`unexpected url for ${platform}: ${url}`)
    }
    console.log(`OK ${platform}: ${url} <- ${entry.sig}`)
  }
  console.log('OK: latest.json matches every .sig')
}
