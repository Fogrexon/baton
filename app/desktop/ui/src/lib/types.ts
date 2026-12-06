export type CardAction = { label: string; action: string; values: unknown }

export type ChoiceOption = { label: string; value: string }

export type FormField = {
  id: string
  label: string
  placeholder?: string | null
  value: string
  multiline: boolean
  readOnly: boolean
}

export type FormSpec = {
  action: string
  submitLabel: string
  cancelLabel: string
  fields: FormField[]
}

export type InputSpec =
  | {
      slider: {
        id: string
        label: string
        min: number
        max: number
        step?: number | null
        value: number
        unit?: string | null
      }
    }
  | {
      number: {
        id: string
        label: string
        min?: number | null
        max?: number | null
        step?: number | null
        value: number
        unit?: string | null
      }
    }
  | { choice: { id: string; label: string; options: ChoiceOption[]; value: string } }
  | { toggle: { id: string; label: string; value: boolean } }

export type Question = {
  sessionId: string
  id: string
  bot: string
  question: string
  detail?: string | null
  options: { label: string; description?: string | null }[]
  multiSelect: boolean
  allowCustom: boolean
}

export type ViewCard = {
  sessionId: string
  id: string
  bot: string
  title: string
  notes: string[]
  actions: CardAction[]
  inputs: InputSpec[]
  form?: FormSpec | null
}

export type Cards = { questions: Question[]; views: ViewCard[] }

export type WorkerEvent =
  | { kind: "status"; data: string }
  | { kind: "watchStatus"; data: string }
  | { kind: "bots"; data: string[] }
  | { kind: "line"; data: string }
  | { kind: "reply"; data: { bot: string; text: string } }
  | { kind: "incoming"; data: { bot: string; text: string } }
  | { kind: "cards"; data: Cards }
  | { kind: "error"; data: string }
  | { kind: "done"; data: null }

export type UpdateStatus =
  | "idle"
  | "checking"
  | "latest"
  | "available"
  | "downloading"
  | "ready"
  | "error"

export type UpdateState = {
  status: UpdateStatus
  version?: string | null
  notes?: string | null
  message?: string | null
  lastChecked?: number | null
  endpoint: string
  canSelfUpdate: boolean
  downloadUrl: string
  downloaded?: number | null
  total?: number | null
}

export type Settings = {
  hotkey: string
  watchBot: string
  defaultBot: string
  accent: string
  theme: string
  language: string
  autostart: boolean
  paired: boolean
  hostName: string
  deviceId: string
  version: string
  updateCheck: boolean
  updateApply: boolean
}

export type Reply = { id: number; bot: string; text: string; at: number }
