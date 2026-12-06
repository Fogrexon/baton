import { beforeAll, describe, expect, it } from "vitest"

import { i18n, setupI18n } from "@/i18n"
import { describeError, isTimeout, pairingTimeoutHint } from "./messages"

beforeAll(async () => {
  setupI18n()
  await i18n.changeLanguage("ja")
})

describe("describeError", () => {
  it("turns a pairing timeout into the long hint", () => {
    const error = "pairing failed: the Server did not answer in time"
    expect(isTimeout(error)).toBe(true)
    expect(describeError(error, "pair")).toBe(pairingTimeoutHint())
  })

  it("keeps the original message for other operations", () => {
    const error = "the Server did not answer in time"
    expect(describeError(error, "other")).toBe(error)
  })

  it("keeps non-timeout pairing errors as they are", () => {
    const error = "ペアリングに失敗しました: NOT_PAIRED"
    expect(describeError(error, "pair")).toBe(error)
  })

  it("does not double-wrap the hint", () => {
    expect(describeError(pairingTimeoutHint(), "pair")).toBe(pairingTimeoutHint())
  })

  it("mentions the QR expiry and the relay", () => {
    expect(pairingTimeoutHint()).toContain("5分")
    expect(pairingTimeoutHint()).toContain("設定 → Connect → Phone")
    expect(pairingTimeoutHint()).toContain("リレー")
  })
})
