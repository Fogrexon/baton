# scoop manifest — win-dev

Windows 向け [Scoop](https://scoop.sh/) manifest。このリポジトリ内で管理し、外部 bucket へは PR しない。

- 対象: `win-dev-windows-x86_64.exe`（現行 v0.3.x の単体 exe）
- 版の追従: `checkver` が GitHub Release（`Fogrexon/win-dev`）を見て、`autoupdate` が同じ命名のまま更新する
- ハッシュは Release の `SHA256SUMS` と一致（0.3.1 で実測確認）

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
  "version": "0.3.1",
  "architecture": {
    "64bit": {
      "url": "https://github.com/Fogrexon/win-dev/releases/download/v0.3.1/win-dev-windows-x86_64.exe#/win-dev.exe",
      "hash": "846c45983e231b8b3a27b4bd5e3a874978b41900e78a7f6d01525106607dfc2e"
    }
  },
  "bin": [["win-dev.exe", "win-dev"]],
  "checkver": {"github": "https://github.com/Fogrexon/win-dev"},
  "autoupdate": {
    "architecture": {
      "64bit": {
        "url": "https://github.com/Fogrexon/win-dev/releases/download/v$version/win-dev-windows-x86_64.exe#/win-dev.exe"
      }
    }
  }
}
```

- `#/win-dev.exe` で保存名を固定する（`bin` / `shortcuts` の参照を安定させるため）
- `shortcuts` を置いているのでスタートメニューからも起動できる

## v0.4.0 以降（NSIS `setup.exe` に変わる予定）で必要な変更

v0.4.0 は Tauri v2 化に伴い、Windows の成果物が **NSIS の `setup.exe`** に変わる（単体 exe が残ればそれも併記）。
そのときは manifest を次の形に差し替える（ファイル名はリリース後に実物と突き合わせる）。

```json
{
  "version": "0.4.0",
  "architecture": {
    "64bit": {
      "url": "https://github.com/Fogrexon/win-dev/releases/download/v0.4.0/win-dev_0.4.0_x64-setup.exe",
      "hash": "<Release の SHA256SUMS の値>"
    }
  },
  "installer": {
    "script": [
      "Start-Process \"$dir\\$fname\" -ArgumentList '/S' -Wait"
    ]
  },
  "uninstaller": {
    "script": [
      "Start-Process \"$env:PROGRAMFILES\\win-dev\\uninstall.exe\" -ArgumentList '/S' -Wait"
    ]
  },
  "checkver": {"github": "https://github.com/Fogrexon/win-dev"},
  "autoupdate": {
    "architecture": {
      "64bit": {
        "url": "https://github.com/Fogrexon/win-dev/releases/download/v$version/win-dev_$version_x64-setup.exe"
      }
    }
  }
}
```

確認ポイント:

1. Release の実ファイル名（`_x64-setup.exe` かどうか）と `SHA256SUMS` の値
2. NSIS の silent 引数（`/S`）とインストール先（Program Files かユーザー領域か）
3. 単体 exe も添付されるなら、`setup.exe` ではなくそちらを使う現行方式のままの方が簡単（利用者に管理者権限が要らない）

## 検証済み（2026-12-04 / v0.3.1）

- JSON 妥当性: `jq -e . win-dev.json` が成功
- `url` の実在: `curl -sIL` が 200、`size=5615616`
- `hash`: 実ファイルの `sha256sum` が `846c45983e231b8b3a27b4bd5e3a874978b41900e78a7f6d01525106607dfc2e` で一致
  （Release `v0.3.1` の `SHA256SUMS` とも一致）
- Windows Pod は無いため、Scoop 実機での install / update は未実施
