import { describe, expect, it } from "vitest"

import {
  completeMention,
  mentionCandidates,
  mentionPrefix,
  mentionTarget,
} from "./mention"

const BOTS = ["総指揮", "秘書", "pilot", "Pilot2"]

describe("mentionPrefix", () => {
  it("takes the text after @ while there is no space", () => {
    expect(mentionPrefix("@")).toBe("")
    expect(mentionPrefix("@総")).toBe("総")
    expect(mentionPrefix("@pilot")).toBe("pilot")
  })

  it("stops being a mention once the message starts", () => {
    expect(mentionPrefix("@総指揮 今日の予定")).toBeNull()
    expect(mentionPrefix("今日の予定")).toBeNull()
    expect(mentionPrefix("")).toBeNull()
  })
})

describe("mentionTarget", () => {
  it("reads the target written in the input", () => {
    expect(mentionTarget("@総指揮 今日の予定")).toBe("総指揮")
    expect(mentionTarget("@pilot")).toBeNull()
    expect(mentionTarget("今日の予定")).toBeNull()
  })
})

describe("completeMention", () => {
  it("confirms a single candidate and asks to save the default bot", () => {
    const result = completeMention("@秘", BOTS, null)
    expect(result).toEqual({ value: "@秘書 ", cycle: null, saveDefaultBot: "秘書" })
  })

  it("confirms case-insensitively when only one candidate matches", () => {
    const result = completeMention("@PILOT2", BOTS, null)
    expect(result?.value).toBe("@Pilot2 ")
    expect(result?.saveDefaultBot).toBe("Pilot2")
  })

  it("extends to the common prefix when several candidates match", () => {
    // 総指揮 / 総務 の共通は「総」なので、まずそこまで伸ばす。
    const bots = ["総指揮", "総務"]
    expect(completeMention("@", bots, null)).toEqual({ value: "@総", cycle: null })
    // そこから先は伸びないので巡回に入る。
    expect(completeMention("@総", bots, null)).toEqual({
      value: "@総指揮",
      cycle: { base: "総", index: 0 },
    })

    // BotA1 / BotA2 は BotA まで伸びる。
    expect(completeMention("@bot", ["BotA1", "BotA2"], null)).toEqual({
      value: "@BotA",
      cycle: null,
    })
  })

  it("cycles through the candidates when the prefix cannot grow", () => {
    const bots = ["総指揮", "総務"]
    const steps = []
    let cycle = null
    for (let index = 0; index < 5; index += 1) {
      const result = completeMention("@総", bots, cycle)
      steps.push(result?.value)
      cycle = result?.cycle ?? null
    }
    expect(steps).toEqual(["@総指揮", "@総務", "@総指揮", "@総務", "@総指揮"])
  })

  it("does nothing without a candidate", () => {
    expect(completeMention("@zzz", BOTS, null)).toBeNull()
  })

  it("does not take the default Tab when there is no @", () => {
    expect(completeMention("今日の予定", BOTS, null)).toBeNull()
    expect(completeMention("@総指揮 今日の予定", BOTS, null)).toBeNull()
  })

  it("keeps the @ and leaves the caret usable after confirmation", () => {
    const result = completeMention("@総", BOTS, null)
    expect(result?.value.startsWith("@")).toBe(true)
    expect(result?.value.endsWith(" ")).toBe(true)
  })
})

describe("mentionCandidates", () => {
  it("uses partial matches in the bot order", () => {
    expect(mentionCandidates(BOTS, "")).toEqual(BOTS)
    expect(mentionCandidates(BOTS, "pi")).toEqual(["pilot", "Pilot2"])
    expect(mentionCandidates(BOTS, "総")).toEqual(["総指揮"])
  })
})
