// 送信してよいかの判定。既定の Bot をコードに持たないので、
// 送信先が決まっていない素の文は「どこにも送らない」。

const ACTION_PATTERN = /^(pair|status|update)(\s|$)/;

export type SendDecision =
  | { ok: true }
  | { ok: false; reason: "no-target" };

export function decideSend(target: string | null, text: string): SendDecision {
  if (target !== null) return { ok: true };
  // status / pair / update は送信先が要らない操作。
  if (ACTION_PATTERN.test(text.trim())) return { ok: true };
  return { ok: false, reason: "no-target" };
}
