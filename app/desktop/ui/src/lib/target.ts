// 送信先の扱い（v0.6.2）。
//
// `@Bot名` で選んだ宛先は「今回の送信だけ」の一時的なもので、
// 送信が成功したら既定の送信先（default_bot）に戻す。
// 失敗したときは戻さない（同じ宛先で再送できるようにする）。

export type TargetSource = "mention" | "list" | "settings"

/** その操作が既定の送信先（default_bot）を永続化するか。 */
export function persistsDefault(source: TargetSource): boolean {
  // `@` の候補一覧から選ぶのは「今回の宛先」だけ。一覧の「送信先にする」と
  // 設定画面の「既定の送信先」は永続。
  return source !== "mention"
}

/** 送信が終わったあとの送信先。成功したときだけ既定へ戻す。 */
export function targetAfterSend(
  ok: boolean,
  current: string | null,
  defaultBot: string | null,
): string | null {
  if (!ok) return current
  return defaultBot
}
