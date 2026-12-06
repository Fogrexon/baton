// 窓の高さの受け渡し（v0.6.2）。
//
// 高さのクランプと枠の補正は Rust 側の 1 か所だけで行う。
// UI は中身が必要とする高さをそのまま送る（二重管理しない）。

/** 中身の高さ（px）→ resize_window に渡す値。 */
export function windowHeightRequest(natural: number): number {
  if (!Number.isFinite(natural) || natural <= 0) return 1
  return Math.ceil(natural)
}
