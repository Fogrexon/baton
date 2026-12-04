import { describe, expect, it } from "vitest"

import { PAIRING_TIMEOUT_HINT, describeError, isTimeout } from "./messages"

describe("describeError", () => {
  it("turns a pairing timeout into the long hint", () => {
    const error = "pairing failed: the Server did not answer in time"
    expect(isTimeout(error)).toBe(true)
    expect(describeError(error, "pair")).toBe(PAIRING_TIMEOUT_HINT)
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
    expect(describeError(PAIRING_TIMEOUT_HINT, "pair")).toBe(PAIRING_TIMEOUT_HINT)
  })

  it("mentions the QR expiry and the relay", () => {
    expect(PAIRING_TIMEOUT_HINT).toContain("5分")
    expect(PAIRING_TIMEOUT_HINT).toContain("設定 → Connect → Phone")
    expect(PAIRING_TIMEOUT_HINT).toContain("リレー")
  })
})
