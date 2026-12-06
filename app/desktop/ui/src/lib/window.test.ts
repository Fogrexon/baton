import { describe, expect, it } from "vitest"

import { windowHeightRequest } from "./window"

describe("windowHeightRequest", () => {
  it("rounds the measured content height up", () => {
    expect(windowHeightRequest(238.13)).toBe(239)
    expect(windowHeightRequest(557)).toBe(557)
  })

  it("does not clamp (the Rust side owns the min/max)", () => {
    // 小さい値も大きい値もそのまま送る。クランプを 2 か所でやると必ずずれる。
    expect(windowHeightRequest(120)).toBe(120)
    expect(windowHeightRequest(900)).toBe(900)
  })

  it("falls back to 1 for unusable measurements", () => {
    expect(windowHeightRequest(0)).toBe(1)
    expect(windowHeightRequest(-10)).toBe(1)
    expect(windowHeightRequest(Number.NaN)).toBe(1)
    expect(windowHeightRequest(Number.POSITIVE_INFINITY)).toBe(1)
  })
})
