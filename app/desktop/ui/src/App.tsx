import * as React from "react"
import { Command } from "cmdk"
import { invoke } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { Toaster, toast } from "sonner"
import ReactMarkdown from "react-markdown"
import remarkGfm from "remark-gfm"
import {
  ArrowRight,
  Check,
  Circle,
  Cog,
  Loader2,
  MessageSquare,
  QrCode,
  Search,
  Send,
  Settings2,
  Sparkles,
  Terminal,
  X,
} from "lucide-react"

import {
  Avatar,
  Badge,
  Button,
  Checkbox,
  Dialog,
  DialogContent,
  DialogTitle,
  Input,
  Kbd,
  ScrollArea,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Slider,
  Switch,
  Textarea,
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui"
import { cn } from "@/lib/utils"
import type {
  CardAction,
  Cards,
  FormSpec,
  InputSpec,
  Question,
  Reply,
  Settings,
  ViewCard,
  WorkerEvent,
} from "@/lib/types"

const DEFAULT_TARGET = "総指揮"

type Detail = { kind: "question"; card: Question } | { kind: "view"; card: ViewCard }

export default function App() {
  const [input, setInput] = React.useState("")
  const [target, setTarget] = React.useState<string | null>(null)
  const [replies, setReplies] = React.useState<Reply[]>([])
  const [lines, setLines] = React.useState<string[]>([])
  const [bots, setBots] = React.useState<string[]>([])
  const [cards, setCards] = React.useState<Cards>({ questions: [], views: [] })
  const [status, setStatus] = React.useState("準備中…")
  const [watchStatus, setWatchStatus] = React.useState("")
  const [busy, setBusy] = React.useState(false)
  const [detail, setDetail] = React.useState<Detail | null>(null)
  const [settings, setSettings] = React.useState<Settings | null>(null)
  const [settingsOpen, setSettingsOpen] = React.useState(false)
  const inputRef = React.useRef<HTMLInputElement>(null)
  const listRef = React.useRef<HTMLDivElement>(null)
  const replySeq = React.useRef(0)

  const pushReply = React.useCallback((bot: string, text: string) => {
    setReplies((before) => {
      // 監視の Incoming と送信の Reply が同じ発言を二重に運ぶので、直近の同一文は捨てる。
      const now = Date.now()
      if (before.some((item) => item.bot === bot && item.text === text && now - item.at < 90_000)) {
        return before
      }
      const next = [{ id: ++replySeq.current, bot, text, at: now }, ...before]
      return next.slice(0, 12)
    })
  }, [])

  React.useEffect(() => {
    invoke<Settings>("get_settings").then(setSettings).catch(() => undefined)
    invoke("refresh").catch(() => undefined)
    const unlisten = listen<WorkerEvent>("worker-event", (payload) => {
      const event = payload.payload
      switch (event.kind) {
        case "status":
          setStatus(event.data)
          break
        case "watchStatus":
          setWatchStatus(event.data)
          break
        case "bots":
          setBots(event.data)
          break
        case "line":
          setLines((before) => [...before.slice(-40), event.data])
          break
        case "reply":
          pushReply(event.data.bot, event.data.text)
          setBusy(false)
          break
        case "incoming":
          pushReply(event.data.bot, event.data.text)
          break
        case "cards":
          setCards(event.data)
          break
        case "error":
          setStatus(event.data)
          toast.error(event.data)
          setBusy(false)
          break
        case "done":
          setBusy(false)
          break
      }
    })
    return () => {
      unlisten.then((dispose) => dispose()).catch(() => undefined)
    }
  }, [pushReply])

  React.useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (settingsOpen) {
          setSettingsOpen(false)
        } else if (detail) {
          setDetail(null)
        } else {
          invoke("hide_window").catch(() => undefined)
        }
        event.preventDefault()
        return
      }
      if ((event.metaKey || event.ctrlKey) && event.key === ",") {
        event.preventDefault()
        setSettingsOpen(true)
      }
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [detail, settingsOpen])

  React.useEffect(() => {
    if (settings) {
      const root = document.documentElement
      root.dataset.accent = settings.accent || "blue"
      const applyTheme = () => {
        const dark =
          settings.theme === "dark" ||
          (settings.theme !== "light" && window.matchMedia("(prefers-color-scheme: dark)").matches)
        root.classList.toggle("dark", dark)
      }
      applyTheme()
      const media = window.matchMedia("(prefers-color-scheme: dark)")
      if (settings.theme === "system") {
        media.addEventListener("change", applyTheme)
        return () => media.removeEventListener("change", applyTheme)
      }
    }
  }, [settings])

  React.useEffect(() => {
    inputRef.current?.focus()
  }, [detail, settingsOpen])

  React.useEffect(() => {
    if (settingsOpen) {
      invoke<Settings>("get_settings").then(setSettings).catch(() => undefined)
    }
  }, [settingsOpen])

  const mention = input.startsWith("@") ? input.slice(1) : null
  const slash = input.startsWith("/") ? input.slice(1) : null
  const sending = input.trim() !== "" && mention === null && slash === null
  const targetName = target ?? DEFAULT_TARGET

  const submitText = React.useCallback(
    (text: string) => {
      const value = (target ? `@${target} ` : "") + text
      setInput("")
      setBusy(true)
      invoke("submit", { input: value }).catch((error) => {
        toast.error(String(error))
        setBusy(false)
      })
    },
    [target],
  )

  const runAction = React.useCallback(
    (action: "status" | "pair" | "settings" | "quit") => {
      if (action === "settings") {
        setSettingsOpen(true)
        return
      }
      if (action === "quit") {
        invoke("quit_app").catch(() => undefined)
        return
      }
      setInput("")
      if (action === "status") {
        setLines([])
        invoke("submit", { input: "status" }).catch((error) => toast.error(String(error)))
      }
      if (action === "pair") {
        setBusy(true)
        invoke("pair_from_clipboard")
          .catch((error) => {
            toast.error(String(error))
            setBusy(false)
          })
          .finally(() => undefined)
      }
    },
    [],
  )

  const selectBot = (name: string) => {
    setTarget(name)
    setInput("")
    inputRef.current?.focus()
  }

  const cardCount = cards.questions.length + cards.views.length
  const mentionCandidates = mention === null
    ? []
    : bots.filter((name) => name.toLowerCase().includes(mention.trim().toLowerCase()))

  const totalItems =
    (sending ? 1 : 0) + mentionCandidates.length + cardCount + bots.length + 4 + replies.length

  return (
    <TooltipProvider delayDuration={200}>
      <div className="win-dev-panel">
        <header
          data-tauri-drag-region
          className="flex h-9 shrink-0 items-center gap-2 border-b border-border/60 px-3.5 text-[12px] text-muted-foreground"
        >
          <span data-tauri-drag-region className="font-semibold text-foreground/90">
            win-dev
          </span>
          <span className="text-muted-foreground/70">{settings?.version ?? ""}</span>
          <div className="ml-auto flex items-center gap-2" data-tauri-drag-region>
            <Tooltip>
              <TooltipTrigger asChild>
                <button
                  onClick={() => {
                    setTarget(null)
                    inputRef.current?.focus()
                  }}
                  className="flex items-center gap-1.5 rounded-full border border-border/70 bg-muted/40 px-2 py-0.5 text-[11.5px] text-foreground transition hover:bg-muted"
                >
                  <ArrowRight className="h-3 w-3 text-primary" />
                  <span className="max-w-[120px] truncate">{targetName}</span>
                </button>
              </TooltipTrigger>
              <TooltipContent>送信先（@ で変更）</TooltipContent>
            </Tooltip>
            <button
              onClick={() => {
                invoke<Settings>("get_settings").then(setSettings).catch(() => undefined)
                setSettingsOpen(true)
              }}
              className="rounded-md p-1 hover:bg-accent"
              aria-label="設定"
            >
              <Settings2 className="h-3.5 w-3.5" />
            </button>
          </div>
        </header>

        <Command shouldFilter={false} className="flex min-h-0 flex-1 flex-col">
          <div className="flex items-center gap-2.5 border-b border-border/60 px-4 py-3">
            <Search className="h-4.5 w-4.5 shrink-0 text-muted-foreground" />
            <Command.Input
              ref={inputRef}
              value={input}
              onValueChange={setInput}
              placeholder={`${targetName} に指示、または @ で Bot を選ぶ`}
              className="h-6 w-full bg-transparent text-[17px] outline-none placeholder:text-muted-foreground/70"
            />
            <Kbd>Esc</Kbd>
          </div>

          <Command.List ref={listRef} className="min-h-0 flex-1 overflow-y-auto px-2 py-1.5">
            <Command.Empty className="px-3 py-6 text-center text-[13px] text-muted-foreground">
              該当なし
            </Command.Empty>

            {sending && (
              <Command.Group heading="送信" className="[&_[cmdk-group-heading]]:px-1.5 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-medium [&_[cmdk-group-heading]]:text-muted-foreground">
                <Item
                  value={`send ${input}`}
                  onSelect={() => submitText(input)}
                  icon={<Send className="h-4 w-4 text-primary" />}
                  title={`${targetName} に送信`}
                  subtitle={input}
                  badge={<Badge>Enter</Badge>}
                />
              </Command.Group>
            )}

            {mention !== null && (
              <Command.Group heading="Bot" className="[&_[cmdk-group-heading]]:px-1.5 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-medium [&_[cmdk-group-heading]]:text-muted-foreground">
                {mentionCandidates.map((name) => (
                  <Item
                    key={name}
                    value={`bot ${name}`}
                    onSelect={() => selectBot(name)}
                    icon={<Avatar name={name} />}
                    title={name}
                    subtitle="この Bot に送る"
                    badge={target === name ? <Badge variant="success">選択中</Badge> : undefined}
                  />
                ))}
              </Command.Group>
            )}

            {mention === null && cardCount > 0 && (
              <Command.Group
                heading={`回答待ち（${cardCount}）`}
                className="[&_[cmdk-group-heading]]:px-1.5 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-medium [&_[cmdk-group-heading]]:text-amber-500"
              >
                {cards.questions.map((question) => (
                  <Item
                    key={question.id}
                    value={`question ${question.id} ${question.question}`}
                    onSelect={() => setDetail({ kind: "question", card: question })}
                    icon={<Avatar name={question.bot} />}
                    title={question.question}
                    subtitle={`${question.bot}・${question.multiSelect ? "複数選択" : "選択"}${question.allowCustom ? "・自由記述" : ""}`}
                    badge={<Badge variant="warn">質問</Badge>}
                  />
                ))}
                {cards.views.map((view) => (
                  <Item
                    key={view.id}
                    value={`view ${view.id} ${view.title}`}
                    onSelect={() => setDetail({ kind: "view", card: view })}
                    icon={<Avatar name={view.bot} />}
                    title={view.title}
                    subtitle={`${view.bot}・${view.form ? "フォーム" : "確認"}`}
                    badge={<Badge variant="warn">カード</Badge>}
                  />
                ))}
              </Command.Group>
            )}

            {mention === null && replies.length > 0 && (
              <Command.Group
                heading="最近の返信"
                className="[&_[cmdk-group-heading]]:px-1.5 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-medium [&_[cmdk-group-heading]]:text-muted-foreground"
              >
                {replies.map((reply) => (
                  <Command.Item
                    key={reply.id}
                    value={`reply ${reply.id}`}
                    className="flex flex-col gap-1.5 rounded-lg px-2.5 py-2 data-[selected=true]:bg-accent/70"
                  >
                    <div className="flex items-center gap-2">
                      <Avatar name={reply.bot} className="h-5 w-5 text-[10px]" />
                      <span className="text-[12px] font-medium">{reply.bot}</span>
                      <span className="text-[10.5px] text-muted-foreground">
                        {new Date(reply.at).toLocaleTimeString("ja-JP", {
                          hour: "2-digit",
                          minute: "2-digit",
                        })}
                      </span>
                    </div>
                    <div className="markdown pl-7 text-foreground/90">
                      <ReactMarkdown remarkPlugins={[remarkGfm]}>{reply.text}</ReactMarkdown>
                    </div>
                  </Command.Item>
                ))}
              </Command.Group>
            )}

            {mention === null && lines.length > 0 && (
              <Command.Group
                heading="出力"
                className="[&_[cmdk-group-heading]]:px-1.5 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-medium [&_[cmdk-group-heading]]:text-muted-foreground"
              >
                <div className="mx-2 mb-1 rounded-lg border border-border/60 bg-muted/30 px-3 py-2 font-mono text-[11.5px] leading-relaxed text-muted-foreground">
                  {lines.slice(-12).map((line, index) => (
                    <div key={`${index}-${line}`}>{line}</div>
                  ))}
                </div>
              </Command.Group>
            )}

            {mention === null && bots.length > 0 && (
              <Command.Group
                heading="Bot"
                className="[&_[cmdk-group-heading]]:px-1.5 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-medium [&_[cmdk-group-heading]]:text-muted-foreground"
              >
                {bots.map((name) => (
                  <Item
                    key={name}
                    value={`bot ${name}`}
                    onSelect={() => selectBot(name)}
                    icon={<Avatar name={name} />}
                    title={name}
                    subtitle="送信先にする"
                    badge={target === name ? <Badge variant="success">選択中</Badge> : undefined}
                  />
                ))}
              </Command.Group>
            )}

            {mention === null && (
              <Command.Group
                heading="操作"
                className="[&_[cmdk-group-heading]]:px-1.5 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-medium [&_[cmdk-group-heading]]:text-muted-foreground"
              >
                <Item
                  value="action status"
                  onSelect={() => runAction("status")}
                  icon={<Terminal className="h-4 w-4 text-muted-foreground" />}
                  title="status — Bot 一覧と状態"
                  subtitle="接続して最新の状態を表示"
                />
                <Item
                  value="action pair"
                  onSelect={() => runAction("pair")}
                  icon={<QrCode className="h-4 w-4 text-muted-foreground" />}
                  title="pair — クリップボードの QR でペアリング"
                  subtitle="純正 GUI の QR をスクショしてコピー"
                />
                <Item
                  value="action settings"
                  onSelect={() => runAction("settings")}
                  icon={<Cog className="h-4 w-4 text-muted-foreground" />}
                  title="設定"
                  subtitle="ホットキー・テーマ・アクセント色・自動起動"
                  badge={<Kbd>⌘ ,</Kbd>}
                />
                <Item
                  value="action quit"
                  onSelect={() => runAction("quit")}
                  icon={<X className="h-4 w-4 text-muted-foreground" />}
                  title="終了"
                  subtitle="アプリを閉じる"
                />
              </Command.Group>
            )}
          </Command.List>
        </Command>

        {detail && (
          <DetailPanel
            detail={detail}
            onClose={() => setDetail(null)}
            onSent={() => {
              setBusy(true)
              setDetail(null)
            }}
          />
        )}

        <footer className="flex h-8 shrink-0 items-center gap-2 border-t border-border/60 px-3.5 text-[11px] text-muted-foreground">
          <span
            className={cn(
              "h-1.5 w-1.5 rounded-full",
              busy ? "bg-amber-400" : cards.questions.length + cards.views.length > 0 ? "bg-amber-400" : "bg-emerald-400",
            )}
          />
          <span className="max-w-[420px] truncate">{busy ? "処理中…" : watchStatus || status}</span>
          <div className="ml-auto flex items-center gap-2.5">
            <span className="flex items-center gap-1">
              <Kbd>↑↓</Kbd> 移動
            </span>
            <span className="flex items-center gap-1">
              <Kbd>↵</Kbd> 決定
            </span>
            <span className="flex items-center gap-1">
              <Kbd>@</Kbd> Bot
            </span>
            <span className="flex items-center gap-1">
              <Kbd>Esc</Kbd> 隠す
            </span>
          </div>
        </footer>

        <Toaster position="top-center" theme="system" richColors closeButton />
        {settingsOpen && settings && (
          <SettingsDialog
            open={settingsOpen}
            settings={settings}
            onOpenChange={setSettingsOpen}
            onSaved={setSettings}
          />
        )}
      </div>
    </TooltipProvider>
  )
}

function Item({
  value,
  onSelect,
  icon,
  title,
  subtitle,
  badge,
}: {
  value: string
  onSelect: () => void
  icon: React.ReactNode
  title: string
  subtitle?: string
  badge?: React.ReactNode
}) {
  return (
    <Command.Item
      value={value}
      onSelect={onSelect}
      className="flex items-center gap-2.5 rounded-lg px-2.5 py-1.5 data-[selected=true]:bg-accent/70"
    >
      {icon}
      <div className="min-w-0 flex-1">
        <div className="truncate text-[13.5px] font-medium">{title}</div>
        {subtitle && (
          <div className="truncate text-[11.5px] text-muted-foreground">{subtitle}</div>
        )}
      </div>
      {badge}
    </Command.Item>
  )
}

/* ---------------- 回答カードの詳細 ---------------- */

function DetailPanel({
  detail,
  onClose,
  onSent,
}: {
  detail: Detail
  onClose: () => void
  onSent: () => void
}) {
  const card = detail.card
  const [inputs, setInputs] = React.useState<Record<string, unknown>>(() => {
    if (detail.kind !== "view") return {}
    return Object.fromEntries(detail.card.inputs.map((spec) => [inputId(spec), inputDefault(spec)]))
  })
  const [fields, setFields] = React.useState<Record<string, string>>(() => {
    if (detail.kind !== "view" || !detail.card.form) return {}
    return Object.fromEntries(detail.card.form.fields.map((field) => [field.id, field.value ?? ""]))
  })
  const [selected, setSelected] = React.useState<string[]>([])
  const [custom, setCustom] = React.useState("")

  const withInputs = (values: Record<string, unknown>) =>
    Object.keys(inputs).length > 0 ? { ...values, inputs } : values

  const sendQuestion = (labels: string[], freeText: string) => {
    if (labels.length === 0 && freeText.trim() === "") return
    const answer: Record<string, unknown> = { selected: labels }
    if (freeText.trim() !== "") answer.custom = freeText.trim()
    invoke("answer_question", {
      sessionId: card.sessionId,
      questionId: card.id,
      selected: labels,
      custom: freeText.trim(),
    })
      .then(onSent)
      .catch((error) => toast.error(String(error)))
  }

  const sendView = (action: string, values: Record<string, unknown>) => {
    invoke("answer_view", {
      sessionId: card.sessionId,
      viewId: card.id,
      action,
      values: withInputs(values),
    })
      .then(onSent)
      .catch((error) => toast.error(String(error)))
  }

  const toggleOption = (label: string) => {
    setSelected((before) =>
      before.includes(label) ? before.filter((item) => item !== label) : [...before, label],
    )
  }

  return (
    <div
      className="flex shrink-0 animate-slide-in flex-col border-t border-border/60 bg-card/70 px-4 py-3"
      style={{ maxHeight: 320 }}
    >
      <div className="mb-2 flex items-center gap-2">
        <Avatar name={card.bot} className="h-6 w-6 text-[11px]" />
        <span className="text-[12.5px] font-semibold">{card.bot}</span>
        <span className="truncate text-[13px] text-foreground/90">
          {detail.kind === "question" ? detail.card.question : detail.card.title}
        </span>
        <Button variant="ghost" size="icon" className="ml-auto h-6 w-6" onClick={onClose}>
          <X className="h-3.5 w-3.5" />
        </Button>
      </div>

      <ScrollArea className="min-h-0 flex-1" viewportClassName="pr-2" style={{ maxHeight: 230 }}>
        <div className="space-y-3 pb-1">
          {detail.kind === "question" ? (
            <QuestionBody
              question={detail.card}
              selected={selected}
              custom={custom}
              onCustom={setCustom}
              onToggle={toggleOption}
              onSingle={(label) => sendQuestion([label], "")}
              onSend={() => sendQuestion(selected, custom)}
            />
          ) : (
            <ViewBody
              view={detail.card}
              inputs={inputs}
              fields={fields}
              onInput={(id, value) => setInputs((before) => ({ ...before, [id]: value }))}
              onField={(id, value) => setFields((before) => ({ ...before, [id]: value }))}
              onAction={sendView}
            />
          )}
        </div>
      </ScrollArea>
    </div>
  )
}

function QuestionBody({
  question,
  selected,
  custom,
  onCustom,
  onToggle,
  onSingle,
  onSend,
}: {
  question: Question
  selected: string[]
  custom: string
  onCustom: (value: string) => void
  onToggle: (label: string) => void
  onSingle: (label: string) => void
  onSend: () => void
}) {
  return (
    <>
      {question.detail && (
        <p className="text-[11.5px] text-muted-foreground">{question.detail}</p>
      )}
      <div className="flex flex-wrap gap-1.5">
        {question.options.map((option) => {
          const isSelected = selected.includes(option.label)
          if (question.multiSelect) {
            return (
              <label
                key={option.label}
                className={cn(
                  "flex cursor-pointer items-center gap-1.5 rounded-md border px-2.5 py-1 text-[12.5px]",
                  isSelected ? "border-primary/60 bg-primary/10" : "border-border hover:bg-accent",
                )}
              >
                <Checkbox checked={isSelected} onCheckedChange={() => onToggle(option.label)} />
                <span>{option.label}</span>
                {option.description && (
                  <span className="text-[11px] text-muted-foreground">{option.description}</span>
                )}
              </label>
            )
          }
          return (
            <Button
              key={option.label}
              variant="outline"
              size="sm"
              onClick={() => onSingle(option.label)}
              title={option.description ?? undefined}
            >
              {option.label}
            </Button>
          )
        })}
      </div>
      {question.allowCustom && (
        <div className="flex items-end gap-2">
          <Textarea
            value={custom}
            onChange={(event) => onCustom(event.target.value)}
            placeholder="自由記述で答える"
            className="min-h-[38px]"
          />
          <Button
            size="sm"
            onClick={() => {
              if (custom.trim() !== "") {
                onCustom("")
                onSend()
              }
            }}
            disabled={custom.trim() === ""}
          >
            送信
          </Button>
        </div>
      )}
      {question.multiSelect && (
        <div className="flex justify-end">
          <Button size="sm" onClick={onSend} disabled={selected.length === 0}>
            選択したものを送信（{selected.length}）
          </Button>
        </div>
      )}
    </>
  )
}

function ViewBody({
  view,
  inputs,
  fields,
  onInput,
  onField,
  onAction,
}: {
  view: ViewCard
  inputs: Record<string, unknown>
  fields: Record<string, string>
  onInput: (id: string, value: unknown) => void
  onField: (id: string, value: string) => void
  onAction: (action: string, values: Record<string, unknown>) => void
}) {
  return (
    <>
      {view.notes.map((note) => (
        <p key={note} className="text-[12px] text-muted-foreground">
          {note}
        </p>
      ))}

      {view.inputs.length > 0 && (
        <div className="space-y-2 rounded-lg border border-border/60 p-2.5">
          {view.inputs.map((spec) => (
            <InputRow key={inputId(spec)} spec={spec} value={inputs[inputId(spec)]} onChange={onInput} />
          ))}
        </div>
      )}

      {view.form && (
        <FormBody form={view.form} fields={fields} onField={onField} />
      )}

      <div className="flex flex-wrap items-center gap-1.5">
        {view.actions.map((action: CardAction) => (
          <Button key={`${action.action}-${action.label}`} size="sm" onClick={() => onAction(action.action, action.values as Record<string, unknown>)}>
            {action.label}
          </Button>
        ))}
        {view.form && (
          <>
            <Button size="sm" onClick={() => onAction(view.form!.action, { fields: formFields(view.form!, fields) })}>
              {view.form.submitLabel}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => onAction(view.form!.action, { canceled: true })}
            >
              {view.form.cancelLabel}
            </Button>
          </>
        )}
      </div>
    </>
  )
}

function FormBody({
  form,
  fields,
  onField,
}: {
  form: FormSpec
  fields: Record<string, string>
  onField: (id: string, value: string) => void
}) {
  return (
    <div className="space-y-2">
      {form.fields.map((field) => (
        <div key={field.id} className="space-y-1">
          <label className="text-[11.5px] text-muted-foreground">{field.label}</label>
          {field.readOnly ? (
            <p className="rounded border border-border/60 bg-muted/40 px-2 py-1 text-[12.5px]">
              {field.value}
            </p>
          ) : field.multiline ? (
            <Textarea
              value={fields[field.id] ?? ""}
              placeholder={field.placeholder ?? ""}
              onChange={(event) => onField(field.id, event.target.value)}
            />
          ) : (
            <Input
              value={fields[field.id] ?? ""}
              placeholder={field.placeholder ?? ""}
              onChange={(event) => onField(field.id, event.target.value)}
            />
          )}
        </div>
      ))}
    </div>
  )
}

function InputRow({
  spec,
  value,
  onChange,
}: {
  spec: InputSpec
  value: unknown
  onChange: (id: string, value: unknown) => void
}) {
  if ("slider" in spec) {
    const node = spec.slider
    const current = typeof value === "number" ? value : node.value
    return (
      <div className="flex items-center gap-3">
        <span className="w-20 shrink-0 text-[11.5px] text-muted-foreground">{node.label}</span>
        <Slider
          value={[current]}
          min={node.min}
          max={node.max}
          step={node.step ?? 1}
          onValueChange={([next]) => onChange(node.id, next)}
        />
        <span className="w-14 text-right font-mono text-[11.5px]">
          {current}
          {node.unit ?? ""}
        </span>
      </div>
    )
  }
  if ("number" in spec) {
    const node = spec.number
    const current = typeof value === "number" ? value : node.value
    return (
      <div className="flex items-center gap-3">
        <span className="w-20 shrink-0 text-[11.5px] text-muted-foreground">{node.label}</span>
        <Input
          type="number"
          value={current}
          min={node.min ?? undefined}
          max={node.max ?? undefined}
          step={node.step ?? 1}
          onChange={(event) => onChange(node.id, Number(event.target.value))}
          className="h-7 w-24"
        />
        {node.unit && <span className="text-[11.5px] text-muted-foreground">{node.unit}</span>}
      </div>
    )
  }
  if ("choice" in spec) {
    const node = spec.choice
    const current = typeof value === "string" ? value : node.value
    return (
      <div className="flex items-center gap-3">
        <span className="w-20 shrink-0 text-[11.5px] text-muted-foreground">{node.label}</span>
        <Select value={current} onValueChange={(next) => onChange(node.id, next)}>
          <SelectTrigger className="h-7 w-40">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {node.options.map((option) => (
              <SelectItem key={option.value} value={option.value}>
                {option.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
    )
  }
  const node = spec.toggle
  const current = typeof value === "boolean" ? value : node.value
  return (
    <div className="flex items-center gap-3">
      <span className="w-20 shrink-0 text-[11.5px] text-muted-foreground">{node.label}</span>
      <Switch checked={current} onCheckedChange={(next) => onChange(node.id, next)} />
    </div>
  )
}

/* ---------------- 設定 ---------------- */

const HOTKEYS = ["Alt+Space", "Ctrl+Space", "Ctrl+Shift+Space", "Alt+K", "Super+Space"]
const ACCENTS = ["blue", "violet", "green", "orange", "rose"]
const THEMES = [
  { value: "system", label: "OS に合わせる" },
  { value: "dark", label: "ダーク" },
  { value: "light", label: "ライト" },
]

function SettingsDialog({
  open,
  settings,
  onOpenChange,
  onSaved,
}: {
  open: boolean
  settings: Settings
  onOpenChange: (open: boolean) => void
  onSaved: (settings: Settings) => void
}) {
  const [draft, setDraft] = React.useState<Settings>(settings)
  const [saving, setSaving] = React.useState(false)

  React.useEffect(() => setDraft(settings), [settings, open])

  const save = () => {
    setSaving(true)
    invoke<Settings>("save_settings", { settings: draft })
      .then((saved) => {
        onSaved(saved)
        toast.success("設定を保存しました")
        onOpenChange(false)
      })
      .catch((error) => toast.error(String(error)))
      .finally(() => setSaving(false))
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="w-[540px]">
        <DialogTitle className="mb-4">設定</DialogTitle>
        <div className="space-y-4">
          <Field label="グローバルホットキー">
            <Select value={draft.hotkey} onValueChange={(value) => setDraft({ ...draft, hotkey: value })}>
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {HOTKEYS.map((hotkey) => (
                  <SelectItem key={hotkey} value={hotkey}>
                    {hotkey}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Field>

          <Field label="監視する Bot（着信通知）">
            <Input
              value={draft.watchBot}
              onChange={(event) => setDraft({ ...draft, watchBot: event.target.value })}
            />
          </Field>

          <Field label="テーマ">
            <Select value={draft.theme} onValueChange={(value) => setDraft({ ...draft, theme: value })}>
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {THEMES.map((theme) => (
                  <SelectItem key={theme.value} value={theme.value}>
                    {theme.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Field>

          <Field label="アクセント色">
            <div className="flex items-center gap-2">
              {ACCENTS.map((accent) => (
                <button
                  key={accent}
                  onClick={() => setDraft({ ...draft, accent })}
                  className={cn(
                    "h-6 w-6 rounded-full border-2",
                    draft.accent === accent ? "border-foreground" : "border-transparent",
                  )}
                  style={{ background: ACCENT_COLORS[accent] }}
                  aria-label={accent}
                />
              ))}
            </div>
          </Field>

          <div className="flex items-center justify-between rounded-lg border border-border/60 px-3 py-2">
            <div>
              <div className="text-[13px] font-medium">ログイン時に起動</div>
              <div className="text-[11.5px] text-muted-foreground">OS のスタートアップに登録</div>
            </div>
            <Switch
              checked={draft.autostart}
              onCheckedChange={(value) => setDraft({ ...draft, autostart: value })}
            />
          </div>

          <div className="rounded-lg border border-border/60 bg-muted/30 px-3 py-2 text-[11.5px] text-muted-foreground">
            <div>host: {draft.paired ? draft.hostName || "接続済み" : "未ペアリング"}</div>
            <div className="truncate">device: {draft.deviceId || "-"}</div>
            <div>version: {draft.version}</div>
          </div>
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            キャンセル
          </Button>
          <Button onClick={save} disabled={saving}>
            {saving ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Check className="h-3.5 w-3.5" />}
            保存
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}

const ACCENT_COLORS: Record<string, string> = {
  blue: "#3b82f6",
  violet: "#8b5cf6",
  green: "#22c55e",
  orange: "#f97316",
  rose: "#f43f5e",
}

function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="space-y-1.5">
      <div className="text-[12px] font-medium text-muted-foreground">{label}</div>
      {children}
    </div>
  )
}

/* ---------------- helpers ---------------- */

function inputId(spec: InputSpec): string {
  if ("slider" in spec) return spec.slider.id
  if ("number" in spec) return spec.number.id
  if ("choice" in spec) return spec.choice.id
  return spec.toggle.id
}

function inputDefault(spec: InputSpec): unknown {
  if ("slider" in spec) return spec.slider.value
  if ("number" in spec) return spec.number.value
  if ("choice" in spec) return spec.choice.value
  return spec.toggle.value
}

function formFields(form: FormSpec, values: Record<string, string>): Record<string, string> {
  return Object.fromEntries(
    form.fields.map((field) => [field.id, field.readOnly ? field.value : values[field.id] ?? ""]),
  )
}
