//! 描画中の panic を受け止める（エラーバウンダリ）。
//!
//! egui の描画は 1 フレームの中で完結するので、`catch_unwind` で囲めば
//! 「そのフレームの描画だけ」を捨てて、次のフレームでフォールバック画面を出せる。
//! `panic = "abort"` を release プロファイルから外してあるのはこのため。
//!
//! ここには egui を触らない部分だけを置く（テストはこの層で書く）。

use std::any::Any;
use std::panic::catch_unwind;

/// panic の payload から人が読める 1 行を取り出す。
pub fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        return (*text).to_string();
    }
    if let Some(text) = payload.downcast_ref::<String>() {
        return text.clone();
    }
    "unknown panic".to_string()
}

/// 1 回ぶんの描画を実行し、panic を `Err(メッセージ)` に変える。
pub fn guard<T>(draw: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(std::panic::AssertUnwindSafe(draw)).map_err(panic_message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_frame_passes_through() {
        let value = guard(|| 42).unwrap();
        assert_eq!(value, 42);
    }

    #[test]
    fn a_panic_in_the_frame_is_caught() {
        let error = guard(|| panic!("描画できない")).unwrap_err();
        assert_eq!(error, "描画できない");
    }

    #[test]
    fn a_panic_with_an_owned_string_is_caught() {
        let text = format!("boom {}", 7);
        let error = guard(move || panic!("{text}")).unwrap_err();
        assert_eq!(error, "boom 7");
    }

    #[test]
    fn a_non_string_payload_becomes_a_placeholder() {
        let error = guard(|| std::panic::panic_any(7u8)).unwrap_err();
        assert_eq!(error, "unknown panic");
    }

    #[test]
    fn the_guard_returns_the_drawn_value() {
        let value = guard(|| vec![1, 2, 3]).unwrap();
        assert_eq!(value, vec![1, 2, 3]);
    }
}
