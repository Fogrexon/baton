// 送信してよいかの判定。既定の Bot をコードに持たないので、
// 送信先が決まっていない素の文は「どこにも送らない」。

const ACTION_PATTERN = /^(pair|status|update)(\s|$)/;
// `@Bot名 文` は入力自体が送信先を持つ（Rust 側の launcher が解釈する）。
const MENTION_PATTERN = /^@[^\s]+(\s|$)/;

export type SendDecision =
  | { ok: true }
  | { ok: false; reason: "no-target" };

export function decideSend(target: string | null, text: string): SendDecision {
  if (target !== null) return { ok: true }
  const trimmed = text.trim()
  // status / pair / update は送信先が要らない操作。
  if (ACTION_PATTERN.test(trimmed)) return { ok: true }
  // `@Bot名 文` は送信先を本文に書いている（Tab 補完の確定もこの形）。
  if (MENTION_PATTERN.test(trimmed)) return { ok: true }
  return { ok: false, reason: "no-target" }
}
