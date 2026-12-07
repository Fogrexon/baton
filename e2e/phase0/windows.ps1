# Phase 0 の Windows 実証（旧 Tauri/NSIS → 新しい egui/NSIS）。
#
#   powershell -File e2e/phase0/windows.ps1 -OldSetup <0.6.0 setup.exe> -NewSetup <0.7.1 setup.exe>
#       -FeedDir <latest.json と NSIS を置いた dir> -Work <作業 dir> -Port 8788
#
# 見るもの:
#   A. 上書きインストール: アンインストール情報（DisplayName / DisplayVersion / UninstallString）、
#      設定と鍵（config.json の sha256）、インストール先のファイル。
#      そのあと egui 版を起動して、トレイ・ホットキー・単一インスタンス・自動起動・版。
#      **Mesa（llvmpipe）は置かない。** wgpu が D3D12 → ソフトウェア（WARP）に落ちて
#      起動できることが Phase 1 の確認項目。選んだアダプタ（backend / type / name）を残す。
#   B. 既存クライアント（0.6.0 Tauri）の自動更新経路で 0.7.1 を受け取れるか
#      （latest.json + 本物の鍵の署名 → NSIS /UPDATE）。
#
# 秘密は使わない（署名は workflow 側で作る）。結果は $Work\windows-result.txt に書く。

param(
  [Parameter(Mandatory = $true)][string]$OldSetup,
  [Parameter(Mandatory = $true)][string]$NewSetup,
  [Parameter(Mandatory = $true)][string]$FeedDir,
  [Parameter(Mandatory = $true)][string]$Work,
  [int]$Port = 8788,
  [string]$OldVersion = "0.6.0",
  [string]$NewVersion = "0.7.1"
)

$ErrorActionPreference = "Stop"
$lines = New-Object System.Collections.Generic.List[string]
function Show([string]$text) {
  Write-Host "    │ $text"
  $lines.Add($text) | Out-Null
}
function Fail([string]$text) {
  Write-Host "  FAIL: $text"
  $lines.Add("FAIL: $text") | Out-Null
  throw $text
}

function Sha([string]$path) {
  if (-not (Test-Path $path)) { return "<missing>" }
  try {
    return (Get-FileHash -Path $path -Algorithm SHA256).Hash.ToLower()
  } catch {
    # 更新の差し替え中は exe が一瞬ロックされる。呼び側が「まだ」と分かる値を返す。
    return "<unreadable>"
  }
}

function Control([string]$cmd, [string]$arg) {
  $payload = @{ cmd = $cmd }
  if ($arg) { $payload.arg = $arg }
  $json = ($payload | ConvertTo-Json -Compress) + "`n"
  $client = New-Object System.Net.Sockets.TcpClient
  try {
    $client.Connect("127.0.0.1", 41791)
    $stream = $client.GetStream()
    $writer = New-Object System.IO.StreamWriter($stream)
    $writer.NewLine = "`n"
    $writer.Write($json)
    $writer.Flush()
    $reader = New-Object System.IO.StreamReader($stream)
    $line = $reader.ReadLine()
    if ([string]::IsNullOrWhiteSpace($line)) { return $null }
    return $line | ConvertFrom-Json
  } catch {
    return $null
  } finally {
    $client.Close()
  }
}

function Wait-State([int]$timeoutSec = 60) {
  $deadline = (Get-Date).AddSeconds($timeoutSec)
  while ((Get-Date) -lt $deadline) {
    $reply = Control "state" $null
    # 最初の数フレームは state が空のことがある。版が入ったものだけを採用する。
    if ($null -ne $reply -and $reply.ok -and $null -ne $reply.state -and $reply.state.version) {
      return $reply.state
    }
    Start-Sleep -Milliseconds 700
  }
  return $null
}

function Kill-App {
  Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 800
}

function UninstallRows {
  $rows = @()
  $roots = @(
    "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall",
    "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall",
    "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"
  )
  foreach ($root in $roots) {
    if (-not (Test-Path $root)) { continue }
    Get-ChildItem $root -ErrorAction SilentlyContinue | ForEach-Object {
      $props = Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue
      if ($null -ne $props.DisplayName -and $props.DisplayName -like "*Baton*") {
        $rows += [pscustomobject]@{
          Key            = $_.PSChildName
          DisplayName    = $props.DisplayName
          DisplayVersion = $props.DisplayVersion
          InstallLocation = $props.InstallLocation
          UninstallString = $props.UninstallString
        }
      }
    }
  }
  return $rows
}

function Install-App([string]$setup) {
  Show "installing $setup"
  $process = Start-Process -FilePath $setup -ArgumentList "/S" -Wait -PassThru
  Show "installer exit: $($process.ExitCode)"
  Start-Sleep -Seconds 2
}

function AppExe {
  $candidates = @(
    (Join-Path $env:LOCALAPPDATA "Baton\baton-desktop.exe"),
    (Join-Path $env:LOCALAPPDATA "Baton\Baton.exe"),
    (Join-Path $env:LOCALAPPDATA "Programs\Baton\baton-desktop.exe"),
    (Join-Path $env:ProgramFiles "Baton\baton-desktop.exe")
  )
  foreach ($path in $candidates) { if (Test-Path $path) { return $path } }
  return $null
}

function Write-Result {
  $path = Join-Path $Work "windows-result.txt"
  $lines | Set-Content -Path $path -Encoding utf8
  Write-Host "result: $path"
}

New-Item -ItemType Directory -Force $Work | Out-Null
$configDir = Join-Path $env:APPDATA "baton"
New-Item -ItemType Directory -Force $configDir | Out-Null
$configPath = Join-Path $configDir "config.json"

# 更新前の「設定と鍵」。実物と同じ形（identity / host / paired_at）を置く。
$config = [ordered]@{
  version    = 1
  identity   = [ordered]@{
    device_id   = "d-phase0-update"
    public_key  = "phase0-public-key-placeholder"
    private_key = "phase0-private-key-placeholder"
  }
  # HostInfo は rename_all = "camelCase"（deviceId / identityKey）。ここだけ camelCase。
  host       = [ordered]@{
    server      = "ws://127.0.0.1:1/phase0/v1/link"
    deviceId    = "d-phase0-host"
    identityKey = "phase0-host-key"
    name        = "mock-host"
  }
  paired_at  = 1765000000000
  theme      = "dark"
  language   = "ja"
  update_check = $false
  update_apply = $true
}
$config | ConvertTo-Json -Depth 6 | Set-Content -Path $configPath -Encoding utf8
$configBefore = Sha $configPath
Show "config: $configPath sha256=$configBefore"

try {
  # ── A. 上書きインストール ───────────────────────────────
  Show "== A. overwrite install =="
  Kill-App
  Install-App $OldSetup
  $exe = AppExe
  if (-not $exe) { Fail "$OldVersion の exe が見つからない" }
  $exeBefore = Sha $exe
  $regBefore = UninstallRows
  foreach ($row in $regBefore) {
    Show ("registry before: {0} / {1} / {2}" -f $row.Key, $row.DisplayName, $row.DisplayVersion)
  }
  Show "exe before: $exe $exeBefore"

  Install-App $NewSetup
  $exeAfter = AppExe
  $exeAfterHash = Sha $exeAfter
  $regAfter = UninstallRows
  foreach ($row in $regAfter) {
    Show ("registry after : {0} / {1} / {2}" -f $row.Key, $row.DisplayName, $row.DisplayVersion)
  }
  $configAfter = Sha $configPath
  Show "exe after : $exeAfter $exeAfterHash"
  Show "config after: $configAfter"

  $checks = [ordered]@{}
  $checks["registry_present_after"] = ($regAfter.Count -gt 0)
  $checks["registry_version"] = "<none>"
  if ($regAfter.Count -gt 0) { $checks["registry_version"] = $regAfter[0].DisplayVersion }
  $checks["config_unchanged"] = ($configBefore -eq $configAfter)
  $checks["exe_replaced"] = ($exeAfterHash -ne $exeBefore)

  # 新しい exe を起動して OS 連携を確かめる
  Kill-App
  $env:BATON_E2E = "1"
  $env:BATON_CONFIG_DIR = $configDir
  # 窓を出した状態で起動する（隠したままだとフレームが回らないことがある）。
  $appOut = Join-Path $Work "app-out.log"
  $appErr = Join-Path $Work "app-err.log"
  Start-Process -FilePath $exeAfter -ArgumentList "--show" -WorkingDirectory (Split-Path $exeAfter) `
    -RedirectStandardOutput $appOut -RedirectStandardError $appErr | Out-Null
  $state = Wait-State 90
  if ($null -eq $state) {
    $detail = ""
    if (Test-Path $appErr) { $detail = (Get-Content $appErr -Tail 3) -join " / " }
    Show "egui 版が起動しない（GUI 未確認）: $detail"
    $checks["gui_unverified"] = $detail
  } else {
  Show "version: $($state.version) / phase: $($state.phase)"
  Show "config.paired=$($state.config.paired) identity=$($state.config.identity) path=$($state.config.path)"
  foreach ($row in $state.status) {
    Show ("status {0}: ok={1} detail={2}" -f $row.label, $row.ok, $row.detail)
  }
  $statusBy = @{}
  foreach ($row in $state.status) { $statusBy[$row.label] = $row }

  $checks["version"] = $state.version
  $checks["version_ok"] = ($state.version -eq $NewVersion)
  $checks["paired_kept"] = $state.config.paired
  $checks["identity_kept"] = $state.config.identity

  # wgpu が選んだアダプタ（Phase 1 の主目的）。候補の列挙は app-err.log にも出る。
  $checks["renderer"] = if ($null -ne $state.renderer -and "$($state.renderer)" -ne "") { "$($state.renderer)" } else { "<none>" }
  $checks["renderer_ok"] = ($checks["renderer"] -ne "<none>" -and $checks["renderer"] -ne "unknown")
  Show "renderer: $($checks['renderer'])"
  if (Test-Path $appErr) {
    Get-Content $appErr | Where-Object { $_ -like "*wgpu adapter*" } | ForEach-Object { Show "log: $_" }
  }
  # 画面が出ていることの証跡（撮れなくても判定は state と renderer で行う）。
  try {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
    $gfx = [System.Drawing.Graphics]::FromImage($bmp)
    $gfx.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
    $shot = Join-Path $Work "windows-gui.png"
    $bmp.Save($shot, [System.Drawing.Imaging.ImageFormat]::Png)
    $gfx.Dispose(); $bmp.Dispose()
    Show "screenshot: $shot"
  } catch {
    Show "screenshot failed: $($_.Exception.Message)"
  }
  $checks["tray"] = "<none>"
  if ($statusBy.ContainsKey("status.tray")) { $checks["tray"] = "$($statusBy['status.tray'].ok): $($statusBy['status.tray'].detail)" }
  $checks["hotkey"] = "<none>"
  if ($statusBy.ContainsKey("status.hotkey")) { $checks["hotkey"] = "$($statusBy['status.hotkey'].ok): $($statusBy['status.hotkey'].detail)" }
  $checks["single_instance"] = "<none>"
  if ($statusBy.ContainsKey("status.single_instance")) { $checks["single_instance"] = "$($statusBy['status.single_instance'].ok): $($statusBy['status.single_instance'].detail)" }

  # 2 本目を起動 → 即終了して 1 本目が生きていること
  $second = Start-Process -FilePath $exeAfter -PassThru
  Start-Sleep -Seconds 4
  $alive = @(Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue)
  $checks["second_instance_exited"] = $second.HasExited
  $checks["first_instance_alive"] = ($alive.Count -ge 1)
  $state2 = Control "state" $null
  $checks["first_still_answers"] = ($null -ne $state2 -and $state2.ok)
  Show "single instance: second exited=$($second.HasExited) alive=$($alive.Count)"

  # 自動起動（レジストリ Run）
  Control "autostart" "on" | Out-Null
  Start-Sleep -Seconds 2
  $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
  $runValue = $null
  if (Test-Path $runKey) { $runValue = (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).Baton }
  $checks["autostart_run_key"] = $runValue
  Show "autostart run key: $runValue"

  # 通知（送出できるか。表示そのものは OS 依存）
  Control "notify" $null | Out-Null
  Start-Sleep -Seconds 2
  $state3 = Wait-State 20
  $notify = $state3.status | Where-Object { $_.label -eq "status.notification" }
  $checks["notification"] = "<none>"
  if ($null -ne $notify) { $checks["notification"] = "$($notify.ok): $($notify.detail)" }
  Show "notification: $($checks['notification'])"
  }

  # 後片付け（自動起動を戻す）
  Control "autostart" "off" | Out-Null
  Control "quit" $null | Out-Null
  Start-Sleep -Seconds 2
  Kill-App

  # ── B. 0.6.0（Tauri）の自動更新経路 ────────────────────
  Show "== B. Tauri client auto-update path =="
  Install-App $OldSetup
  $exe = AppExe
  Show "reinstalled ${OldVersion}: $exe $(Sha $exe)"

  # 自動確認・自動適用を有効に戻す（上書きインストールでは config は残る）
  $config = Get-Content $configPath -Raw | ConvertFrom-Json
  $config.update_check = $true
  $config.update_apply = $true
  $config | ConvertTo-Json -Depth 6 | Set-Content -Path $configPath -Encoding utf8
  $configAutoBefore = Sha $configPath

  $env:BATON_E2E = "1"
  $env:BATON_CONFIG_DIR = $configDir
  $env:BATON_UPDATE_ENDPOINT = "http://127.0.0.1:$Port/latest.json"
  Show "endpoint: $env:BATON_UPDATE_ENDPOINT"
  $old = Start-Process -FilePath $exe -PassThru
  $deadline = (Get-Date).AddSeconds(240)
  $replaced = $false
  while ((Get-Date) -lt $deadline) {
    Start-Sleep -Seconds 3
    $current = AppExe
    if ((Sha $current) -eq $exeAfterHash) { $replaced = $true; break }
  }
  Show "installed exe replaced by ${NewVersion}: $replaced"
  Start-Sleep -Seconds 5
  Kill-App

  $regAfterAuto = UninstallRows
  $checks["tauri_auto_update_replaced"] = $replaced
  $checks["tauri_auto_update_registry"] = if ($regAfterAuto.Count -gt 0) { $regAfterAuto[0].DisplayVersion } else { "<none>" }
  $checks["config_unchanged_auto"] = ($configAutoBefore -eq (Sha $configPath))
  Start-Process -FilePath (AppExe) -ArgumentList "--show" | Out-Null
  $stateAfter = Wait-State 60
  if ($null -ne $stateAfter) {
    Show "version after auto update: $($stateAfter.version)"
    $checks["tauri_auto_update_version"] = $stateAfter.version
    $checks["tauri_auto_update_ok"] = ($stateAfter.version -eq $NewVersion)
    $checks["paired_after_auto"] = $stateAfter.config.paired
  } else {
    Show "自動更新後の版は GUI では未確認（レジストリとハッシュで判定）"
    $checks["tauri_auto_update_version"] = "<unverified: gui>"
    $checks["tauri_auto_update_ok"] = ($replaced -and $regAfterAuto.Count -gt 0 -and $regAfterAuto[0].DisplayVersion -eq $NewVersion)
  }
  Control "quit" $null | Out-Null
  Start-Sleep -Seconds 1
  Kill-App

  $json = $checks | ConvertTo-Json -Depth 5
  Show "checks: $json"
  $ok = $true
  foreach ($key in @("registry_present_after", "config_unchanged", "exe_replaced", "tauri_auto_update_ok", "version_ok", "renderer_ok")) {
    if (-not $checks[$key]) { $ok = $false; Show "NG: $key" }
  }
  # Mesa を置かずに起動できることが Phase 1 の確認項目。起動できなければ FAIL。
  if ($checks["gui_unverified"] -or $null -eq $state) { $ok = $false; Show "NG: the egui app did not start without Mesa" }
  Show ("RESULT: {0}" -f ($(if ($ok) { "PASS" } else { "FAIL" })))
  Write-Result
  if (-not $ok) { exit 1 }
  exit 0
} catch {
  Show ("ERROR: {0}" -f $_.Exception.Message)
  Write-Result
  exit 1
} finally {
  Kill-App
  Remove-Item Env:BATON_E2E -ErrorAction SilentlyContinue
  Remove-Item Env:BATON_UPDATE_ENDPOINT -ErrorAction SilentlyContinue
}
