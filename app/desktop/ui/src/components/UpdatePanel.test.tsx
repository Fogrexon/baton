// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react"
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest"

const harness = vi.hoisted(() => ({
  calls: [] as { cmd: string; args?: unknown }[],
  replies: {} as Record<string, unknown>,
}))

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args?: unknown) => {
    harness.calls.push({ cmd, args })
    return harness.replies[cmd]
  },
}))

import { UpdatePanel } from "./UpdatePanel"
import { i18n, setupI18n } from "../i18n"
import { resetUpdateStore, setUpdateState } from "../lib/update"
import type { UpdateState } from "../lib/types"

function state(patch: Partial<UpdateState>): UpdateState {
  return {
    status: "idle",
    version: null,
    notes: null,
    message: null,
    lastChecked: null,
    endpoint: "http://127.0.0.1:9/latest.json",
    canSelfUpdate: true,
    downloadUrl: "https://example.test/releases",
    downloaded: null,
    total: null,
    ...patch,
  }
}

beforeAll(async () => {
  setupI18n()
  await i18n.changeLanguage("ja")
})

beforeEach(() => {
  resetUpdateStore()
  harness.calls.length = 0
  for (const key of Object.keys(harness.replies)) delete harness.replies[key]
})

afterEach(() => cleanup())

describe("UpdatePanel", () => {
  it("確認 → 最新", async () => {
    harness.replies.update_check = state({
      status: "latest",
      version: null,
      message: "最新です（v0.5.1）",
    })
    setUpdateState(state({ status: "checking" }))
    render(<UpdatePanel version="0.5.1" />)
    expect(screen.getByTestId("update-status").textContent).toContain("確認しています")

    setUpdateState(state({ status: "latest", message: "最新です（v0.5.1）" }))
    await waitFor(() =>
      expect(screen.getByTestId("update-status").textContent).toContain("最新です（v0.5.1）"),
    )
    expect(screen.queryByTestId("update-download")).toBeNull()
    expect(screen.queryByTestId("update-restart")).toBeNull()
  })

  it("確認 → あり（更新内容つき）→ ダウンロード", async () => {
    setUpdateState(
      state({
        status: "available",
        version: "0.5.99",
        notes: "## 変更点\n\n- 手動更新を足しました",
        message: "Baton v0.5.99 があります",
      }),
    )
    render(<UpdatePanel version="0.5.1" />)

    expect(screen.getByTestId("update-status").textContent).toContain("v0.5.99 があります")
    expect(screen.getByTestId("update-notes").textContent).toContain("手動更新を足しました")

    fireEvent.click(screen.getByTestId("update-download"))
    await waitFor(() =>
      expect(harness.calls.some((call) => call.cmd === "update_download")).toBe(true),
    )
  })

  it("ダウンロード → 進捗 → 完了 → 再起動", async () => {
    setUpdateState(
      state({
        status: "downloading",
        version: "0.5.99",
        downloaded: 5 * 1024 * 1024,
        total: 10 * 1024 * 1024,
      }),
    )
    render(<UpdatePanel version="0.5.1" />)

    expect(screen.getByTestId("update-status").textContent).toContain("ダウンロードしています")
    const progress = screen.getByTestId("update-progress")
    expect(progress.textContent).toContain("50%")
    expect(progress.textContent).toContain("5.0 MB")

    // 進捗が進む
    setUpdateState(
      state({
        status: "downloading",
        version: "0.5.99",
        downloaded: 8 * 1024 * 1024,
        total: 10 * 1024 * 1024,
      }),
    )
    await waitFor(() => expect(screen.getByTestId("update-progress").textContent).toContain("80%"))

    // 完了 → 再起動ボタン
    setUpdateState(
      state({
        status: "ready",
        version: "0.5.99",
        message: "Baton v0.5.99 の準備ができました",
      }),
    )
    await waitFor(() =>
      expect(screen.getByTestId("update-status").textContent).toContain("準備ができました"),
    )
    expect(screen.queryByTestId("update-progress")).toBeNull()
    fireEvent.click(screen.getByTestId("update-restart"))
    await waitFor(() =>
      expect(harness.calls.some((call) => call.cmd === "update_restart")).toBe(true),
    )
  })

  it("ダウンロードをキャンセルできる", async () => {
    harness.replies.update_cancel = state({
      status: "available",
      version: "0.5.99",
      message: "ダウンロードをキャンセルしました",
    })
    setUpdateState(
      state({ status: "downloading", version: "0.5.99", downloaded: 1024, total: 4096 }),
    )
    render(<UpdatePanel version="0.5.1" />)

    fireEvent.click(screen.getByTestId("update-cancel"))
    await waitFor(() =>
      expect(harness.calls.some((call) => call.cmd === "update_cancel")).toBe(true),
    )
    await waitFor(() =>
      expect(screen.getByTestId("update-status").textContent).toContain("キャンセルしました"),
    )
    expect(screen.getByTestId("update-download")).toBeTruthy()
  })

  it("失敗 → 理由と もう一度", async () => {
    setUpdateState(
      state({
        status: "error",
        version: "0.5.99",
        message: "更新を適用できませんでした: 署名の検証に失敗しました（配布物が壊れています）",
      }),
    )
    render(<UpdatePanel version="0.5.1" />)

    expect(screen.getByTestId("update-status").textContent).toContain("署名の検証に失敗")
    fireEvent.click(screen.getByTestId("update-retry"))
    await waitFor(() =>
      expect(harness.calls.some((call) => call.cmd === "update_download")).toBe(true),
    )
  })

  it("確認に失敗したときの もう一度 は確認からやり直す", async () => {
    harness.replies.update_check = state({ status: "checking" })
    setUpdateState(
      state({
        status: "error",
        version: null,
        message: "更新を確認できません: ネットにつながりません",
      }),
    )
    render(<UpdatePanel version="0.5.1" />)

    fireEvent.click(screen.getByTestId("update-retry"))
    await waitFor(() =>
      expect(harness.calls.some((call) => call.cmd === "update_check")).toBe(true),
    )
    expect(harness.calls.some((call) => call.cmd === "update_download")).toBe(false)
  })

  it("自動でダウンロード済みなら手動確認でも二重に落とさず再起動を出す", async () => {
    const ready = state({
      status: "ready",
      version: "0.5.99",
      message: "Baton v0.5.99 の準備ができています",
    })
    harness.replies.update_check = ready
    setUpdateState(ready)
    render(<UpdatePanel version="0.5.1" />)

    expect(screen.getByTestId("update-restart")).toBeTruthy()

    fireEvent.click(screen.getByTestId("settings-update-check"))
    await waitFor(() => expect(harness.calls.some((call) => call.cmd === "update_check")).toBe(true))

    // 取得済みのまま。ダウンロードのボタンは出ない。
    await waitFor(() => expect(screen.getByTestId("update-restart")).toBeTruthy())
    expect(screen.queryByTestId("update-download")).toBeNull()
    expect(harness.calls.some((call) => call.cmd === "update_download")).toBe(false)
  })

  it(".deb ではダウンロードせずページを開く", async () => {
    setUpdateState(
      state({
        status: "available",
        version: "0.5.99",
        canSelfUpdate: false,
        message: "この版は .deb で入っています。ダウンロードページから入れ直してください",
      }),
    )
    render(<UpdatePanel version="0.5.1" />)

    expect(screen.queryByTestId("update-download")).toBeNull()
    fireEvent.click(screen.getByTestId("update-download-page"))
    await waitFor(() =>
      expect(
        harness.calls.some(
          (call) =>
            call.cmd === "open_release_page" &&
            (call.args as { url?: string } | undefined)?.url === "https://example.test/releases",
        ),
      ).toBe(true),
    )
  })
})
