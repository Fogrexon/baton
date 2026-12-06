//! 画面とアプリの文言（既存の baton::lang を再利用）+ 追加キー。

pub fn t(key: &str) -> &'static str {
    baton::lang::t(key)
}

pub fn tf(key: &str, args: &[&str]) -> String {
    baton::lang::tf(key, args)
}
