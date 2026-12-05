//! baton — CLI バイナリ。
//!
//! GUI は同じライブラリを使う別バイナリ `baton-desktop`（app/desktop）。
//! サブコマンド付きの挙動は 0.3.1 と同じ。

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    baton::install_crypto_provider();
    // 旧名 win-dev からの乗り換え（設定・自動起動）。CLI が先でも GUI が先でも同じ。
    if let Err(error) = baton::config::migrate_legacy() {
        eprintln!("baton: cannot migrate the old settings: {error}");
    }
    baton::autostart::cleanup_legacy();
    if baton::cli::run().await? {
        return Ok(());
    }
    eprintln!(
        "baton: GUI は baton-desktop で起動します（このバイナリは CLI 専用）。`baton --help` を参照。"
    );
    std::process::exit(2);
}
