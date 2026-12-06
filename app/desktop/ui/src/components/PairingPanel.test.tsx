// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react"
import { afterEach, beforeAll, describe, expect, it } from "vitest"

import { PairingPanel } from "./PairingPanel"
import { IDLE, beginPairing, failPairing, finishPairing } from "../lib/pairing"
import { pairingTimeoutHint } from "../lib/messages"
import { i18n, setupI18n } from "../i18n"

afterEach(() => cleanup())

beforeAll(async () => {
  setupI18n()
  await i18n.changeLanguage("ja")
})

describe("PairingPanel", () => {
  it("shows the progress row while pairing", () => {
    render(<PairingPanel state={beginPairing()} />)
    const progress = screen.getByTestId("pairing-progress")
    expect(progress.textContent).toContain("DS Bot の応答を待っています")
    expect(screen.queryByTestId("pairing-error")).toBeNull()
  })

  it("hides the progress and shows the hint after a timeout", () => {
    render(<PairingPanel state={failPairing(pairingTimeoutHint())} />)
    expect(screen.queryByTestId("pairing-progress")).toBeNull()
    const hint = screen.getByTestId("pairing-hint")
    expect(hint.textContent).toContain("QR コードが古い")
    expect(hint.textContent).toContain("設定 → Connect → Phone")
    expect(screen.getByRole("alert").textContent).toContain("ペアリングできませんでした")
  })

  it("renders nothing when idle", () => {
    const { container } = render(<PairingPanel state={IDLE} />)
    expect(container.firstChild).toBeNull()
  })
})

describe("pairing state", () => {
  it("goes waiting -> failed with the message", () => {
    const waiting = beginPairing()
    expect(waiting.status).toBe("waiting")
    const failed = failPairing("だめでした")
    expect(failed).toEqual({ status: "failed", message: "だめでした" })
  })

  it("always leaves the waiting state", () => {
    expect(finishPairing().status).toBe("idle")
    expect(failPairing("x").status).not.toBe("waiting")
  })
})
