import { beforeAll, describe, expect, it } from "vitest"

import { i18n, setupI18n } from "@/i18n"
import { normalizeCards, normalizeEvent, normalizeQuestion, normalizeView } from "./events"

beforeAll(async () => {
  setupI18n()
  await i18n.changeLanguage("ja")
})

describe("normalizeEvent", () => {
  it("keeps well formed events", () => {
    expect(normalizeEvent({ kind: "status", data: "ok" })).toEqual({ kind: "status", data: "ok" })
    expect(normalizeEvent({ kind: "bots", data: ["a", "b"] })).toEqual({ kind: "bots", data: ["a", "b"] })
    expect(normalizeEvent({ kind: "done", data: null })).toEqual({ kind: "done", data: null })
  })

  it("drops unknown or broken payloads instead of throwing", () => {
    expect(normalizeEvent(null)).toBeNull()
    expect(normalizeEvent("x")).toBeNull()
    expect(normalizeEvent({ kind: "nope", data: 1 })).toBeNull()
    expect(normalizeEvent({ kind: "bots", data: null })).toEqual({ kind: "bots", data: [] })
    expect(normalizeEvent({ kind: "bots", data: [1, "a", null] })).toEqual({ kind: "bots", data: ["a"] })
    expect(normalizeEvent({ kind: "reply", data: { bot: 1, text: null } })).toEqual({
      kind: "reply",
      data: { bot: "", text: "" },
    })
    expect(normalizeEvent({ kind: "status" })).toEqual({ kind: "status", data: "" })
  })

  it("accepts cards with missing arrays (the shape that used to blank the UI)", () => {
    const event = normalizeEvent({ kind: "cards", data: { questions: null } })
    expect(event).toEqual({ kind: "cards", data: { questions: [], views: [] } })
  })
})

describe("normalizeCards", () => {
  it("returns empty arrays for anything unexpected", () => {
    expect(normalizeCards(undefined)).toEqual({ questions: [], views: [] })
    expect(normalizeCards({ questions: "x", views: 3 })).toEqual({ questions: [], views: [] })
  })

  it("keeps the fields the UI reads", () => {
    const cards = normalizeCards({
      questions: [
        {
          sessionId: "s",
          id: "q",
          bot: "総指揮",
          question: "どれ？",
          options: [{ label: "A" }, { nope: true }],
          multiSelect: true,
          allowCustom: false,
        },
      ],
      views: [
        {
          sessionId: "s2",
          id: "v",
          bot: "pilot",
          title: "設定",
          notes: ["note", 3],
          actions: [{ label: "送信", action: "form-1", values: {} }, null],
          inputs: [{ slider: { id: "r", label: "比率", min: 0, max: 10, value: 3 } }, "x"],
          form: { action: "form-1", submitLabel: "送信", cancelLabel: "やめる", fields: [] },
        },
      ],
    })
    expect(cards.questions).toHaveLength(1)
    expect(cards.questions[0].options).toEqual([{ label: "A", description: null }])
    expect(cards.views[0].notes).toEqual(["note"])
    expect(cards.views[0].actions).toHaveLength(1)
    expect(cards.views[0].inputs).toHaveLength(1)
    expect(cards.views[0].form?.submitLabel).toBe("送信")
  })

  it("fills defaults for a question with no options", () => {
    const question = normalizeQuestion({ question: 5 })
    expect(question.question).toBe("(質問)")
    expect(question.options).toEqual([])
    expect(question.multiSelect).toBe(false)
  })

  it("fills defaults for a view with no form", () => {
    const view = normalizeView({})
    expect(view.title).toBe("(カード)")
    expect(view.notes).toEqual([])
    expect(view.actions).toEqual([])
    expect(view.form).toBeNull()
  })
})
