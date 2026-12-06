import * as React from "react"
import { AlertTriangle, Loader2 } from "lucide-react"

import { useTranslation } from "react-i18next"

import type { PairingState } from "@/lib/pairing"

/**
 * ペアリング中の進行表示と、失敗時の案内。
 * ステータス行だけでなく、画面の中にはっきり出す（W205）。
 */
export function PairingPanel({ state }: { state: PairingState }) {
  const { t } = useTranslation()
  if (state.status === "idle") return null

  if (state.status === "waiting") {
    return (
      <div
        data-testid="pairing-progress"
        className="mx-2 mt-2 flex items-center gap-2.5 rounded-lg border border-border/60 bg-muted/30 px-3 py-2 text-[13px] text-muted-foreground"
      >
        <Loader2 className="h-4 w-4 animate-spin text-primary" />
        {t("pairing.waiting")}
      </div>
    )
  }

  return (
    <div
      data-testid="pairing-error"
      role="alert"
      className="mx-2 mt-2 flex gap-2.5 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2.5 text-[13px] leading-relaxed"
    >
      <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
      <div className="space-y-1">
        <div className="font-medium text-amber-200/90 dark:text-amber-300">{t("pairing.failed")}</div>
        <p data-testid="pairing-hint" className="text-foreground/85">
          {state.message}
        </p>
      </div>
    </div>
  )
}
