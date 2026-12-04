//! 利用者に見せる文言。場面によって同じエラーでも案内を変える。

/// 待ち時間のタイムアウト（link.rs の wait_control）を表す目印。
pub const TIMEOUT_MARKER: &str = "did not answer in time";

/// ペアリング中に DS Bot が黙って切ったときの案内。
pub const PAIRING_TIMEOUT_HINT: &str = "DS Bot が応答しませんでした。QR コードが古い（5分で失効）か、一度使ったコードの可能性があります。DS Bot の 設定 → Connect → Phone で QR を出し直して、もう一度 pair してください。あわせて、DS Bot（ホスト）がリレーにつながっているかも確認してください。";

pub fn is_timeout(text: &str) -> bool {
    text.contains(TIMEOUT_MARKER)
}

/// `pairing` のときのタイムアウトだけ、専用の案内に置き換える。
/// それ以外の失敗は元の文言のまま（原因が違うため）。
pub fn describe(text: &str, pairing: bool) -> String {
    if pairing && is_timeout(text) {
        PAIRING_TIMEOUT_HINT.to_string()
    } else {
        text.to_string()
    }
}

/// CLI でペアリングのタイムアウトを説明する（標準エラー）。
pub fn print_pairing_timeout() {
    eprintln!("{PAIRING_TIMEOUT_HINT}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_timeout_gets_the_long_hint() {
        let error = "pairing failed: the Server did not answer in time";
        assert_eq!(describe(error, true), PAIRING_TIMEOUT_HINT);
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
    fn the_hint_mentions_the_qr_and_the_relay() {
        assert!(PAIRING_TIMEOUT_HINT.contains("QR"));
        assert!(PAIRING_TIMEOUT_HINT.contains("5分"));
        assert!(PAIRING_TIMEOUT_HINT.contains("設定 → Connect → Phone"));
        assert!(PAIRING_TIMEOUT_HINT.contains("リレー"));
        assert!(!PAIRING_TIMEOUT_HINT.contains("did not answer in time"));
    }
}
