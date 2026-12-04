# Changelog

## 0.1.0

- DS Bot のリンクプロトコル v1 クライアントを実装（`pair` / `status` / `send`）
  - リレー接続・Noise IK（snow）・分割/再組立て・RPC（`bot`）まで自前の Rust 実装
  - 互換性は link.js 由来の固定ベクトル（deviceId / prologue / ペアリングURI / フレーム / 分割）で `cargo test`
  - 使い捨て Pod 上の模擬ホスト（link.js `HostLink`）と相互接続試験を実施
- 端末鍵とペアリング情報を OS 標準の設定ディレクトリへ 0600 で保存
- `hello.py` を削除（0.0.1 の置換記録は README に残す）
- CI のスモークテストを hello 文字列から `win-dev --version` の一致に変更

## 0.0.3

- GitHub Actions による配布 CI を追加（`.github/workflows/release.yml`）
- `v*` タグで linux x86_64 / windows x86_64(`-gnu`) / macos aarch64 / macos x86_64 をビルドし Release に添付
- macOS は GitHub の macOS runner でビルドするため 0.0.2 の「未リンク」を解消
- 実機 Windows runner で exe の出力一致を検証する job を追加

## 0.0.2

- Python 版を Rust へ置換。linux と windows(`-gnu`) をビルド、mac は SDK 不在で未リンク

## 0.0.1

- Python による最小 hello（`app/hello.py`）
