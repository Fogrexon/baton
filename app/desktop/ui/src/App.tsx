import * as React from "react"
import { Command } from "cmdk"
import { invoke } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { Toaster, toast } from "sonner"
import { useTranslation } from "react-i18next"
import { persistsDefault, targetAfterSend } from "@/lib/target"
import { windowHeightRequest } from "@/lib/window"
import {
  completeMention,
  mentionCandidates as filterMentionCandidates,
  mentionPrefix,
  mentionTarget,
  type MentionCycle,
} from "@/lib/mention"
import ReactMarkdown from "react-markdown"
import remarkGfm from "remark-gfm"
import {
  ArrowLeft,
  ArrowRight,
  Check,
  ChevronRight,
  Cog,
  Download,
  Loader2,
  QrCode,
  Search,
  Send,
  Settings2,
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
import { normalizeEvent } from "@/lib/events"
import { describeError } from "@/lib/messages"
import { PairingPanel } from "@/components/PairingPanel"
import { UpdatePanel } from "@/components/UpdatePanel"
import { checkForUpdates, startUpdateStore, useUpdateState } from "@/lib/update"
import { decideSend, planSend } from "@/lib/send"
import { applyLanguage, resolveLanguage } from "@/i18n"
import { type PairingState, IDLE, beginPairing, failPairing, finishPairing } from "@/lib/pairing"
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

const IS_MAC = typeof navigator !== "undefined" && /Mac/i.test(navigator.platform || navigator.userAgent)

type Detail =
  | { kind: "question"; card: Question }
  | { kind: "view"; card: ViewCard }
  | { kind: "reply"; reply: Reply }

export default function App() {
  const { t } = useTranslation()
  const [input, setInput] = React.useState("")
  const [target, setTarget] = React.useState<string | null>(null)
  const [replies, setReplies] = React.useState<Reply[]>([])
  const [lines, setLines] = React.useState<string[]>([])
  const [bots, setBots] = React.useState<string[]>([])
  const [cards, setCards] = React.useState<Cards>({ questions: [], views: [] })
  const [status, setStatus] = React.useState("")
  const [watchStatus, setWatchStatus] = React.useState("")
  const [busy, setBusy] = React.useState(false)
  const [detail, setDetail] = React.useState<Detail | null>(null)
  const [settings, setSettings] = React.useState<Settings | null>(null)
  const [settingsOpen, setSettingsOpen] = React.useState(false)
  const [settingsAction, setSettingsAction] = React.useState<"update" | null>(null)
  const [pairing, setPairing] = React.useState<PairingState>(IDLE)
  const update = useUpdateState()
  const pairingRef = React.useRef(false)
  const inputRef = React.useRef<HTMLInputElement>(null)
  const panelRef = React.useRef<HTMLDivElement>(null)
  const contentRef = React.useRef<HTMLDivElement>(null)
  const replySeq = React.useRef(0)
  // Tab 補完の巡回状態（入力が変わったら捨てる）。
  const mentionCycle = React.useRef<MentionCycle | null>(null)
  // 既定の送信先（settings の state より新しいことがあるので ref でも持つ）。
  const defaultBotRef = React.useRef<string | null>(null)
  // 送信中（成功したときだけ送信先を既定へ戻す）。
  const pendingSendRef = React.useRef(false)

  const pushReply = React.useCallback((bot: string, text: string) => {
    setReplies((before) => {
      // 監視の Incoming と送信の Reply が同じ発言を二重に運ぶので、直近の同一文は捨てる。
      const now = Date.now()
      if (before.some((item) => item.bot === bot && item.text === text && now - item.at < 90_000)) {
        return before
      }
      const next = [{ id: ++replySeq.current, bot, text, at: now }, ...before]
      return next.slice(0, 20)
    })
  }, [])

  React.useEffect(() => {
    invoke<Settings>("get_settings")
      .then((loaded) => {
        setSettings(loaded)
        applyLanguage(loaded.language)
        invoke("set_language", { lang: resolveLanguage(loaded.language) }).catch(() => undefined)
      })
      .catch(() => undefined)
    startUpdateStore()
    // 先にイベントを購読してから refresh を呼ぶ。逆にすると、worker が返す
    // 最初の `bots` / `cards` が購読前に届いて取りこぼす（Windows で実際に起きた）。
    const unlisten = listen<WorkerEvent>("worker-event", (payload) => {
      const event = normalizeEvent(payload.payload)
      if (event === null) return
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
          if (pendingSendRef.current) {
            pendingSendRef.current = false
            // 成功した送信だけ、送信先を既定（未設定なら未設定）へ戻す。
            setTarget((current) => targetAfterSend(true, current, defaultBotRef.current))
          }
          break
        case "incoming":
          pushReply(event.data.bot, event.data.text)
          break
        case "cards":
          setCards(event.data)
          break
        case "error": {
          // 失敗した送信は宛先を残す（同じ宛先で再送できるように）。
          pendingSendRef.current = false
          const wasPairing = pairingRef.current
          const message = describeError(event.data, wasPairing ? "pair" : "other")
          setStatus(message)
          toast.error(message)
          setBusy(false)
          pairingRef.current = false
          setPairing(wasPairing ? failPairing(message) : IDLE)
          break
        }
        case "done":
          // 返信を伴わない操作（status など）でフラグを残さない。
          pendingSendRef.current = false
          setBusy(false)
          pairingRef.current = false
          setPairing((before) => (before.status === "waiting" ? finishPairing() : before))
          break
      }
    })
    // 購読が確立してから状態を取り直す（取りこぼし防止）。
    unlisten
      .then(() => {
        invoke("refresh").catch(() => undefined)
      })
      .catch(() => {
        invoke("refresh").catch(() => undefined)
      })
    return () => {
      unlisten.then((dispose) => dispose()).catch(() => undefined)
    }
  }, [pushReply])

  React.useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" || (event.key === "ArrowLeft" && detail)) {
        if (settingsOpen) {
          setSettingsOpen(false)
          setSettingsAction(null)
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
        setSettingsAction(null)
        setSettingsOpen(true)
      }
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [detail, settingsOpen])

  React.useEffect(() => {
    if (settings) {
      document.documentElement.dataset.accent = settings.accent || "blue"
      // 起動時は設定の既定の送信先を使う（未設定なら選ぶまで送らない）。
      defaultBotRef.current = settings.defaultBot || null
      setTarget((before) => before ?? (settings.defaultBot || null))
    }
  }, [settings])

  React.useEffect(() => {
    if (!settings) return
    const root = document.documentElement
    const apply = () =>
      root.classList.toggle(
        "dark",
        settings.theme === "dark" ||
          (settings.theme !== "light" && window.matchMedia("(prefers-color-scheme: dark)").matches),
      )
    apply()
    const media = window.matchMedia("(prefers-color-scheme: dark)")
    if (settings.theme === "system") {
      media.addEventListener("change", apply)
      return () => media.removeEventListener("change", apply)
    }
  }, [settings])

  React.useEffect(() => {
    if (settingsOpen) {
      invoke<Settings>("get_settings").then(setSettings).catch(() => undefined)
    }
  }, [settingsOpen])

  React.useEffect(() => {
    if (detail === null) inputRef.current?.focus()
  }, [detail, settingsOpen])

  // 中身の高さに合わせて窓を伸縮する（最大 560）。
  React.useEffect(() => {
    const content = contentRef.current
    if (!content) return
    let frame = 0
    const measure = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => {
        // クランプと枠の補正は Rust 側（resize_window）だけで行う。
        const natural = content.getBoundingClientRect().height
        invoke("resize_window", { height: windowHeightRequest(natural) }).catch(() => undefined)
      })
    }
    const observer = new ResizeObserver(measure)
    observer.observe(content)
    measure()
    return () => {
      cancelAnimationFrame(frame)
      observer.disconnect()
    }
  }, [detail, cards, replies, lines, bots, input, settingsOpen, busy])

  // `@名` の補完中だけ mention 扱い。`@名 文` は送信先を本文に持つ普通の文。
  const mention = mentionPrefix(input)
  const sending = input.trim() !== "" && mention === null
  const targetName = target ?? t("app.target.none")
  // 送信行に出す宛先。本文の `@名` が優先（v0.6.3。表示と送信を一致させる）。
  const effectiveTarget = mentionTarget(input) ?? target

  const startPairing = React.useCallback(() => {
    pairingRef.current = true
    setPairing(beginPairing())
    setBusy(true)
  }, [])

  const submitText = React.useCallback(
    (text: string) => {
      // 送信先が無いのに素の文を送ろうとしたら、どこにも送らずに案内する。
      if (!decideSend(target, text).ok) {
        setInput("")
        const message = t("app.send.no_target")
        setStatus(message)
        toast.error(message)
        return
      }
      // 本文の `@Bot名` を宛先として消費する（既定の宛先を二重に付けない）。
      const plan = planSend(target, text)
      setInput("")
      setBusy(true)
      // 返信が来たら送信先を既定へ戻す（失敗したときは戻さない）。
      pendingSendRef.current = true
      // コマンドの判定は `@` を除いた本文で行う（`@bob status` は status）。
      // `pair` の単独入力と `pair dsbot://...` はどちらもバックエンドでペアリングになる。
      if (plan.command === "pair") {
        startPairing()
      } else if (plan.command === "update") {
        setSettingsAction("update")
        setSettingsOpen(true)
        setBusy(false)
      } else {
        // 別の操作を始めたら、前回のペアリング失敗の案内は片付ける。
        setPairing((before) => (before.status === "failed" ? IDLE : before))
      }
      invoke("submit", { input: plan.input }).catch((error) => {
        toast.error(String(error))
        setBusy(false)
      })
    },
    [target, startPairing, t],
  )

  const runAction = React.useCallback((action: "status" | "pair" | "settings" | "update" | "quit") => {
    if (action === "settings") {
      setSettingsAction(null)
      setSettingsOpen(true)
      return
    }
    if (action === "update") {
      // 設定の「更新」欄へ push 遷移して、そのまま確認を始める。
      invoke<Settings>("get_settings").then(setSettings).catch(() => undefined)
      setSettingsAction("update")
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
      startPairing()
      invoke("pair_from_clipboard").catch((error) => {
        const message = describeError(String(error), "pair")
        pairingRef.current = false
        setPairing(failPairing(message))
        toast.error(message)
        setBusy(false)
      })
    }
  }, [startPairing])

  const selectBot = (name: string) => {
    setTarget(name)
    setInput("")
    if (persistsDefault("list")) {
      // 一覧の「送信先にする」は「既定を選ぶ」操作なので保存する。
      defaultBotRef.current = name
      invoke("set_default_bot", { bot: name }).catch(() => undefined)
    }
    inputRef.current?.focus()
  }

  /** `@` の候補一覧から選ぶ = 今回の送信だけの宛先（既定には保存しない）。 */
  const selectTemporaryBot = (name: string) => {
    setTarget(name)
    setInput("")
    mentionCycle.current = null
    inputRef.current?.focus()
  }

  const cardCount = cards.questions.length + cards.views.length
  const mentionCandidates =
    mention === null ? [] : filterMentionCandidates(bots, mention)

  return (
    <TooltipProvider delayDuration={200}>
      <div ref={panelRef} className="baton-panel">
        <Toaster position="top-center" theme="system" richColors closeButton />

        <div ref={contentRef} className="flex flex-col">
        {settingsOpen && settings ? (
          <SettingsScreen
            settings={settings}
            bots={bots}
            initialAction={settingsAction}
            onClose={() => {
              setSettingsOpen(false)
              setSettingsAction(null)
            }}
            onSaved={(saved) => {
              setSettings(saved)
              setSettingsOpen(false)
            }}
          />
        ) : detail ? (
          <DetailScreen
            detail={detail}
            onBack={() => setDetail(null)}
            onSent={() => {
              setBusy(true)
              setDetail(null)
            }}
          />
        ) : (
          <>
            <header
              data-tauri-drag-region
              className="flex h-11 shrink-0 items-center gap-2.5 border-b border-border/60 px-4 text-[13px] text-muted-foreground"
            >
              <span data-tauri-drag-region className="text-[14px] font-semibold text-foreground/90">
                Baton
              </span>
              <span className="text-muted-foreground/70">{settings?.version ?? ""}</span>
              <div className="ml-auto flex items-center gap-2" data-tauri-drag-region>
                <Tooltip>
                  <TooltipTrigger asChild>
                    <button
                      data-testid="target-chip"
                      onClick={() => {
                        setTarget(null)
                        inputRef.current?.focus()
                      }}
                      className="flex items-center gap-1.5 rounded-full border border-border/70 bg-muted/40 px-2.5 py-1 text-[12.5px] text-foreground transition hover:bg-muted"
                    >
                      <ArrowRight className="h-3.5 w-3.5 text-primary" />
                      <span className="max-w-[140px] truncate">{targetName}</span>
                    </button>
                  </TooltipTrigger>
                  <TooltipContent>{t("app.target.tooltip")}</TooltipContent>
                </Tooltip>
                <button
                  data-testid="settings-button"
                  onClick={() => {
                    invoke<Settings>("get_settings").then(setSettings).catch(() => undefined)
                    setSettingsAction(null)
                    setSettingsOpen(true)
                  }}
                  className="rounded-md p-1.5 hover:bg-accent"
                  aria-label={t("app.settings.aria")}
                >
                  <Settings2 className="h-4 w-4" />
                </button>
              </div>
            </header>

            <Command shouldFilter={false} className="flex min-h-0 flex-1 flex-col">
              <div className="flex items-center gap-3 border-b border-border/60 px-4 py-3.5">
                <Search className="h-5 w-5 shrink-0 text-muted-foreground" />
                <Command.Input
                  data-testid="cmd-input"
                  ref={inputRef}
                  value={input}
                  onValueChange={(value) => {
                    mentionCycle.current = null
                    setInput(value)
                  }}
                  onKeyDown={(event) => {
                    if (
                      event.key !== "Tab" ||
                      event.shiftKey ||
                      event.altKey ||
                      event.ctrlKey ||
                      event.metaKey
                    ) {
                      return
                    }
                    const completion = completeMention(input, bots, mentionCycle.current)
                    if (completion === null) return // 候補なし / @ なしは既定の Tab に任せる
                    event.preventDefault()
                    mentionCycle.current = completion.cycle
                    // `@` は一時的な宛先。既定の送信先には保存しない（v0.6.2）。
                    setInput(completion.value)
                  }}
                  placeholder={
                    target === null
                      ? t("app.placeholder.none")
                      : t("app.placeholder", { target: targetName })
                  }
                  className="h-7 w-full bg-transparent text-[18px] outline-none placeholder:text-muted-foreground/70"
                />
                <Kbd>Esc</Kbd>
              </div>

              <div className="relative min-h-0">
              <PairingPanel state={pairing} />
              {update?.status === "ready" && update.version ? (
                <div
                  data-testid="update-banner"
                  className="mx-2 mt-2 flex items-center gap-2.5 rounded-lg border border-emerald-500/40 bg-emerald-500/10 px-3 py-2 text-[13px]"
                >
                  <span className="min-w-0 flex-1 truncate">
                    {t("app.update.ready", { version: update.version })}
                  </span>
                  <Button
                    data-testid="update-restart"
                    className="h-8 px-3 text-[13px]"
                    onClick={() => invoke("update_restart").catch(() => undefined)}
                  >
                    {t("app.update.restart")}
                  </Button>
                </div>
              ) : null}
              <Command.List className="overflow-y-auto px-2 py-2" style={{ maxHeight: 418 }}>
                <Command.Empty className="px-3 py-8 text-center text-[14px] text-muted-foreground">
                  {t("app.empty")}
                </Command.Empty>

                {sending && (
                  <Group heading={t("app.group.send")}>
                    <Row
                      value={`send ${input}`}
                      kind="action" id="send"
                      onSelect={() => submitText(input)}
                      icon={<Send className="h-4 w-4 text-primary" />}
                      title={
                        effectiveTarget === null
                          ? t("app.send.title.none")
                          : t("app.send.title", { target: effectiveTarget })
                      }
                      subtitle={input}
                      badge={<Badge>Enter</Badge>}
                    />
                  </Group>
                )}

                {mention !== null && (
                  <Group heading="Bot">
                    {mentionCandidates.map((name) => (
                      <Row
                        key={name}
                        value={`bot ${name}`}
                        kind="bot"
                        id={name}
                        onSelect={() => selectTemporaryBot(name)}
                        icon={<Avatar name={name} />}
                        title={name}
                        subtitle={t("app.bot.send_to")}
                        badge={target === name ? <Badge variant="success">選択中</Badge> : undefined}
                      />
                    ))}
                  </Group>
                )}

                {mention === null && cardCount > 0 && (
                  <Group heading={t("app.group.questions", { count: cardCount })} tone="warn">
                    {cards.questions.map((question) => (
                      <Row
                        key={question.id}
                        value={`question ${question.id} ${question.question}`}
                      kind="card" id={question.id}
                        onSelect={() => setDetail({ kind: "question", card: question })}
                        icon={<Avatar name={question.bot} />}
                        title={question.question}
                        subtitle={`${question.bot}・${question.multiSelect ? t("app.card.multi") : t("app.card.single")}${question.allowCustom ? `・${t("app.card.custom")}` : ""}`}
                        badge={<Badge variant="warn">{t("app.card.question")}</Badge>}
                      />
                    ))}
                    {cards.views.map((view) => (
                      <Row
                        key={view.id}
                        value={`view ${view.id} ${view.title}`}
                      kind="card" id={view.id}
                        onSelect={() => setDetail({ kind: "view", card: view })}
                        icon={<Avatar name={view.bot} />}
                        title={view.title}
                        subtitle={`${view.bot}・${view.form ? t("app.card.form") : t("app.card.confirm")}`}
                        badge={<Badge variant="warn">{t("app.card.card")}</Badge>}
                      />
                    ))}
                  </Group>
                )}

                {mention === null && replies.length > 0 && (
                  <Group heading={t("app.group.replies")}>
                    {replies.map((reply) => (
                      <Row
                        key={reply.id}
                        value={`reply ${reply.id} ${reply.text}`}
                      kind="reply" id={String(reply.id)}
                        onSelect={() => setDetail({ kind: "reply", reply })}
                        icon={<Avatar name={reply.bot} />}
                        title={summary(reply.text)}
                        subtitle={`${reply.bot}・${timeOf(reply.at)}`}
                        badge={<ChevronRight className="h-4 w-4 text-muted-foreground" />}
                      />
                    ))}
                  </Group>
                )}

                {mention === null && lines.length > 0 && (
                  <Group heading={t("app.group.output")}>
                    <div className="mx-2 mb-1 rounded-lg border border-border/50 bg-muted/30 px-3.5 py-2.5 font-mono text-[12.5px] leading-relaxed text-muted-foreground">
                      {lines.slice(-12).map((line, index) => (
                        <div key={`${index}-${line}`}>{line}</div>
                      ))}
                    </div>
                  </Group>
                )}

                {mention === null && bots.length > 0 && (
                  <Group heading={t("app.group.bots")}>
                    {bots.map((name) => (
                      <Row
                        key={name}
                        value={`bot ${name}`}
                        kind="bot"
                        id={name}
                        onSelect={() => selectBot(name)}
                        icon={<Avatar name={name} />}
                        title={name}
                        subtitle={t("app.bot.make_target")}
                        badge={target === name ? <Badge variant="success">選択中</Badge> : undefined}
                      />
                    ))}
                  </Group>
                )}

                {mention === null && (
                  <Group heading={t("app.group.actions")}>
                    <Row
                      value="action status"
                      kind="action" id="status"
                      onSelect={() => runAction("status")}
                      icon={<Terminal className="h-4 w-4 text-muted-foreground" />}
                      title={t("app.action.status.title")}
                      subtitle={t("app.action.status.sub")}
                    />
                    <Row
                      value="action pair"
                      kind="action" id="pair"
                      onSelect={() => runAction("pair")}
                      icon={<QrCode className="h-4 w-4 text-muted-foreground" />}
                      title={t("app.action.pair.title")}
                      subtitle={t("app.action.pair.sub")}
                    />
                    <Row
                      value="action update 更新を確認 update"
                      kind="action" id="update"
                      onSelect={() => runAction("update")}
                      icon={<Download className="h-4 w-4 text-muted-foreground" />}
                      title={t("app.action.update.title")}
                      subtitle={t("app.action.update.sub")}
                    />
                    <Row
                      value="action settings"
                      kind="action" id="settings"
                      onSelect={() => runAction("settings")}
                      icon={<Cog className="h-4 w-4 text-muted-foreground" />}
                      title={t("app.action.settings.title")}
                      subtitle={t("app.action.settings.sub")}
                      badge={<Kbd>⌘ ,</Kbd>}
                    />
                    <Row
                      value="action quit"
                      kind="action" id="quit"
                      onSelect={() => runAction("quit")}
                      icon={<X className="h-4 w-4 text-muted-foreground" />}
                      title={t("app.action.quit.title")}
                      subtitle={t("app.action.quit.sub")}
                    />
                  </Group>
                )}
              </Command.List>
              <div className="pointer-events-none absolute inset-x-0 bottom-0 h-6 bg-gradient-to-t from-background via-background/80 to-transparent" />
              </div>
            </Command>

            <footer className="flex h-9 shrink-0 items-center gap-2 border-t border-border/60 px-4 text-[12px] text-muted-foreground">
              <span
                data-testid="conn-status"
                className={cn(
                  "h-1.5 w-1.5 rounded-full",
                  busy || cardCount > 0 ? "bg-amber-400" : "bg-emerald-400",
                )}
              />
              <span className="max-w-[430px] truncate">
                {busy ? t("app.busy") : watchStatus || status || t("app.preparing")}
              </span>
              <div className="ml-auto flex items-center gap-3">
                <span className="flex items-center gap-1">
                  <Kbd>↑↓</Kbd> {t("app.hint.move")}
                </span>
                <span className="flex items-center gap-1">
                  <Kbd>↵</Kbd> {t("app.hint.open")}
                </span>
                <span className="flex items-center gap-1">
                  <Kbd>@</Kbd> {t("app.hint.bot")}
                </span>
                <span className="flex items-center gap-1">
                  <Kbd>Esc</Kbd> {t("app.hint.hide")}
                </span>
              </div>
            </footer>
          </>
        )}
        </div>

      </div>
    </TooltipProvider>
  )
}

/* ---------------- 部品 ---------------- */

function Group({
  heading,
  tone,
  children,
}: {
  heading: string
  tone?: "warn"
  children: React.ReactNode
}) {
  return (
    <Command.Group
      heading={heading}
      className={cn(
        "[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:pb-1 [&_[cmdk-group-heading]]:pt-2",
        "[&_[cmdk-group-heading]]:text-[12px] [&_[cmdk-group-heading]]:font-medium",
        tone === "warn"
          ? "[&_[cmdk-group-heading]]:text-amber-500"
          : "[&_[cmdk-group-heading]]:text-muted-foreground",
      )}
    >
      {children}
    </Command.Group>
  )
}

function Row({
  value,
  kind,
  id,
  onSelect,
  icon,
  title,
  subtitle,
  badge,
}: {
  value: string
  kind: "card" | "reply" | "bot" | "action"
  id: string
  onSelect: () => void
  icon: React.ReactNode
  title: string
  subtitle?: string
  badge?: React.ReactNode
}) {
  return (
    <Command.Item
      value={value}
      data-testid="cmd-row"
      data-kind={kind}
      data-id={id}
      onSelect={onSelect}
      className="flex items-center gap-3 rounded-lg px-2.5 py-2 data-[selected=true]:bg-accent/70"
    >
      {icon}
      <div className="min-w-0 flex-1">
        <div className="truncate text-[14.5px] font-medium leading-snug">{title}</div>
        {subtitle && (
          <div className="truncate text-[12.5px] leading-snug text-muted-foreground">{subtitle}</div>
        )}
      </div>
      {badge}
    </Command.Item>
  )
}

/* ---------------- push 遷移の詳細 ---------------- */

function DetailScreen({
  detail,
  onBack,
  onSent,
}: {
  detail: Detail
  onBack: () => void
  onSent: () => void
}) {
  const { t } = useTranslation()
  const [selected, setSelected] = React.useState<string[]>([])
  const [custom, setCustom] = React.useState("")
  const [inputs, setInputs] = React.useState<Record<string, unknown>>(() =>
    detail.kind === "view"
      ? Object.fromEntries(detail.card.inputs.map((spec) => [inputId(spec), inputDefault(spec)]))
      : {},
  )
  const [fields, setFields] = React.useState<Record<string, string>>(() =>
    detail.kind === "view" && detail.card.form
      ? Object.fromEntries(detail.card.form.fields.map((field) => [field.id, field.value ?? ""]))
      : {},
  )

  const crumb =
    detail.kind === "reply"
      ? [detail.reply.bot, t("detail.reply")]
      : [detail.card.bot, detail.kind === "question" ? detail.card.question : detail.card.title]

  const answerQuestion = (labels: string[], freeText: string) => {
    if (detail.kind !== "question") return
    if (labels.length === 0 && freeText.trim() === "") return
    invoke("answer_question", {
      sessionId: detail.card.sessionId,
      questionId: detail.card.id,
      selected: labels,
      custom: freeText.trim(),
    })
      .then(onSent)
      .catch((error) => toast.error(String(error)))
  }

  const answerView = (action: string, values: Record<string, unknown>) => {
    if (detail.kind !== "view") return
    const payload = Object.keys(inputs).length > 0 ? { ...values, inputs } : values
    invoke("answer_view", {
      sessionId: detail.card.sessionId,
      viewId: detail.card.id,
      action,
      values: payload,
    })
      .then(onSent)
      .catch((error) => toast.error(String(error)))
  }

  // 固定アクションバーの主操作（reply は無し）
  let submitLabel: string | null = null
  let submitDisabled = false
  let submit: (() => void) | null = null
  if (detail.kind === "question") {
    const card = detail.card
    const canSubmit = (card.multiSelect && selected.length > 0) || (card.allowCustom && custom.trim() !== "")
    if (card.multiSelect || card.allowCustom) {
      submitLabel = card.multiSelect
        ? t("detail.submit.multi", { count: selected.length })
        : t("detail.submit.free")
      submitDisabled = !canSubmit
      submit = () => answerQuestion(selected, custom)
    }
  } else if (detail.kind === "view") {
    const card = detail.card
    if (card.form) {
      submitLabel = card.form.submitLabel
      submit = () =>
        answerView(
          card.form!.action,
          Object.fromEntries(
            card.form!.fields.map((field) => [
              field.id,
              field.readOnly ? field.value : fields[field.id] ?? "",
            ]),
          ),
        )
    } else if (card.actions.length > 0) {
      const action = card.actions[0]
      submitLabel = action.label
      submit = () => answerView(action.action, action.values as Record<string, unknown>)
    }
  }

  const cancelLabel =
    detail.kind === "view" && detail.card.form ? detail.card.form.cancelLabel : t("detail.back")
  const cancel = () => {
    if (detail.kind === "view" && detail.card.form) {
      answerView(detail.card.form.action, { canceled: true })
    } else {
      onBack()
    }
  }

  React.useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "Enter" && submit && !submitDisabled) {
        event.preventDefault()
        submit()
      }
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  })

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex h-11 shrink-0 items-center gap-2 border-b border-border/60 px-3">
        <button
          data-testid="detail-back"
          onClick={onBack}
          className="flex items-center gap-1 rounded-md px-1.5 py-1 text-[13px] text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <ArrowLeft className="h-4 w-4" /> {t("detail.back")}
        </button>
        <div className="ml-1 flex min-w-0 items-center gap-1.5 text-[13px]">
          <span className="truncate text-muted-foreground">{crumb[0]}</span>
          <ChevronRight className="h-3.5 w-3.5 shrink-0 text-muted-foreground/60" />
          <span className="truncate font-medium text-foreground">{crumb[1]}</span>
        </div>
        <span className="ml-auto flex items-center gap-1 text-[11.5px] text-muted-foreground">
          <Kbd>Esc</Kbd> {t("detail.back")}
        </span>
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4" style={{ maxHeight: 440 }}>
        {detail.kind === "question" && (
          <QuestionBody
            question={detail.card}
            selected={selected}
            custom={custom}
            onToggle={(label) =>
              setSelected((before) =>
                before.includes(label)
                  ? before.filter((item) => item !== label)
                  : [...before, label],
              )
            }
            onSingle={(label) => answerQuestion([label], "")}
            onCustom={setCustom}
          />
        )}
        {detail.kind === "view" && (
          <ViewBody
            view={detail.card}
            inputs={inputs}
            fields={fields}
            onInput={(id, value) => setInputs((before) => ({ ...before, [id]: value }))}
            onField={(id, value) => setFields((before) => ({ ...before, [id]: value }))}
            onAction={answerView}
          />
        )}
        {detail.kind === "reply" && <ReplyBody reply={detail.reply} />}
      </div>

      <div className="flex shrink-0 items-center justify-end gap-2 border-t border-border/60 bg-card/60 px-4 py-2.5">
        <Button
          data-testid="action-cancel"
          variant="ghost"
          className="h-9 px-3 text-[14px]"
          onClick={cancel}
        >
          {cancelLabel}
        </Button>
        {submitLabel && submit && (
          <Button
            data-testid="action-submit"
            className="h-9 gap-2 px-4 text-[14px]"
            onClick={submit}
            disabled={submitDisabled}
          >
            {submitLabel}
            <span className="ml-1 flex items-center gap-0.5 opacity-80">
              <Kbd>{IS_MAC ? "⌘" : "Ctrl"}</Kbd>
              <Kbd>↵</Kbd>
            </span>
          </Button>
        )}
      </div>
    </div>
  )
}

function ReplyBody({ reply }: { reply: Reply }) {
  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2.5">
        <Avatar name={reply.bot} />
        <div>
          <div className="text-[14.5px] font-medium">{reply.bot}</div>
          <div className="text-[12px] text-muted-foreground">{timeOf(reply.at)}</div>
        </div>
      </div>
      <div className="markdown text-foreground/90">
        <ReactMarkdown remarkPlugins={[remarkGfm]}>{reply.text}</ReactMarkdown>
      </div>
    </div>
  )
}

function QuestionBody({
  question,
  selected,
  custom,
  onToggle,
  onSingle,
  onCustom,
}: {
  question: Question
  selected: string[]
  custom: string
  onToggle: (label: string) => void
  onSingle: (label: string) => void
  onCustom: (value: string) => void
}) {
  const { t } = useTranslation()
  return (
    <div className="space-y-5">
      <div className="space-y-1.5">
        <h2 className="text-[17px] font-semibold leading-snug">{question.question}</h2>
        <p className="text-[12.5px] text-muted-foreground">
          {question.bot}
          {question.multiSelect ? t("detail.multi.hint") : ""}
        </p>
        {question.detail && (
          <p className="text-[13.5px] leading-relaxed text-muted-foreground">{question.detail}</p>
        )}
      </div>

      <div className="flex flex-wrap gap-2">
        {question.options.map((option) => {
          const isSelected = selected.includes(option.label)
          if (question.multiSelect) {
            return (
              <label
                key={option.label}
                data-testid="card-option"
                data-value={option.label}
                className={cn(
                  "flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-[14px] transition",
                  isSelected
                    ? "border-primary/60 bg-primary/10"
                    : "border-border hover:bg-accent",
                )}
              >
                <Checkbox checked={isSelected} onCheckedChange={() => onToggle(option.label)} />
                <span>{option.label}</span>
                {option.description && (
                  <span className="text-[12px] text-muted-foreground">{option.description}</span>
                )}
              </label>
            )
          }
          return (
            <Button
              key={option.label}
              data-testid="card-option"
              data-value={option.label}
              variant="outline"
              className="h-9 px-3.5 text-[14px]"
              onClick={() => onSingle(option.label)}
              title={option.description ?? undefined}
            >
              {option.label}
            </Button>
          )
        })}
      </div>

      {question.allowCustom && (
        <div className="space-y-2">
          <label className="text-[12.5px] font-medium text-muted-foreground">{t("detail.custom.label")}</label>
          <Textarea
            data-testid="form-field-custom"
            value={custom}
            onChange={(event) => onCustom(event.target.value)}
            placeholder={t("detail.custom.placeholder")}
            className="text-[14px]"
          />
        </div>
      )}
    </div>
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
    <div className="space-y-5">
      <div className="space-y-1">
        <h2 className="text-[17px] font-semibold leading-snug">{view.title}</h2>
        <p className="text-[12.5px] text-muted-foreground">{view.bot}</p>
        {view.notes.map((note) => (
          <p key={note} className="text-[13.5px] leading-relaxed text-muted-foreground">
            {note}
          </p>
        ))}
      </div>

      {view.inputs.length > 0 && (
        <div className="space-y-3 rounded-xl border border-border/60 px-4 py-3.5">
          {view.inputs.map((spec) => (
            <InputRow
              key={inputId(spec)}
              spec={spec}
              value={inputs[inputId(spec)]}
              onChange={onInput}
            />
          ))}
        </div>
      )}

      {view.form && (
        <div className="space-y-3">
          {view.form.fields.map((field) => (
            <div key={field.id} className="space-y-1.5">
              <label className="text-[12.5px] font-medium text-muted-foreground">
                {field.label}
              </label>
              {field.readOnly ? (
                <p
                  data-testid={`form-field-${field.id}`}
                  className="rounded-lg border border-border/50 bg-muted/40 px-3 py-2 text-[14px]"
                >
                  {field.value}
                </p>
              ) : field.multiline ? (
                <Textarea
                  data-testid={`form-field-${field.id}`}
                  value={fields[field.id] ?? ""}
                  placeholder={field.placeholder ?? ""}
                  className="text-[14px]"
                  onChange={(event) => onField(field.id, event.target.value)}
                />
              ) : (
                <Input
                  data-testid={`form-field-${field.id}`}
                  value={fields[field.id] ?? ""}
                  placeholder={field.placeholder ?? ""}
                  className="h-9 text-[14px]"
                  onChange={(event) => onField(field.id, event.target.value)}
                />
              )}
            </div>
          ))}
        </div>
      )}

      {view.actions.length > 1 && (
        <div className="flex flex-wrap gap-2">
          {view.actions.slice(1).map((action: CardAction) => (
            <Button
              key={`${action.action}-${action.label}`}
              variant="outline"
              className="h-9 px-4 text-[14px]"
              onClick={() => onAction(action.action, action.values as Record<string, unknown>)}
            >
              {action.label}
            </Button>
          ))}
        </div>
      )}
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
      <div className="flex items-center gap-3" data-testid={`form-field-${node.id}`}>
        <span className="w-24 shrink-0 text-[13px] text-muted-foreground">{node.label}</span>
        <Slider
          value={[current]}
          min={node.min}
          max={node.max}
          step={node.step ?? 1}
          onValueChange={([next]) => onChange(node.id, next)}
        />
        <span className="w-16 text-right font-mono text-[13px]">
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
      <div className="flex items-center gap-3" data-testid={`form-field-${node.id}`}>
        <span className="w-24 shrink-0 text-[13px] text-muted-foreground">{node.label}</span>
        <Input
          type="number"
          value={current}
          min={node.min ?? undefined}
          max={node.max ?? undefined}
          step={node.step ?? 1}
          onChange={(event) => onChange(node.id, Number(event.target.value))}
          className="h-8 w-24 text-[13.5px]"
        />
        {node.unit && <span className="text-[13px] text-muted-foreground">{node.unit}</span>}
      </div>
    )
  }
  if ("choice" in spec) {
    const node = spec.choice
    const current = typeof value === "string" ? value : node.value
    return (
      <div className="flex items-center gap-3" data-testid={`form-field-${node.id}`}>
        <span className="w-24 shrink-0 text-[13px] text-muted-foreground">{node.label}</span>
        <Select value={current} onValueChange={(next) => onChange(node.id, next)}>
          <SelectTrigger className="h-8 w-44 text-[13.5px]">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {node.options.map((option) => (
              <SelectItem key={option.value} value={option.value} className="text-[13.5px]">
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
    <div className="flex items-center gap-3" data-testid={`form-field-${node.id}`}>
      <span className="w-24 shrink-0 text-[13px] text-muted-foreground">{node.label}</span>
      <Switch checked={current} onCheckedChange={(next) => onChange(node.id, next)} />
    </div>
  )
}

/** Bot の一覧から選ぶ。「未設定」も選べる。 */
function BotSelect({
  testid,
  value,
  bots,
  onChange,
}: {
  testid: string
  value: string
  bots: string[]
  onChange: (value: string) => void
}) {
  const { t } = useTranslation()
  const none = "__none__"
  const options = Array.from(new Set([...bots, value].filter((name) => name !== "")))
  return (
    <Select
      value={value === "" ? none : value}
      onValueChange={(next) => onChange(next === none ? "" : next)}
    >
      <SelectTrigger data-testid={testid} className="h-9 text-[14px]">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={none} className="text-[14px]">
          {t("settings.none")}
        </SelectItem>
        {options.map((name) => (
          <SelectItem key={name} value={name} className="text-[14px]">
            {name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

/* ---------------- 設定 ---------------- */

const HOTKEYS = ["Alt+Space", "Ctrl+Space", "Ctrl+Shift+Space", "Alt+K", "Super+Space"]
const ACCENTS = ["blue", "violet", "green", "orange", "rose"]
const THEME_VALUES = ["system", "dark", "light"] as const

function SettingsScreen({
  settings,
  bots,
  initialAction,
  onClose,
  onSaved,
}: {
  settings: Settings
  bots: string[]
  initialAction?: "update" | null
  onClose: () => void
  onSaved: (settings: Settings) => void
}) {
  const { t } = useTranslation()
  const [draft, setDraft] = React.useState<Settings>(settings)
  const [saving, setSaving] = React.useState(false)

  React.useEffect(() => setDraft(settings), [settings])
  React.useEffect(() => {
    if (initialAction === "update") {
      checkForUpdates().catch(() => undefined)
    }
    // 開いたときの一度だけ。以後は「更新を確認」で明示的に始める。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const save = () => {
    setSaving(true)
    invoke<Settings>("save_settings", { settings: draft })
      .then((saved) => {
        onSaved(saved)
        toast.success(t("settings.saved"))
      })
      .catch((error) => toast.error(String(error)))
      .finally(() => setSaving(false))
  }

  return (
    <div data-testid="settings-dialog" className="flex min-h-0 flex-1 flex-col">
      <header className="flex h-11 shrink-0 items-center gap-2 border-b border-border/60 px-3">
        <button
          data-testid="detail-back"
          onClick={onClose}
          className="flex items-center gap-1 rounded-md px-1.5 py-1 text-[13px] text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <ArrowLeft className="h-4 w-4" /> {t("detail.back")}
        </button>
        <span className="ml-1 text-[14px] font-semibold">{t("settings.title")}</span>
        <span className="ml-auto flex items-center gap-1 text-[11.5px] text-muted-foreground">
          <Kbd>Esc</Kbd> {t("detail.back")}
        </span>
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4" style={{ maxHeight: 440 }}>
        <div className="space-y-4">
          <Field label={t("settings.hotkey")}>
            <Select
              value={draft.hotkey}
              onValueChange={(value) => setDraft({ ...draft, hotkey: value })}
            >
              <SelectTrigger data-testid="settings-hotkey" className="h-9 text-[14px]">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {HOTKEYS.map((hotkey) => (
                  <SelectItem key={hotkey} value={hotkey} className="text-[14px]">
                    {hotkey}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Field>

          <Field label={t("settings.watch")}>
            <BotSelect
              testid="settings-watch"
              value={draft.watchBot}
              bots={bots}
              onChange={(value) => setDraft({ ...draft, watchBot: value })}
            />
          </Field>

          <Field label={t("settings.default_bot")}>
            <BotSelect
              testid="settings-default-bot"
              value={draft.defaultBot}
              bots={bots}
              onChange={(value) => setDraft({ ...draft, defaultBot: value })}
            />
          </Field>

          <Field label={t("settings.theme")}>
            <Select
              value={draft.theme}
              onValueChange={(value) => setDraft({ ...draft, theme: value })}
            >
              <SelectTrigger data-testid="settings-theme" className="h-9 text-[14px]">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {THEME_VALUES.map((theme) => (
                  <SelectItem key={theme} value={theme} className="text-[14px]">
                    {t(`theme.${theme}`)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Field>

          <Field label={t("settings.language")}>
            <Select
              value={draft.language}
              onValueChange={(value) => {
                const next = { ...draft, language: value }
                setDraft(next)
                const resolved = applyLanguage(value)
                invoke("set_language", { lang: resolved }).catch(() => undefined)
                // 選択した言語はすぐ保存する（キャンセルで表示と設定が食い違わないように）。
                invoke<Settings>("save_settings", { settings: next }).catch((error) =>
                  toast.error(String(error)),
                )
              }}
            >
              <SelectTrigger data-testid="settings-language" className="h-9 text-[14px]">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="auto" className="text-[14px]">
                  {t("settings.language.auto")}
                </SelectItem>
                <SelectItem value="ja" className="text-[14px]">
                  日本語
                </SelectItem>
                <SelectItem value="en" className="text-[14px]">
                  English
                </SelectItem>
                <SelectItem value="zh" className="text-[14px]">
                  简体中文
                </SelectItem>
              </SelectContent>
            </Select>
          </Field>

          <Field label={t("settings.accent")}>
            <div data-testid="settings-accent" className="flex items-center gap-2.5">
              {ACCENTS.map((accent) => (
                <button
                  key={accent}
                  onClick={() => setDraft({ ...draft, accent })}
                  className={cn(
                    "h-7 w-7 rounded-full border-2 transition",
                    draft.accent === accent ? "border-foreground" : "border-transparent",
                  )}
                  style={{ background: ACCENT_COLORS[accent] }}
                  aria-label={accent}
                />
              ))}
            </div>
          </Field>

          <div className="flex items-center justify-between rounded-xl border border-border/60 px-3.5 py-2.5">
            <div>
              <div className="text-[14px] font-medium">{t("settings.autostart")}</div>
              <div className="text-[12.5px] text-muted-foreground">{t("settings.autostart.desc")}</div>
            </div>
            <Switch
              data-testid="settings-autostart"
              checked={draft.autostart}
              onCheckedChange={(value) => setDraft({ ...draft, autostart: value })}
            />
          </div>

          <div className="space-y-3">
            <div className="flex items-center justify-between rounded-xl border border-border/60 px-3.5 py-2.5">
              <div>
                <div className="text-[14px] font-medium">{t("settings.update.auto")}</div>
                <div className="text-[12.5px] text-muted-foreground">{t("settings.update.auto.desc")}</div>
              </div>
              <Switch
                data-testid="settings-update-auto"
                checked={draft.updateCheck}
                onCheckedChange={(value) => setDraft({ ...draft, updateCheck: value })}
              />
            </div>
            <div className="flex items-center justify-between rounded-xl border border-border/60 px-3.5 py-2.5">
              <div>
                <div className="text-[14px] font-medium">{t("settings.update.apply")}</div>
                <div className="text-[12.5px] text-muted-foreground">{t("settings.update.apply.desc")}</div>
              </div>
              <Switch
                data-testid="settings-update-apply"
                checked={draft.updateApply}
                onCheckedChange={(value) => setDraft({ ...draft, updateApply: value })}
              />
            </div>
            <UpdatePanel version={draft.version} />
          </div>

          <div className="rounded-xl border border-border/60 bg-muted/30 px-3.5 py-2.5 text-[12.5px] text-muted-foreground">
            <div className="truncate">host: {draft.paired ? draft.hostName || t("settings.host.connected") : t("settings.host.unpaired")}</div>
            <div className="truncate">device: {draft.deviceId || "-"}</div>
            <div>version: {draft.version}</div>
          </div>
        </div>
      </div>

      <div className="flex shrink-0 items-center justify-end gap-2 border-t border-border/60 bg-card/60 px-4 py-2.5">
        <Button data-testid="action-cancel" variant="ghost" className="h-9 px-3 text-[14px]" onClick={onClose}>
          {t("settings.cancel")}
        </Button>
        <Button data-testid="action-submit" className="h-9 px-4 text-[14px]" onClick={save} disabled={saving}>
          {saving ? <Loader2 className="h-4 w-4 animate-spin" /> : <Check className="h-4 w-4" />}
          {t("settings.save")}
        </Button>
      </div>
    </div>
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
      <div className="text-[12.5px] font-medium text-muted-foreground">{label}</div>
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

export function summary(text: string, limit = 64): string {
  const first = text
    .split("\n")
    .map((line) => line.replace(/^[#>\-*\s]+/, "").trim())
    .find((line) => line.length > 0 && !line.startsWith("```"))
  const line = (first ?? text).replace(/[*_`\[\]]/g, "")
  return line.length > limit ? `${line.slice(0, limit)}…` : line
}

function timeOf(at: number): string {
  return new Date(at).toLocaleTimeString("ja-JP", { hour: "2-digit", minute: "2-digit" })
}
