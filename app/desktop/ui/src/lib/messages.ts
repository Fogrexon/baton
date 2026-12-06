/// 利用者に見せる文言。場面によって同じエラーでも案内を変える（Rust 側と対）。
import i18n from "@/i18n"

export const TIMEOUT_MARKER = "did not answer in time"

/// ペアリング中に DS Bot が黙って切ったときの案内（現在の言語）。
export function pairingTimeoutHint(): string {
  return i18n.t("pairing.hint")
}

export function isTimeout(text: string): boolean {
  return text.includes(TIMEOUT_MARKER)
}

/** pair 中のタイムアウトだけ専用の案内にする。それ以外は元の文言のまま。 */
export function describeError(text: string, context: "pair" | "other"): string {
  return context === "pair" && isTimeout(text) ? pairingTimeoutHint() : text
}
