# Changelog

## 0.0.3

- GitHub Actions による配布 CI を追加（`.github/workflows/release.yml`）
- `v*` タグで linux x86_64 / windows x86_64(`-gnu`) / macos aarch64 / macos x86_64 をビルドし Release に添付
- macOS は GitHub の macOS runner でビルドするため 0.0.2 の「未リンク」を解消
- 実機 Windows runner で exe の出力一致を検証する job を追加

## 0.0.2

- Python 版を Rust へ置換。linux と windows(`-gnu`) をビルド、mac は SDK 不在で未リンク

## 0.0.1

- Python による最小 hello（`app/hello.py`）
