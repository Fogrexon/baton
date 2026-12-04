//! win-dev — CLI バイナリ。
//!
//! GUI は同じライブラリを使う別バイナリ `win-dev-desktop`（app/desktop）。
//! サブコマンド付きの挙動は 0.3.1 と同じ。

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    win_dev::install_crypto_provider();
    if win_dev::cli::run().await? {
        return Ok(());
    }
    eprintln!(
        "win-dev: GUI は win-dev-desktop で起動します（このバイナリは CLI 専用）。`win-dev --help` を参照。"
    );
    std::process::exit(2);
}
