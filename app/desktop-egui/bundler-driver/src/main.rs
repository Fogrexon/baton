//! tauri-bundler を Tauri ランタイム無しのバイナリに対して使う小さなドライバ。
//!
//!   bundler-driver --out <dir> --target <triple> --types appimage[,nsis]
//!
//! <dir> に `baton-desktop`（Windows は `.exe`）を置いておくと、
//! AppImage / NSIS などを <dir> 配下に作る。

use std::path::PathBuf;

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
                }
            }
        }
        Err(error) => {
            eprintln!("bundle: {error}");
            std::process::exit(1);
        }
    }
}
