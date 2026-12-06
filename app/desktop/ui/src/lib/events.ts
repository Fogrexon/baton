import i18n from "@/i18n"
import type { Cards, FormSpec, InputSpec, Question, ViewCard, WorkerEvent } from "./types"

/**
 * ホストや worker から来た値を UI が落ちない形に正す。
 * ペアリング直後など、想定と違う形が来てもここで吸収する（真っ白防止の第一層）。
 */
export function normalizeEvent(raw: unknown): WorkerEvent | null {
  if (raw === null || typeof raw !== "object") return null
  const value = raw as { kind?: unknown; data?: unknown }
  const kind = typeof value.kind === "string" ? value.kind : ""
  const data = value.data

  switch (kind) {
    case "status":
    case "watchStatus":
    case "line":
    case "error":
      return { kind, data: typeof data === "string" ? data : "" } as WorkerEvent
    case "bots":
      return {
        kind: "bots",
        data: Array.isArray(data) ? data.filter((name): name is string => typeof name === "string") : [],
      }
    case "reply":
    case "incoming": {
      const payload = (data ?? {}) as { bot?: unknown; text?: unknown }
      return {
        kind,
        data: {
          bot: typeof payload.bot === "string" ? payload.bot : "",
          text: typeof payload.text === "string" ? payload.text : "",
        },
      } as WorkerEvent
    }
    case "cards":
      return { kind: "cards", data: normalizeCards(data) }
    case "done":
      return { kind: "done", data: null }
    default:
      return null
  }
}

export function normalizeCards(raw: unknown): Cards {
  const value = (raw ?? {}) as { questions?: unknown; views?: unknown }
  const questions = Array.isArray(value.questions) ? value.questions : []
  const views = Array.isArray(value.views) ? value.views : []
  return {
    questions: questions.filter(isObject).map(normalizeQuestion),
    views: views.filter(isObject).map(normalizeView),
  }
}

function isObject(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object"
}

function text(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback
}

export function normalizeQuestion(raw: Record<string, unknown>): Question {
  const options = Array.isArray(raw.options) ? raw.options : []
  return {
    sessionId: text(raw.sessionId),
    id: text(raw.id),
    bot: text(raw.bot),
    question: text(raw.question, i18n.t("events.question")),
    detail: typeof raw.detail === "string" ? raw.detail : null,
    options: options
      .filter(isObject)
      .filter((option) => typeof option.label === "string")
      .map((option) => ({
        label: option.label as string,
        description: typeof option.description === "string" ? option.description : null,
      })),
    multiSelect: Boolean(raw.multiSelect),
    allowCustom: Boolean(raw.allowCustom),
  }
}

export function normalizeView(raw: Record<string, unknown>): ViewCard {
  const notes = Array.isArray(raw.notes) ? raw.notes : []
  const actions = Array.isArray(raw.actions) ? raw.actions : []
  const inputs = Array.isArray(raw.inputs) ? raw.inputs : []
  return {
    sessionId: text(raw.sessionId),
    id: text(raw.id),
    bot: text(raw.bot),
    title: text(raw.title, i18n.t("events.card")),
    notes: notes.filter((note): note is string => typeof note === "string"),
    actions: actions.filter(isObject).map((action) => ({
      label: text(action.label, i18n.t("events.send")),
      action: text(action.action),
      values: action.values ?? {},
    })),
    inputs: inputs.filter(isInputSpec),
    form: isForm(raw.form) ? raw.form : null,
  }
}

function isInputSpec(value: unknown): value is InputSpec {
  if (!isObject(value)) return false
  return "slider" in value || "number" in value || "choice" in value || "toggle" in value
}

function isForm(value: unknown): value is FormSpec {
  if (!isObject(value)) return false
  return typeof value.action === "string" && Array.isArray(value.fields)
}
