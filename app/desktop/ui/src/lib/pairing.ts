/// ペアリング中の表示状態。開始・失敗・完了のどれでも必ず「待ち」から抜ける。
export type PairingState =
  | { status: "idle" }
  | { status: "waiting" }
  | { status: "failed"; message: string }

export const IDLE: PairingState = { status: "idle" }

export function beginPairing(): PairingState {
  return { status: "waiting" }
}

export function failPairing(message: string): PairingState {
  return { status: "failed", message }
}

export function finishPairing(): PairingState {
  return IDLE
}
