# Windows: egui 0.7.1 → egui 0.7.2 を **egui 版クライアント自身の更新経路**（NSIS /P）で
# 受け取れるか。
#
#   powershell -File e2e/phase0/egui-update-windows.ps1 -FeedDir <latest.json と NSIS> \
#       -Work <作業 dir> -Port 8789
#
# 前提: 0.7.1 の NSIS が既にインストールされている（phase0-update の Windows job の続き）。
# 見るもの:
#   - 0.7.1 が latest.json（windows-x86_64）を読み、署名を検証して NSIS を起動できるか
#   - インストーラ（passive）の後に登録版と exe が 0.7.2 になるか
#   - 0.7.2 が起動して egui 0.7.2 として応答するか（制御チャネル）
#   - 設定と鍵（config.json）の sha256 が前後で一致するか
param(
  [Parameter(Mandatory = $true)][string]$FeedDir,
  [Parameter(Mandatory = $true)][string]$Work,
  [int]$Port = 8789,
  [string]$OldVersion = "0.7.1",
  [string]$NewVersion = "0.7.2"
)

$ErrorActionPreference = "Stop"
$lines = New-Object System.Collections.Generic.List[string]
function Show([string]$text) {
  Write-Host "    │ $text"
  $lines.Add($text) | Out-Null
}
function Fail([string]$text) {
  Show "FAIL: $text"
  Write-Result
  exit 1
}
function Sha([string]$path) {
  if (Test-Path $path) { return (Get-FileHash $path -Algorithm SHA256).Hash.ToLower() }
  return "<missing>"
}
function Kill-App {
  Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 800
}
function AppExe {
  $candidates = @(
    (Join-Path $env:LOCALAPPDATA "Baton\baton-desktop.exe"),
    (Join-Path $env:LOCALAPPDATA "Programs\Baton\baton-desktop.exe")
  )
  foreach ($path in $candidates) { if (Test-Path $path) { return $path } }
  return $null
}
# 制御チャネルへ 1 コマンド送る（windows.ps1 と同じ native 実装）。
# node の有無に依存せず、Windows で確実に動く。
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
function State {
  $reply = Control "state" $null
  if ($null -ne $reply -and $reply.ok -and $null -ne $reply.state) { return $reply.state }
  return $null
}
function Wait-State([int]$seconds, [scriptblock]$predicate) {
  $deadline = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $deadline) {
    $state = State
    if ($null -ne $state -and (& $predicate $state)) { return $state }
    Start-Sleep -Milliseconds 700
  }
  return $null
}
function InstalledRows {
  $rows = @()
  foreach ($root in @("HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall",
                      "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall",
                      "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall")) {
    if (-not (Test-Path $root)) { continue }
    Get-ChildItem $root -ErrorAction SilentlyContinue | ForEach-Object {
      $props = Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue
      if ($null -ne $props -and "$($props.DisplayName)" -like "Baton*") {
        $rows += [pscustomobject]@{ Key = $_.PSChildName; DisplayName = $props.DisplayName; DisplayVersion = $props.DisplayVersion }
      }
    }
  }
  return @($rows)
}
function Write-Result {
  New-Item -ItemType Directory -Force $Work | Out-Null
  $path = Join-Path $Work "egui-windows-result.txt"
  $lines | Set-Content -Path $path -Encoding utf8
  Show "result: $path"
}

New-Item -ItemType Directory -Force $Work | Out-Null
Kill-App

$exe = AppExe
if ($null -eq $exe) { Fail "baton-desktop.exe が無い（0.7.1 が入っていない）" }
$regBefore = InstalledRows
Show ("installed before: " + (($regBefore | ForEach-Object { "$($_.DisplayName)/$($_.DisplayVersion)" }) -join ", "))

# ── 設定と鍵（更新で変わってはいけない） ────────────────
$configDir = Join-Path $env:APPDATA "baton"
$configPath = Join-Path $configDir "config.json"
New-Item -ItemType Directory -Force $configDir | Out-Null
if (-not (Test-Path $configPath)) {
  # この workflow 単体で回すときは、まだ一度も起動していないので設定が無い。
  # ペアリング済みの設定を作って、更新で消えないことを見る。
  [ordered]@{
    version      = 1
    identity     = [ordered]@{ device_id = "d-egui-win-update"; public_key = "egui-win-public-key"; private_key = "egui-win-private-key" }
    host         = [ordered]@{ server = "wss://127.0.0.1:1/phase0/v1/link"; deviceId = "d-egui-win-host"; identityKey = "egui-win-host-key"; name = "mock-host" }
    paired_at    = 1765000000000
    theme        = "dark"
    language     = "ja"
    update_check = $true
    update_apply = $true
  } | ConvertTo-Json -Depth 6 | Set-Content -Path $configPath -Encoding utf8
}
$config = Get-Content $configPath -Raw | ConvertFrom-Json
$config.update_check = $true
$config.update_apply = $true
$config.language = "ja"
$config | ConvertTo-Json -Depth 6 | Set-Content -Path $configPath -Encoding utf8
$configBefore = Sha $configPath
Show "config: $configPath sha256=$configBefore"

$env:BATON_E2E = "1"
$env:BATON_CONFIG_DIR = $configDir
$env:BATON_UPDATE_ENDPOINT = "http://127.0.0.1:$Port/latest.json"
$env:WIN_DEV_NO_AUTOHIDE = "1"
Show "endpoint: $env:BATON_UPDATE_ENDPOINT"

# ── 配信 ────────────────────────────────────────────────
$server = Start-Process -FilePath "node" -ArgumentList @((Join-Path $PSScriptRoot "serve.mjs"), $FeedDir, "$Port") `
  -PassThru -RedirectStandardOutput (Join-Path $Work "serve.log") -RedirectStandardError (Join-Path $Work "serve.err")
try {
  Start-Sleep -Seconds 2

  # ── 0.7.1 を起動して自動更新させる ────────────────────
  Start-Process -FilePath $exe -ArgumentList "--show" `
    -RedirectStandardOutput (Join-Path $Work "app.log") -RedirectStandardError (Join-Path $Work "app.err") | Out-Null
  $before = Wait-State 60 { param($s) "$($s.version)" -eq $OldVersion }
  if ($null -eq $before) {
    # 自動適用が速すぎて、制御チャネルを読む前に終了していることがある。
    # その場合は「もう新しい版が入っているか」で判断する。
    $alive = @(Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue)
    $nowReg = InstalledRows
    $nowVersion = if ($nowReg.Count -gt 0) { $nowReg[0].DisplayVersion } else { "<none>" }
    Show ("control did not answer: alive=" + $alive.Count + " registry=" + $nowVersion)
    if ($alive.Count -gt 0) {
      Get-NetTCPConnection -LocalPort 41791 -ErrorAction SilentlyContinue | ForEach-Object { Show ("port: " + $_.State) }
      Fail "0.7.1 が起動しない（制御チャネルが応答しない）"
    }
    Show "the old app exited before the control check; continuing"
  } else {
    Show "started egui $($before.version)"
  }

  # 更新の状態（取れれば残す）
  $deadline = (Get-Date).AddSeconds(240)
  $applied = $false
  while ((Get-Date) -lt $deadline) {
    Start-Sleep -Seconds 2
    $alive = @(Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue)
    if ($alive.Count -eq 0) { $applied = $true; break }
  }
  Show "egui process exited for the installer: $applied"

  # インストーラ（passive）の完了と版の書き換えを待つ
  $newReg = @()
  $deadline = (Get-Date).AddSeconds(240)
  while ((Get-Date) -lt $deadline) {
    Start-Sleep -Seconds 2
    $newReg = InstalledRows
    if (($newReg | Where-Object { $_.DisplayVersion -eq $NewVersion }).Count -gt 0) { break }
  }
  $regAfter = InstalledRows
  Show ("installed after: " + (($regAfter | ForEach-Object { "$($_.DisplayName)/$($_.DisplayVersion)" }) -join ", "))
  $versionAfter = if ($regAfter.Count -gt 0) { $regAfter[0].DisplayVersion } else { "<none>" }
  if ($versionAfter -ne $NewVersion) { Fail "登録版が $NewVersion にならない（${versionAfter}）" }

  $configAfter = Sha $configPath
  Show "config after: $configAfter"

  # ── 0.7.2 が起動して応答するか ───────────────────────
  Kill-App
  $exe = AppExe
  Start-Process -FilePath $exe -ArgumentList "--show" `
    -RedirectStandardOutput (Join-Path $Work "new-app.log") -RedirectStandardError (Join-Path $Work "new-app.err") | Out-Null
  $after = Wait-State 60 { param($s) "$($s.version)" -eq $NewVersion }
  if ($null -eq $after) { Fail "$NewVersion が起動しない（制御チャネルが応答しない）" }
  Show "running version after update: $($after.version)"
  Control "quit" $null | Out-Null
  Start-Sleep -Seconds 1
  Kill-App

  $checks = [ordered]@{
    config_before     = $configBefore
    config_after      = $configAfter
    config_unchanged  = ($configBefore -eq $configAfter)
    old_version       = $OldVersion
    new_version       = $NewVersion
    registry_version  = $versionAfter
    running_version   = "$($after.version)"
    installer_applied = $applied
  }
  Show ("checks: " + ($checks | ConvertTo-Json -Compress))
  $ok = $checks["config_unchanged"] -and ($checks["registry_version"] -eq $NewVersion) -and ($checks["running_version"] -eq $NewVersion)

  # 失敗経路（書き込み不可 / 壊れた exe）も同じ job で確かめる。
  # 古い版の setup.exe が無い呼び出し（phase0 の 0.6.0 など）では、この中で SKIP する。
  if ($ok) {
    $drill = Join-Path $PSScriptRoot "egui-update-rollback.ps1"
    if (Test-Path $drill) {
      Show "rollback drill: start"
      & $drill -FeedDir $FeedDir -Work (Join-Path $Work "rollback") `
        -OldVersion $OldVersion -NewVersion $NewVersion -Port ($Port + 7)
      if ($LASTEXITCODE -ne 0) { Fail "rollback drill failed" }
      Show "rollback drill: PASS"
    }
  }

  Show ("RESULT: " + $(if ($ok) { "PASS" } else { "FAIL" }))
  $lines.Add("RESULT=" + $(if ($ok) { "PASS" } else { "FAIL" })) | Out-Null
  Write-Result
  if (-not $ok) { exit 1 }
  exit 0
} finally {
  if ($null -ne $server -and -not $server.HasExited) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
}
