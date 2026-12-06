// `@Bot名` の Tab 補完（v0.6.2）。
//
// 仕様:
// - 候補が 1 件 → その名前で確定する（`@` は残し、末尾に空白を足して本文を打てるようにする）
// - 候補が複数 → 共通の前方一致まで伸ばす。伸ばせなければ Tab のたびに候補を切り替える
// - 候補が 0 件 / `@` が無い → null（呼び側は Tab の既定動作を止めない）
//
// `@名 文` の `名` は送信先として扱う（Rust 側の launcher が解釈する）。

export type MentionCycle = { base: string; index: number }

export type MentionCompletion = {
  /** 入力欄に入れる新しい値。 */
  value: string
  /** 続けて Tab を押したときの巡回状態（確定したら null）。 */
  cycle: MentionCycle | null
  /** 1 件に確定したときの Bot 名（呼び側が `default_bot` に保存する）。 */
  saveDefaultBot?: string
}

/** 入力の先頭が `@` で、まだ空白が入っていないときだけ補完の対象にする。 */
export function mentionPrefix(input: string): string | null {
  if (!input.startsWith("@")) return null
  const rest = input.slice(1)
  if (/\s/.test(rest)) return null
  return rest
}

/** 入力に書かれた送信先（`@名 文` の `名`）。 */
export function mentionTarget(input: string): string | null {
  const match = /^@(\S+)\s/.exec(input)
  return match ? match[1] : null
}

/** 候補（部分一致。`App.tsx` の一覧と同じ規則）。 */
export function mentionCandidates(bots: string[], prefix: string): string[] {
  const needle = prefix.trim().toLowerCase()
  return bots.filter((name) => name.toLowerCase().includes(needle))
}

/** 候補の共通の前方一致（大文字小文字は区別しない）。 */
function commonPrefix(names: string[]): string {
  if (names.length === 0) return ""
  let prefix = names[0]
  for (const name of names.slice(1)) {
    let index = 0
    while (
      index < prefix.length &&
      index < name.length &&
      prefix[index].toLowerCase() === name[index].toLowerCase()
    ) {
      index += 1
    }
    prefix = prefix.slice(0, index)
  }
  return prefix
}

/**
 * Tab を押したときの結果。null なら「何もしない」（既定の Tab を奪わない）。
 *
 * `cycle` は呼び側が保持する。同じ接頭辞で候補を巡回しているあいだは
 * `base`（巡回を始めたときの入力）を使うので、`@候補名` に置き換えても
 * 次の Tab で別の候補に進める。
 */
export function completeMention(
  input: string,
  bots: string[],
  cycle: MentionCycle | null,
): MentionCompletion | null {
  const prefix = cycle ? cycle.base : mentionPrefix(input)
  if (prefix === null) return null
  const candidates = mentionCandidates(bots, prefix)
  if (candidates.length === 0) return null
  if (candidates.length === 1) {
    return { value: `@${candidates[0]} `, cycle: null, saveDefaultBot: candidates[0] }
  }
  if (cycle) {
    const index = (cycle.index + 1) % candidates.length
    return { value: `@${candidates[index]}`, cycle: { base: cycle.base, index } }
  }
  const common = commonPrefix(candidates)
  if (common.length > prefix.length) {
    return { value: `@${common}`, cycle: null }
  }
  return { value: `@${candidates[0]}`, cycle: { base: prefix, index: 0 } }
}
