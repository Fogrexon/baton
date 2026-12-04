/// 利用者に見せる文言。場面によって同じエラーでも案内を変える（Rust 側と対）。

export const TIMEOUT_MARKER = "did not answer in time"

/// ペアリング中に DS Bot が黙って切ったときの案内。
export const PAIRING_TIMEOUT_HINT =
  "DS Bot が応答しませんでした。QR コードが古い（5分で失効）か、一度使ったコードの可能性があります。DS Bot の 設定 → Connect → Phone で QR を出し直して、もう一度 pair してください。あわせて、DS Bot（ホスト）がリレーにつながっているかも確認してください。"

export function isTimeout(text: string): boolean {
  return text.includes(TIMEOUT_MARKER)
}

/** pair 中のタイムアウトだけ専用の案内にする。それ以外は元の文言のまま。 */
export function describeError(text: string, context: "pair" | "other"): string {
  return context === "pair" && isTimeout(text) ? PAIRING_TIMEOUT_HINT : text
}
