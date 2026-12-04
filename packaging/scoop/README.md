# scoop manifest — win-dev

Windows 向け [Scoop](https://scoop.sh/) manifest。このリポジトリ内で管理し、外部 bucket へは PR しない。

- 対象: **v0.4.3 の NSIS インストーラ** `win-dev_0.4.3_x64-setup.exe`（GUI 同梱）
- 0.3.x までの単体 exe（`win-dev-windows-x86_64.exe`）版は v0.4.0 で置き換え済み（現行は v0.4.3）
- 版の追従: `checkver` が GitHub Release を見て、`autoupdate` が `win-dev_$version_x64-setup.exe` を追う
- インストール/アンインストールは NSIS の**サイレント**（`/S`）を使う
- ハッシュは Release の `SHA256SUMS` と一致（v0.4.3 で実測確認）

## 使い方

### 1. URL から直接インストール（更新は手動）

```powershell
scoop install https://raw.githubusercontent.com/Fogrexon/win-dev/main/packaging/scoop/win-dev.json
```

### 2. ローカル bucket として使う（`scoop update` で追従できる）

```powershell
git clone https://github.com/Fogrexon/win-dev C:\src\win-dev
scoop bucket add win-dev-local C:\src\win-dev\packaging\scoop
scoop install win-dev
scoop update win-dev        # checkver/autoupdate が効く
```

`checkver` / `autoupdate` は「bucket として登録した manifest」でないと動かないため、
自動追従したい場合は 2 の形にしてください（このディレクトリ自体が bucket の中身になります）。

## manifest の中身

```json
{
  "version": "0.4.3",
  "architecture": {
    "64bit": {
      "url": "https://github.com/Fogrexon/win-dev/releases/download/v0.4.3/win-dev_0.4.3_x64-setup.exe",
      "hash": "052477aafefb51e0adf963d586deea70f13716dea7b527a3a56c1d6b84ae2f50"
    }
  },
  "installer": {
    "script": ["Start-Process \"$dir\\$fname\" -ArgumentList '/S' -Wait"]
  },
  "uninstaller": {
    "script": ["Start-Process \"$env:LOCALAPPDATA\\win-dev\\uninstall.exe\" -ArgumentList '/S' -Wait"]
  },
  "checkver": {"github": "https://github.com/Fogrexon/win-dev"},
  "autoupdate": {
    "architecture": {
      "64bit": {"url": "https://github.com/Fogrexon/win-dev/releases/download/v$version/win-dev_$version_x64-setup.exe"}
    }
  }
}
```

## NSIS の挙動（v0.4.3 で実測）

- `installMode: currentUser`（`app/desktop/tauri.conf.json`）で **管理者権限不要**
- サイレント導入: `setup.exe /S`
- インストール先: `%LOCALAPPDATA%\win-dev\`（v0.4.3 で実測）
  - `win-dev-desktop.exe`（GUI 本体）
  - `uninstall.exe`（アンインストーラ）
- スタートメニュー `win-dev.lnk` とデスクトップのショートカットを作成
- レジストリ: `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\win-dev`
  （`DisplayName=win-dev` / `DisplayVersion=0.4.3` / `MainBinaryName=win-dev-desktop.exe`）
- サイレント削除: `"%LOCALAPPDATA%\win-dev\uninstall.exe" /S` で
  ディレクトリ・ショートカット・レジストリが消えることを確認
- **WebView2**: 未導入の環境ではインストーラが `MicrosoftEdgeWebview2Setup.exe` を取りに行く
  （Tauri の既定 = downloadBootstrapper）。オフライン展開では WebView2 を事前導入すること

## 検証済み（2026-12-04 / v0.4.3）

- JSON 妥当性: `jq -e . win-dev.json` が成功
- `url` の実在: `curl -sSIL` が 200、`size=2257923`
- `hash`: 実ファイルの `sha256sum` が
  `052477aafefb51e0adf963d586deea70f13716dea7b527a3a56c1d6b84ae2f50` で一致
  （Release `v0.4.3` の `SHA256SUMS` とも一致）
- `version` と `gh api releases/latest` のタグ（`v0.4.3`）が一致
- NSIS の挙動は使い捨て Pod（Debian + wine 10.0 / wine32）で v0.4.3 の setup.exe を実際に走らせて確認
- Scoop 実機（Windows）での `scoop install` / `scoop update` は未実施（manifest・URL・hash・NSIS 挙動まで）

## 注意

- GUI と CLI は v0.4.0 から別バイナリ（`win-dev-desktop` / `win-dev`）。この manifest は GUI を入れる
- CLI だけ使いたい場合は Release の `win-dev-windows-x86_64.exe` を置く（scoop 管理外でよい）
- v0.4.1 / v0.4.2 / v0.4.3 も同じ命名（`win-dev_<版>_x64-setup.exe`）。この manifest は v0.4.3 を指す。
  最新へ上げるときは `version` / `url` / `hash` を差し替える（`autoupdate` は $version 追従なので変更不要）
