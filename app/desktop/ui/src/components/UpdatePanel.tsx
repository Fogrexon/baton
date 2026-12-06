// 設定「更新」欄の手動の流れ。状態は lib/update.ts の 1 か所から見る。
import * as React from "react"
import ReactMarkdown from "react-markdown"
import { useTranslation } from "react-i18next"
import remarkGfm from "remark-gfm"
import { CircleAlert, Download, Loader2, RefreshCw, RotateCw, X } from "lucide-react"

import { Button } from "@/components/ui"
import {
  cancelDownload,
  checkForUpdates,
  downloadUpdate,
  openDownloadPage,
  restartToUpdate,
  useUpdateState,
} from "@/lib/update"
import type { UpdateState } from "@/lib/types"

const NOTES_LIMIT = 5

export function UpdatePanel({ version }: { version: string }) {
  const { t, i18n } = useTranslation()
  const update = useUpdateState()
  const [expanded, setExpanded] = React.useState(false)
  const status = update?.status ?? "idle"
  const busy = status === "checking" || status === "downloading"

  React.useEffect(() => {
    setExpanded(false)
  }, [update?.version])

  return (
    <div className="space-y-3 rounded-xl border border-border/60 px-3.5 py-3">
      <div className="flex items-center gap-2 text-[12.5px] font-medium text-muted-foreground">
        {t("update.title")}
        <span className="ml-auto font-normal">
          {t("update.current", { version })}
          {update?.lastChecked
            ? t("update.last_checked", {
                time: new Date(update.lastChecked).toLocaleString(
                  i18n.language === "ja" ? "ja-JP" : i18n.language === "zh" ? "zh-CN" : "en-US",
                ),
              })
            : t("update.never")}
        </span>
      </div>

      <div className="flex items-center gap-2">
        <Button
          data-testid="settings-update-check"
          variant="outline"
          className="h-8 px-3 text-[13px]"
          disabled={busy}
          onClick={() => checkForUpdates().catch(() => undefined)}
        >
          {status === "checking" ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <RefreshCw className="h-3.5 w-3.5" />
          )}
          {status === "checking" ? t("update.checking") : t("update.check")}
        </Button>
        {status === "downloading" && (
          <Button
            data-testid="update-cancel"
            variant="ghost"
            className="h-8 px-3 text-[13px]"
            onClick={() => cancelDownload().catch(() => undefined)}
          >
            <X className="h-3.5 w-3.5" />
            {t("update.cancel")}
          </Button>
        )}
      </div>

      {update && ["latest", "available", "ready", "error"].includes(update.status) ? (
        // e2e（Win試験）が理由を読むための安定した器。中身は update-status と同じ。
        <div data-testid="settings-update-message">
          <UpdateStatus update={update} />
        </div>
      ) : (
        <UpdateStatus update={update} />
      )}
      <UpdateNotes update={update} expanded={expanded} onExpand={() => setExpanded(true)} />

      {status === "downloading" && <UpdateProgress update={update} />}

      {status === "available" && update && (
        <div className="flex items-center gap-2">
          {update.canSelfUpdate ? (
            <Button
              data-testid="update-download"
              className="h-8 px-3 text-[13px]"
              onClick={() => downloadUpdate().catch(() => undefined)}
            >
              <Download className="h-3.5 w-3.5" />
              {t("update.download")}
            </Button>
          ) : (
            <Button
              data-testid="update-download-page"
              className="h-8 px-3 text-[13px]"
              onClick={() => openDownloadPage(update.downloadUrl).catch(() => undefined)}
            >
              <Download className="h-3.5 w-3.5" />
              {t("update.download_page")}
            </Button>
          )}
        </div>
      )}

      {status === "ready" && (
        <div className="flex items-center gap-2">
          <Button
            data-testid="update-restart"
            className="h-8 px-3 text-[13px]"
            onClick={() => restartToUpdate().catch(() => undefined)}
          >
            <RotateCw className="h-3.5 w-3.5" />
            {t("update.restart")}
          </Button>
        </div>
      )}

      {status === "error" && (
        <div className="flex items-center gap-2">
          <Button
            data-testid="update-retry"
            variant="outline"
            className="h-8 px-3 text-[13px]"
            onClick={() => {
              const retry = update?.version ? downloadUpdate() : checkForUpdates()
              retry.catch(() => undefined)
            }}
          >
            <RefreshCw className="h-3.5 w-3.5" />
            {t("update.retry")}
          </Button>
        </div>
      )}
    </div>
  )
}

function UpdateStatus({ update }: { update: UpdateState | null }) {
  const { t } = useTranslation()
  const status = update?.status ?? "idle"
  if (status === "idle" || status === "checking") {
    return (
      <p data-testid="update-status" className="text-[12.5px] text-muted-foreground">
        {status === "checking" ? t("update.status.checking") : t("update.status.idle")}
      </p>
    )
  }
  if (status === "downloading") {
    return (
      <p data-testid="update-status" className="text-[12.5px] text-muted-foreground">
        {update?.version
          ? t("update.status.downloading", { version: update.version })
          : t("update.status.downloading_plain")}
      </p>
    )
  }
  const text =
    status === "latest"
      ? update?.version
        ? t("update.status.latest", { version: update.version })
        : (update?.message ?? "")
      : (update?.message ??
        (status === "available" && update?.version
          ? t("update.status.available", { version: update.version })
          : ""))
  if (status === "error") {
    return (
      <p
        data-testid="update-status"
        className="flex items-start gap-1.5 whitespace-pre-wrap break-words text-[12.5px] text-destructive"
      >
        <CircleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
        <span>{update?.message ?? t("update.status.failed")}</span>
      </p>
    )
  }
  return (
    <p
      data-testid="update-status"
      className={
        status === "ready"
          ? "text-[12.5px] font-medium text-emerald-500"
          : "text-[12.5px] text-muted-foreground"
      }
    >
      {text}
    </p>
  )
}

function UpdateNotes({
  update,
  expanded,
  onExpand,
}: {
  update: UpdateState | null
  expanded: boolean
  onExpand: () => void
}) {
  const { t } = useTranslation()
  const notes = (update?.notes ?? "").trim()
  if (!notes || !update?.version || update.status === "ready" || update.status === "downloading") {
    return null
  }
  const lines = notes.split("\n")
  const long = lines.length > NOTES_LIMIT || notes.length > 400
  return (
    <div className="rounded-lg border border-border/50 bg-muted/30 px-3 py-2">
      <div
        data-testid="update-notes"
        className={long && !expanded ? "markdown relative max-h-[5.5rem] overflow-hidden" : "markdown"}
      >
        <ReactMarkdown remarkPlugins={[remarkGfm]}>{notes}</ReactMarkdown>
        {long && !expanded && (
          <div className="pointer-events-none absolute inset-x-0 bottom-0 h-8 bg-gradient-to-t from-muted to-transparent" />
        )}
      </div>
      {long && !expanded && (
        <button
          className="mt-1 text-[12px] text-primary hover:underline"
          onClick={onExpand}
        >
          {t("update.notes.more")}
        </button>
      )}
    </div>
  )
}

function UpdateProgress({ update }: { update: UpdateState | null }) {
  const downloaded = update?.downloaded ?? 0
  const total = update?.total ?? 0
  const percent = total > 0 ? Math.min(100, Math.round((downloaded / total) * 100)) : 0
  return (
    <div data-testid="update-progress" className="space-y-1.5">
      <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
        <div
          className="h-full rounded-full bg-primary transition-[width]"
          style={{ width: `${percent}%` }}
        />
      </div>
      <div className="flex items-center gap-2 text-[11.5px] text-muted-foreground">
        <span>
          {formatBytes(downloaded)}
          {total > 0 ? ` / ${formatBytes(total)}` : ""}
        </span>
        {total > 0 && <span className="ml-auto font-medium text-foreground">{percent}%</span>}
      </div>
    </div>
  )
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B"
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}
