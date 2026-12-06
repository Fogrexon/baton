//! tauri-bundler を Tauri ランタイム無しのバイナリに対して使う小さなドライバ。
//!
//!   bundler-driver --out <dir> --target <triple> --types appimage[,nsis]
//!
//! <dir> に `baton-desktop`（Windows は `.exe`）を置いておくと、
//! AppImage / NSIS などを <dir> 配下に作る。

use std::path::{Path, PathBuf};

use tauri_bundler::{
    AppCategory, BundleBinary, BundleSettings, PackageSettings, PackageType, SettingsBuilder,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let opt = |name: &str, fallback: &str| -> String {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|index| args.get(index + 1))
            .cloned()
            .unwrap_or_else(|| fallback.to_string())
    };
    let out = PathBuf::from(opt("--out", "dist/bundle"));
    let target = opt("--target", "x86_64-unknown-linux-gnu");
    let types = opt("--types", "appimage");
    let version = opt("--version", "0.7.0-beta");
    let stem = if target.contains("windows") {
        "baton-desktop.exe"
    } else {
        "baton-desktop"
    };

    let package_types: Vec<PackageType> = types
        .split(',')
        .filter_map(|name| PackageType::from_short_name(name.trim()))
        .collect();
    if package_types.is_empty() {
        eprintln!("no known package types in {types}");
        std::process::exit(2);
    }

    let icons: Vec<String> = vec!["icons/32x32.png".into(), "icons/128x128.png".into()];

    let package = PackageSettings {
        product_name: "Baton".into(),
        version: version.clone(),
        description: "Baton — a DS Bot launcher".into(),
        homepage: Some("https://github.com/Fogrexon/baton".into()),
        authors: Some(vec!["Fogrex".into()]),
        default_run: Some(stem.trim_end_matches(".exe").into()),
    };
    let bundle = BundleSettings {
        identifier: Some("work.fogrex.baton".into()),
        publisher: Some("Fogrex".into()),
        icon: Some(icons),
        short_description: Some("DS Bot launcher".into()),
        long_description: Some("Baton — a DS Bot launcher (egui, Rust only)".into()),
        category: Some(AppCategory::Productivity),
        ..Default::default()
    };

    let settings = match SettingsBuilder::new()
        .project_out_directory(&out)
        .package_settings(package)
        .bundle_settings(bundle)
        .binaries(vec![BundleBinary::new(
            stem.trim_end_matches(".exe").to_string(),
            true,
        )])
        .package_types(package_types)
        .target(target.clone())
        .log_level(log::Level::Info)
        .binary_patching(false)
        .build()
    {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("settings: {error}");
            std::process::exit(1);
        }
    };

    match tauri_bundler::bundle_project(&settings) {
        Ok(bundles) => {
            for bundle in bundles {
                for path in bundle.bundle_paths {
                    println!("bundle: {}", path.display());
                    mark_lsuielement(&path);
                }
            }
        }
        Err(error) => {
            eprintln!("bundle: {error}");
            std::process::exit(1);
        }
    }
}

/// macOS は Dock に出さない（トレイ常駐のランチャー）。
///
/// `.app/Contents/Info.plist` の `LSUIElement` を立てる。tauri-bundler は
/// 非 Tauri バイナリでも .app を作れるが、この項目は設定できないので後から足す。
/// PlistBuddy は macOS に標準で入っている（依存を増やさない）。
fn mark_lsuielement(path: &Path) {
    if !cfg!(target_os = "macos") {
        return;
    }
    if path.extension().and_then(|value| value.to_str()) != Some("app") {
        return;
    }
    let plist = path.join("Contents/Info.plist");
    if !plist.exists() {
        eprintln!("no Info.plist in {}", path.display());
        return;
    }
    let status = std::process::Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Delete :LSUIElement"])
        .arg(&plist)
        .status();
    // 無い場合 Delete は失敗する（それが普通）。
    let _ = status;
    match std::process::Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Add :LSUIElement bool true"])
        .arg(&plist)
        .status()
    {
        Ok(status) if status.success() => println!("LSUIElement: {}", plist.display()),
        Ok(status) => eprintln!("LSUIElement failed ({status}): {}", plist.display()),
        Err(error) => eprintln!("cannot run PlistBuddy: {error}"),
    }
}
