import { describe, expect, it } from "vitest"

import { persistsDefault, targetAfterSend } from "./target"

describe("targetAfterSend", () => {
  it("returns to the configured default after a successful send", () => {
    expect(targetAfterSend(true, "秘書", "総指揮")).toBe("総指揮")
  })

  it("keeps the target when the send failed", () => {
    expect(targetAfterSend(false, "秘書", "総指揮")).toBe("秘書")
  })

  it("returns to no target when no default is configured", () => {
    expect(targetAfterSend(true, "秘書", null)).toBeNull()
  })

  it("is a no-op when the temporary target was the default already", () => {
    expect(targetAfterSend(true, "総指揮", "総指揮")).toBe("総指揮")
  })
})

describe("persistsDefault", () => {
  it("only the list and the settings save the default bot", () => {
    expect(persistsDefault("list")).toBe(true)
    expect(persistsDefault("settings")).toBe(true)
    expect(persistsDefault("mention")).toBe(false)
  })
})
