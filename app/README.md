# app — win-dev 最小雛形 (0.0.3 / Rust)

Windows コンソール想定の hello レベル。起動して1行表示して終わるだけ。依存クレートなし。

標準出力:

```
Hello, Windows! (win-dev 0.0.3)
```

終了コードは 0。

## 構成

```
app/
├─ Cargo.toml                 # package win-dev 0.0.3 / bin "win-dev"
├─ Cargo.lock                 # 依存なし（1 package のみ）
├─ src/main.rs                # エントリポイント
├─ hello.py                   # 0.0.1 の旧実装（置換記録として保持・未使用）
└─ README.md                  # これ
```

リポジトリ直下の `.github/workflows/release.yml` が版の配布 CI。

## ビルド

```sh
cargo build --release --target x86_64-unknown-linux-gnu
cargo build --release --target x86_64-pc-windows-gnu      # mingw-w64 リンカ
cargo build --release --target aarch64-apple-darwin       # macOS は実機/CI 上で
cargo build --release --target x86_64-apple-darwin
```

## リリース（GitHub Actions）

`v*` タグを push すると `.github/workflows/release.yml` が動き、GitHub Release に
linux x86_64 / windows x86_64(`-gnu`) / macos aarch64 / macos x86_64 と `SHA256SUMS` が並ぶ。

| job | runner | 内容 |
|---|---|---|
| build-cross | self-hosted (linux, `winci`) | linux と windows をビルドし、linux は実走確認 |
| build-macos | macos-latest（GitHub 提供） | aarch64 と x86_64 をビルドし実走確認 |
| verify-windows | windows-latest（GitHub 提供） | exe を**実機 Windows** で実行し出力一致を確認 |
| release | ubuntu-latest（GitHub 提供） | 全成果物＋SHA256SUMS を Release に添付 |

公開リポジトリのため GitHub 提供 runner は無料枠で動く（有料 runner は使わない）。

## 版の履歴

- 0.0.1: Python 版 hello（`hello.py`）
- 0.0.2: Rust へ置換。linux/windows をビルド、mac は SDK 不在で未リンク
- 0.0.3: CI 配布を追加（本ワークフロー）。mac は GitHub の macOS runner でビルド

## 実行

Linux: `./dist/win-dev-linux-x86_64`
Windows: `dist\win-dev-windows-x86_64.exe`（コンソールサブシステム）
