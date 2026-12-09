#![cfg(windows)]

//! Windows の実画面で、ライト/ダークの配色と角丸・縁の一致を確かめる。
//!
//! 実際のアプリを起動し、マゼンタの背景の前でクライアント矩形を撮る。
//! 子プロセス（pwsh）の標準出力はテストハーネスに取り込まれず、runner の
//! ログにそのまま出るので、撮影結果とパスをログから読める。

#[test]
fn windows_theme_and_window_shape() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let app = env!("CARGO_BIN_EXE_baton-desktop");
    let out = std::path::Path::new(manifest).join("target").join("visual");
    std::fs::create_dir_all(&out).expect("create the visual output directory");
    let config = std::env::temp_dir().join(format!("baton-visual-{}", std::process::id()));
    std::fs::create_dir_all(&config).expect("create the config directory");
    let script = std::path::Path::new(manifest)
        .join("scripts")
        .join("capture-theme.ps1");

    let status = std::process::Command::new("pwsh")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .arg("-App")
        .arg(app)
        .arg("-Out")
        .arg(&out)
        .arg("-ConfigDir")
        .arg(&config)
        .status()
        .expect("run capture-theme.ps1");
    assert!(status.success(), "capture-theme.ps1 failed");

    for name in ["dark.png", "light.png"] {
        let path = out.join(name);
        assert!(path.is_file(), "{} is missing", path.display());
    }
}
