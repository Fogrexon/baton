import { describe, expect, it } from "vitest"

import { completeMention } from "./mention"
import { decideSend, planSend } from "./send"
import { persistsDefault, targetAfterSend } from "./target"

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

describe("planSend", () => {
  it("uses the @mention in the text instead of the default target", () => {
    // 既定あり + `@bob hello` → 宛先 bob・本文 hello（以前は @alice @bob hello になった）。
    expect(planSend("alice", "@bob hello")).toEqual({
      target: "bob",
      body: "hello",
      input: "@bob hello",
      command: null,
    })
  })

  it("behaves the same when the mention came from Tab completion", () => {
    const completion = completeMention("@b", ["bob", "alice"], null)
    expect(completion).not.toBeNull()
    expect(completion?.value).toBe("@bob ")
    expect(planSend("alice", `${completion?.value}hello`)).toEqual({
      target: "bob",
      body: "hello",
      input: "@bob hello",
      command: null,
    })
  })

  it("uses the mention when no default is configured", () => {
    expect(planSend(null, "@bob hello")).toEqual({
      target: "bob",
      body: "hello",
      input: "@bob hello",
      command: null,
    })
  })

  it("keeps the selected target for plain text", () => {
    expect(planSend("alice", "hello")).toEqual({
      target: "alice",
      body: "hello",
      input: "@alice hello",
      command: null,
    })
  })

  it("sends the body without the mention (both with and without a default)", () => {
    expect(planSend("alice", "@bob  hello").body).toBe("hello")
    expect(planSend("alice", "@bob  hello").input).toBe("@bob hello")
    // 本文が空でも宛先は bob（`@bob ` のまま送る）。
    expect(planSend("alice", "@bob ")).toEqual({
      target: "bob",
      body: "",
      input: "@bob ",
      command: null,
    })
  })

  it("treats a command after the mention as that command", () => {
    // `@bob status` は status（宛先は bob）。`@` は付けて送らない。
    expect(planSend("alice", "@bob status")).toEqual({
      target: "bob",
      body: "status",
      input: "status",
      command: "status",
    })
    expect(planSend(null, "@bob status").command).toBe("status")
    expect(planSend("alice", "@bob pair dsbot://pair?x=1")).toEqual({
      target: "bob",
      body: "pair dsbot://pair?x=1",
      input: "pair dsbot://pair?x=1",
      command: "pair",
    })
    expect(planSend("alice", "@bob update").command).toBe("update")
    // 文中の語はコマンドにしない。
    expect(planSend("alice", "@bob please update later").command).toBeNull()
    expect(planSend("alice", "hello status").command).toBeNull()
  })

  it("keeps a bare @ or @-with-space as plain text (decideSend still guides)", () => {
    // `@ こんにちは` は宛先にならない（空白が先に来る）。
    expect(planSend("alice", "@ こんにちは")).toMatchObject({
      target: "alice",
      body: "@ こんにちは",
      command: null,
    })
    expect(planSend(null, "@ こんにちは").target).toBeNull()
    expect(decideSend(null, "@ こんにちは")).toEqual({ ok: false, reason: "no-target" })
  })

  it("keeps the mention temporary (no default is written, send returns to it)", () => {
    const plan = planSend("alice", "@bob hello")
    expect(persistsDefault("mention")).toBe(false)
    // 成功したら既定へ戻る。失敗なら戻さない（v0.6.2 の仕様のまま）。
    expect(targetAfterSend(true, plan.target, "alice")).toBe("alice")
    expect(targetAfterSend(false, plan.target, "alice")).toBe("bob")
  })
})
