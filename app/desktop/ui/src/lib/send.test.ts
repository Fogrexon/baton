import { describe, expect, it } from "vitest"

import { decideSend } from "./send"

describe("decideSend", () => {
  it("sends when a target is selected", () => {
    expect(decideSend("秘書", "今日の予定を教えて")).toEqual({ ok: true })
  })

  it("refuses plain text without a target", () => {
    expect(decideSend(null, "今日の予定を教えて")).toEqual({
      ok: false,
      reason: "no-target",
    })
  })

  it("still allows commands that need no target", () => {
    expect(decideSend(null, "status")).toEqual({ ok: true })
    expect(decideSend(null, "pair dsbot://pair?x=1")).toEqual({ ok: true })
    expect(decideSend(null, "update")).toEqual({ ok: true })
    // コマンドで始まらない文は素の文として扱う。
    expect(decideSend(null, "please update later")).toEqual({
      ok: false,
      reason: "no-target",
    })
  })

  it("allows a message that carries its target as @Bot", () => {
    // Tab 補完で `@Bot名 ` まで確定した入力も、そのまま送れる。
    expect(decideSend(null, "@総指揮 今日の予定")).toEqual({ ok: true })
    expect(decideSend(null, "@秘书 你好")).toEqual({ ok: true })
  })

  it("still refuses a bare @ with no bot name", () => {
    expect(decideSend(null, "@ こんにちは")).toEqual({
      ok: false,
      reason: "no-target",
    })
  })

  it("treats whitespace-only text as a plain message", () => {
    expect(decideSend(null, "   ")).toEqual({ ok: false, reason: "no-target" })
  })
})
