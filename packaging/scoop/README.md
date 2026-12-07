# scoop manifest — Baton

Windows 向け [Scoop](https://scoop.sh/) manifest。このリポジトリ内で管理し、外部 bucket へは PR しない。

- 対象: **v0.7.2 の NSIS インストーラ** `Baton_0.7.2_x64-setup.exe`（GUI 同梱）
- 0.4.3 までの `win-dev.json`（旧名）は削除した。**今後は `baton.json` を使う**
- 版の追従: `checkver` が GitHub Release を見て、`autoupdate` が `Baton_$version_x64-setup.exe` を追う
- インストール/アンインストールは NSIS の**サイレント**（`/S`）を使う
- ハッシュは Release の `SHA256SUMS` と一致（v0.7.2 で実測確認）

## 使い方

### 1. URL から直接インストール（更新は手動）

```powershell
scoop install https://raw.githubusercontent.com/Fogrexon/baton/main/packaging/scoop/baton.json
```

### 2. ローカル bucket として使う（`scoop update` で追従できる）

```powershell
git clone https://github.com/Fogrexon/baton C:\src\baton
scoop bucket add baton-local C:\src\baton\packaging\scoop
scoop install baton
scoop update baton        # checkver/autoupdate が効く
```

`checkver` / `autoupdate` は「bucket として登録した manifest」でないと動かないため、
自動追従したい場合は 2 の形にしてください（このディレクトリ自体が bucket の中身になります）。

## manifest の中身

```json
{
  "version": "0.7.2",
  "architecture": {
    "64bit": {
      "url": "https://github.com/Fogrexon/baton/releases/download/v0.7.2/Baton_0.7.2_x64-setup.exe",
      "hash": "7b812ba22599491d481436670f1c021444b01198573d854d8447f1b71c43af54"
    }
  },
  "installer": {
    "script": ["Start-Process \"$dir\\$fname\" -ArgumentList '/S' -Wait"]
  },
  "uninstaller": {
    "script": ["Start-Process \"$env:LOCALAPPDATA\\Baton\\uninstall.exe\" -ArgumentList '/S' -Wait"]
  },
  "checkver": {"github": "https://github.com/Fogrexon/baton"},
  "autoupdate": {
    "architecture": {
      "64bit": {"url": "https://github.com/Fogrexon/baton/releases/download/v$version/Baton_$version_x64-setup.exe"}
    }
  }
}
```

## 旧 win-dev から乗り換える

- 旧 manifest で入れた場合は先に外す: `scoop uninstall win-dev`
- 新しい `baton.json` で入れ直す。**Baton のインストーラは旧 win-dev を自動で削除する**（v0.5.0 で実測）ので、
  `%LOCALAPPDATA%\win-dev\` が残っていても Baton のインストーラが片付ける
- 設定（`%APPDATA%\win-dev\config.json`）は初回起動で `%APPDATA%\baton\` へ移る

## NSIS の挙動（v0.5.0 で実測）

- `installMode: currentUser` の per-user インストールで **管理者権限不要**（v0.5.0 の NSIS で実測。
  0.7.x の NSIS は bundler-driver が生成し、同じ per-user）
- サイレント導入: `setup.exe /S`
- 旧版の自動削除（v0.5.0 の Tauri 版 NSIS の preinstall）:
  旧 `%LOCALAPPDATA%\win-dev\uninstall.exe /S` を実行してから `%LOCALAPPDATA%\win-dev` を削除
- インストール先: `%LOCALAPPDATA%\Baton\`
  - `baton-desktop.exe`（GUI 本体）
  - `uninstall.exe`（アンインストーラ）
- スタートメニュー `Baton.lnk` とデスクトップのショートカットを作成
- レジストリ: `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Baton`
  （`DisplayName=Baton` / `DisplayVersion=0.5.0` / `MainBinaryName=baton-desktop.exe`）
- サイレント削除: `"%LOCALAPPDATA%\Baton\uninstall.exe" /S` で
  ディレクトリ・ショートカット・レジストリが消えることを確認
- **WebView2**: 未導入の環境ではインストーラが `MicrosoftEdgeWebview2Setup.exe` を取りに行く
  （Tauri の既定 = downloadBootstrapper）。オフライン展開では WebView2 を事前導入すること

## 検証済み（2026-12-07 / v0.7.2）

- JSON 妥当性: `jq -e . baton.json` が成功
- `url` の実在: `curl -sSIL` が 200、`size=4449549`
- `hash`: 実ファイルの `sha256sum` が
  `a6bee3920da1d67c4232818badb788168d222759ed16161fa8abb1a8793f912a` で一致
  （Release `v0.7.2` の `SHA256SUMS` とも一致）
- `version` と `gh api releases/latest` のタグ（`v0.7.2`）が一致
- インストーラ（NSIS）は v0.5.1 から変更なし（`tauri.conf.json` の差分は `version` だけ）。
  旧版 → 新版 → 削除の実走は、使い捨て Pod（Debian + wine 10.0 / wine32）で v0.5.0 に実施:
  - v0.4.3（win-dev）を `/S` 導入 → `%LOCALAPPDATA%\win-dev` と `Uninstall\win-dev` を確認
  - Baton v0.5.0 を `/S` 導入（旧版の自動削除の実測） → 旧 win-dev が消え、`%LOCALAPPDATA%\Baton` と `Uninstall\Baton` に
  - `uninstall.exe /S` → Baton のディレクトリ・ショートカット・レジストリが消える
- **0.7.0 のインストーラは egui 版を `bundler-driver`（tauri-bundler）で NSIS 化したもの**。
  v0.6.3 まで（Tauri CLI の NSIS）とは生成元が違うため、wine 実走は未実施
- Scoop 実機（Windows）での `scoop install` / `scoop update` は未実施（manifest・URL・hash・NSIS 挙動まで）

## 注意

- GUI と CLI は別バイナリ（`baton-desktop` / `baton`）。この manifest は GUI を入れる
- CLI だけ使いたい場合は Release の `baton-windows-x86_64.exe` を置く（scoop 管理外でよい）
