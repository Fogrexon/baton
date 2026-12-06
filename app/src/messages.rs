//! 利用者に見せる文言。場面によって同じエラーでも案内を変える。

/// 待ち時間のタイムアウト（link.rs の wait_control）を表す目印。
pub const TIMEOUT_MARKER: &str = "did not answer in time";

/// ペアリング中に DS Bot が黙って切ったときの案内（言語は設定に従う）。
pub fn pairing_timeout_hint() -> &'static str {
    crate::lang::t("pairing.timeout_hint")
}

pub fn is_timeout(text: &str) -> bool {
    text.contains(TIMEOUT_MARKER)
}

/// `pairing` のときのタイムアウトだけ、専用の案内に置き換える。
/// それ以外の失敗は元の文言のまま（原因が違うため）。
pub fn describe(text: &str, pairing: bool) -> String {
    if pairing && is_timeout(text) {
        pairing_timeout_hint().to_string()
    } else {
        text.to_string()
    }
}

/// CLI でペアリングのタイムアウトを説明する（標準エラー）。
pub fn print_pairing_timeout() {
    eprintln!("{}", pairing_timeout_hint());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_timeout_gets_the_long_hint() {
        let error = "pairing failed: the Server did not answer in time";
        assert_eq!(describe(error, true), pairing_timeout_hint());
    }

    #[test]
    fn other_operations_keep_the_original_message() {
        let error = "the Server did not answer in time";
        assert_eq!(describe(error, false), error);
    }

    #[test]
    fn pairing_errors_that_are_not_timeouts_stay_as_they_are() {
        let error = "pairing failed: NOT_PAIRED: NOT_PAIRED";
        assert_eq!(describe(error, true), error);
    }

    #[test]
    fn the_hint_is_translated_in_all_three_languages() {
        let ja = crate::lang::t_in(crate::lang::Lang::Ja, "pairing.timeout_hint");
        assert!(ja.contains("5分"));
        assert!(ja.contains("設定 → Connect → Phone"));
        let en = crate::lang::t_in(crate::lang::Lang::En, "pairing.timeout_hint");
        assert!(en.contains("5 minutes"));
        assert!(en.contains("Settings → Connect → Phone"));
        let zh = crate::lang::t_in(crate::lang::Lang::Zh, "pairing.timeout_hint");
        assert!(zh.contains("5 分钟"));
        assert!(zh.contains("设置 → Connect → Phone"));
        assert!(ja.contains("QR") && en.contains("QR") && zh.contains("二维码"));
        for text in [ja, en, zh] {
            assert!(!text.contains("did not answer in time"));
        }
    }
}
