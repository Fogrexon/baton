# Changelog

## 0.2.0

- Raycast 風ランチャー GUI（引数なし起動）を追加。CLI はそのまま
  - グローバルホットキー（既定 Alt+Space、`config.json` の `hotkey` で変更可）で画面中央に窓
  - 入力解釈: 素の文 → 総指揮 / `@Bot名 文` → その Bot（補完候補あり）/ `status` / `pair <dsbot://...>`
  - 送信後は `chat` をポーリングして返信を窓内に表示。窓が隠れていれば OS 通知
  - トレイアイコン（表示/終了）は Windows / macOS のみ。Linux は未対応（README に明記）
  - 日本語表示のため OS の CJK フォントを読み込む（見つからなければ既定フォント）
- 依存追加: eframe/egui, global-hotkey, notify-rust, tray-icon（windows/macOS のみ）
- 入力解釈とホットキー表記の固定ケースを cargo test に追加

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
