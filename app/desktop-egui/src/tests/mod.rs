//! egui 版（v0.7.0）の画面を `egui_kittest` で自動試験する。
//!
//! `Harness` に **実際の `UiModel::show`** を渡して 1 フレームずつ描く。Tauri 版の
//! `data-testid` に相当する識別子は egui の `Id`（`ui::ids` / `Row::widget_key`）で
//! 残してあり、行だけは AccessKit のラベルに `"<題名> [<識別子>]"` の形で載せている。
//! 押す・打つ・キーを送るは AccessKit のノード経由で行い、画面の状態は
//! `UiModel::snapshot()`（制御チャネルと同じ JSON）で確かめる。
//!
//! ここで見ているのは **UI モデルと画面**。eframe の窓・wgpu・トレイは対象外で、
//! それは phase0-update の実 GUI 実走が見ている。

mod cards;
mod detail;
mod layout;
mod list;
mod palette;
mod settings;
mod shot;
pub(crate) mod support;
mod target;
mod window;
