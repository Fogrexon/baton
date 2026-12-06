// 更新の状態は 1 か所で持つ。update-banner と設定の「更新」欄は同じものを見る。
import * as React from "react"
import { invoke } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"

import i18n from "@/i18n"
import type { UpdateState } from "@/lib/types"

let current: UpdateState | null = null
let started = false
const listeners = new Set<() => void>()

export function getUpdateState(): UpdateState | null {
  return current
}

export function setUpdateState(next: UpdateState | null) {
  current = next
  for (const listener of Array.from(listeners)) listener()
}

export function subscribeUpdate(listener: () => void) {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function useUpdateState(): UpdateState | null {
  return React.useSyncExternalStore(subscribeUpdate, getUpdateState, getUpdateState)
}

/** 起動時に 1 回だけ。状態の購読とバックエンドへの問い合わせを始める。 */
export function startUpdateStore() {
  if (started) return
  started = true
  invoke<UpdateState>("update_status").then(setUpdateState).catch(() => undefined)
  listen<UpdateState>("update-state", (payload) => setUpdateState(payload.payload)).catch(
    () => undefined,
  )
}

export function resetUpdateStore() {
  started = false
  current = null
  for (const listener of Array.from(listeners)) listener()
}

export function checkForUpdates() {
  return invoke<UpdateState>("update_check")
    .then(setUpdateState)
    .catch((error) => {
      // 失敗してもアプリは止めない。理由は状態として出す。
      setUpdateState({
        status: "error",
        version: current?.version ?? null,
        notes: current?.notes ?? null,
        message: i18n.t("update.check_failed_detail", { error: String(error) }),
        lastChecked: current?.lastChecked ?? null,
        endpoint: current?.endpoint ?? "",
        canSelfUpdate: current?.canSelfUpdate ?? true,
        downloadUrl: current?.downloadUrl ?? "",
        downloaded: null,
        total: null,
      })
      throw error
    })
}

export function downloadUpdate() {
  return invoke("update_download")
}

export function cancelDownload() {
  return invoke<UpdateState>("update_cancel").then(setUpdateState)
}

export function restartToUpdate() {
  return invoke("update_restart")
}

export function openDownloadPage(url: string) {
  return invoke("open_release_page", { url })
}
