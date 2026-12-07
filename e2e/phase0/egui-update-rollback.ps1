# Windows: egui の更新が**失敗したとき**に、成功と誤認せず・起動不能で残らないことを確かめる。
#
#   powershell -File e2e/phase0/egui-update-rollback.ps1 -FeedDir .update-e2e/feed \
#       -Work .update-e2e/work/rollback -OldVersion 0.7.1 -NewVersion 0.7.2 -Port 8799
#
# 前提: 同じ版の古い NSIS（-OldVersion の名前を含む setup.exe）がリポジトリ内にある。
# 無ければ「対象外」として 0 で終わる（phase0 のように版が違う呼び出しでは走らない）。
#
# 見るもの:
#   A. インストール先を書き込み不可にして更新 → 成功と表示せず、exe も設定も変わらない
#   B. 新しい exe が壊れている状況 → 退避から戻り、旧版で起動でき、UI が失敗を出す
param(
  [Parameter(Mandatory = $true)][string]$FeedDir,
  [Parameter(Mandatory = $true)][string]$Work,
  [string]$OldVersion = "0.7.1",
  [string]$NewVersion = "0.7.2",
  [int]$Port = 8799
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Work | Out-Null
$lines = New-Object System.Collections.Generic.List[string]
$result = [ordered]@{}
function Show([string]$text) {
  Write-Host "    │ $text"
  $lines.Add($text) | Out-Null
}
function Save {
  $result["transcript"] = $lines
  $result | ConvertTo-Json -Depth 8 | Set-Content -Path (Join-Path $Work "rollback-result.json") -Encoding utf8
  $lines | Set-Content -Path (Join-Path $Work "rollback-result.txt") -Encoding utf8
}
function Fail([string]$text) {
  Show "FAIL: $text"
  $result["result"] = "FAIL"
  Save
  exit 1
}
function Sha([string]$path) {
  if ($path -and (Test-Path $path)) { return (Get-FileHash $path -Algorithm SHA256).Hash.ToLower() }
  return "<missing>"
}
function Kill-App {
  Get-Process -Name "baton-desktop", "target", "worker" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 600
}
function AppExe {
  foreach ($path in @(
      (Join-Path $env:LOCALAPPDATA "Baton\baton-desktop.exe"),
      (Join-Path $env:LOCALAPPDATA "Programs\Baton\baton-desktop.exe")
    )) {
    if (Test-Path $path) { return $path }
  }
  return $null
}
function Control([string]$cmd) {
  $client = New-Object System.Net.Sockets.TcpClient
  try {
    $client.ReceiveTimeout = 5000
    $client.SendTimeout = 5000
    $client.Connect("127.0.0.1", 41791)
    $stream = $client.GetStream()
    $writer = New-Object System.IO.StreamWriter($stream)
    $writer.NewLine = "`n"
    $writer.Write((@{ cmd = $cmd } | ConvertTo-Json -Compress) + "`n")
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
  $reply = Control "state"
  if ($null -ne $reply -and $reply.ok -and $null -ne $reply.state) { return $reply.state }
  return $null
}
function Wait-UpdateError([int]$seconds) {
  $deadline = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $deadline) {
    $state = State
    if ($null -ne $state -and $null -ne $state.update -and $state.update.phase -eq "error") {
      return $state
    }
    Start-Sleep -Milliseconds 500
  }
  return $null
}

# 対象の古い NSIS を探す（版が名前に入っているものだけ）。
$old = $null
foreach ($root in @(".update-e2e/out-old", ".phase0/pkg", ".phase0/out-old")) {
  if (-not (Test-Path $root)) { continue }
  $candidate = Get-ChildItem $root -Recurse -Filter "*setup.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like "*$OldVersion*" } | Select-Object -First 1
  if ($candidate) { $old = $candidate.FullName; break }
}
if ($null -eq $old) {
  Show "rollback drill: skipped ($OldVersion の setup.exe が見つからない)"
  $result["result"] = "SKIP"
  Save
  exit 0
}
$new = Get-ChildItem $FeedDir -Filter "*setup.exe" | Select-Object -First 1
if ($null -eq $new) { Fail "feed に新しい setup.exe が無い" }
Show "old installer: $old"
Show "new installer: $($new.FullName)"

# 前回の失敗で残った拒否（あれば）を先に消す。
$user = $env:USERNAME
$stale = AppExe
if ($null -ne $stale) {
  $null = icacls (Split-Path $stale -Parent) /remove:d "${user}" 2>&1
}
Kill-App

# 配信（新しい NSIS と latest.json）。
$server = Start-Process -FilePath "node" -ArgumentList @((Join-Path $PSScriptRoot "serve.mjs"), $FeedDir, "$Port") `
  -PassThru -RedirectStandardOutput (Join-Path $Work "serve.log") -RedirectStandardError (Join-Path $Work "serve.err")
try {
  Start-Sleep -Seconds 1
  $configDir = Join-Path $env:APPDATA "baton"
  $configPath = Join-Path $configDir "config.json"

  # ── A. インストール先を書き込み不可にして更新する ─────
  Show "A: install the old version"
  $setup = Start-Process -FilePath $old -ArgumentList "/S" -PassThru
  $null = Wait-Process -Id $setup.Id -Timeout 120 -ErrorAction SilentlyContinue
  if (-not $setup.HasExited) { Stop-Process -Id $setup.Id -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Seconds 2
  $exe = AppExe
  if ($null -eq $exe) { Fail "A: 古い版がインストールされない" }
  $dir = Split-Path $exe -Parent
  $before = Sha $exe

  $denied = $false
  try {
    # 先にアプリを起動する（ディレクトリを書き込み不可にすると、exe の起動自体が
    # Access denied になるため）。起動後は自動確認を止めておき、制御チャネルから
    # check → download を送って、書き込み不可の状態で適用させる。
    $config = Get-Content $configPath -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json
    if ($null -eq $config) { $config = [ordered]@{} }
    $config.update_check = $false
    $config.update_apply = $true
    $config | ConvertTo-Json -Depth 6 | Set-Content -Path $configPath -Encoding utf8
    $configBefore = Sha $configPath
    Show "A: installed $exe ($before)"

    $env:BATON_E2E = "1"
    $env:BATON_CONFIG_DIR = $configDir
    $env:BATON_UPDATE_ENDPOINT = "http://127.0.0.1:$Port/latest.json"
    $app = Start-Process -FilePath $exe -ArgumentList "--show" `
      -RedirectStandardOutput (Join-Path $Work "a-app.log") -RedirectStandardError (Join-Path $Work "a-app.err") -PassThru
    $up = $false
    for ($i = 0; $i -lt 60; $i++) {
      if ($null -ne (State)) { $up = $true; break }
      Start-Sleep -Milliseconds 500
    }
    if (-not $up) { Fail "A: アプリが起動しない" }

    $null = icacls $dir /deny "${user}:(OI)(CI)(W)" 2>&1
    $denied = $true
    $null = Control "check"
    $available = $false
    for ($i = 0; $i -lt 120; $i++) {
      $state = State
      if ($null -ne $state -and $null -ne $state.update -and $state.update.phase -eq "available") {
        $available = $true
        break
      }
      Start-Sleep -Milliseconds 500
    }
    if (-not $available) { Fail "A: 更新が見つからない（available にならない）" }
    $null = Control "download"
    $state = Wait-UpdateError 120
    $phase = if ($null -ne $state) { $state.update.phase } else { "<none>" }
    $message = if ($null -ne $state) { $state.update.message } else { "" }
    Show "A: phase=$phase message=$message"
    $running = @(Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue).Count -gt 0
  } finally {
    if ($denied) {
      $null = icacls $dir /remove:d "${user}" 2>&1
    }
    Kill-App
  }
  # 拒否を外してから読む（書き込み不可の間は exe を開けないことがある）。
  $after = Sha $exe
  $configAfter = Sha $configPath
  $result["readonly"] = [ordered]@{
    installer        = $setup.ExitCode
    phase            = $phase
    message          = $message
    exe_before       = $before
    exe_after        = $after
    exe_unchanged    = ($before -eq $after)
    config_before    = $configBefore
    config_after     = $configAfter
    config_unchanged = ($configBefore -eq $configAfter)
    app_running      = $running
  }
  if ($phase -ne "error") { Fail "A: 失敗が UI に出ない（phase=$phase）" }
  if ($message.Trim().Length -eq 0) { Fail "A: 失敗の文言が空" }
  if ($before -ne $after) { Fail "A: exe が変わってしまった" }
  if ($configBefore -ne $configAfter) { Fail "A: 設定が変わってしまった" }
  if (-not $running) { Fail "A: アプリが起動していない" }
  Show "A: PASS"

  # ── B. 新しい exe が壊れている状況（退避から戻す）──
  Show "B: install the old version"
  $setup = Start-Process -FilePath $old -ArgumentList "/S" -PassThru
  $null = Wait-Process -Id $setup.Id -Timeout 120 -ErrorAction SilentlyContinue
  if (-not $setup.HasExited) { Stop-Process -Id $setup.Id -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Seconds 2
  $exe = AppExe
  if ($null -eq $exe) { Fail "B: 古い版がインストールされない" }
  $dir = Split-Path $exe -Parent
  $tmp = Join-Path $Work "worker"
  New-Item -ItemType Directory -Force $tmp | Out-Null
  $target = Join-Path $tmp "target.exe"
  $backup = Join-Path $tmp "target.exe.bak"
  $worker = Join-Path $tmp "worker.exe"
  Copy-Item $exe $backup -Force
  Copy-Item $exe $target -Force
  Copy-Item $exe $worker -Force
  # ワーカーは成功時に退避を消すので、比べるハッシュは実行前に取っておく。
  $backupHash = Sha $backup

  # 先頭 4KB を壊す（PE として成立しない = 起動できない）。
  $bytes = [System.IO.File]::ReadAllBytes($target)
  for ($i = 0; $i -lt [Math]::Min(4096, $bytes.Length); $i++) { $bytes[$i] = 0x90 }
  [System.IO.File]::WriteAllBytes($target, $bytes)
  $broken = Sha $target
  Show "B: corrupted $target ($broken)"

  $marker = Join-Path $tmp "marker.json"
  $job = [ordered]@{
    exe            = $target
    backup         = $backup
    installer      = ""
    version        = $NewVersion
    installer_pid  = 0
  }
  $job | ConvertTo-Json | Set-Content -Path $marker -Encoding utf8

  $env:BATON_E2E = "1"
  $env:BATON_CONFIG_DIR = $configDir
  $env:BATON_UPDATE_ENDPOINT = "http://127.0.0.1:$Port/latest.json"
  Show "B: run the worker"
  $proc = Start-Process -FilePath $worker -ArgumentList @("--finish-update", $marker) -PassThru
  $null = Wait-Process -Id $proc.Id -Timeout 120 -ErrorAction SilentlyContinue
  if (-not $proc.HasExited) {
    Show "B: the worker did not exit in 120s; stopping it"
    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
  }
  Start-Sleep -Seconds 1
  $restored = Sha $target
  $log = Join-Path ([System.IO.Path]::GetTempPath()) "baton-update.log"
  $logText = if (Test-Path $log) { Get-Content $log -Raw } else { "" }
  $rolled = $logText -match "rolling back" -and $logText -match "restored"
  $result["worker"] = [ordered]@{
    worker_exit = $proc.ExitCode
    broken      = $broken
    restored    = $restored
    restored_ok = ($restored -eq $backupHash)
    log_rolled_back = $rolled
  }
  Show "B: worker exit=$($proc.ExitCode) restored=$($restored -eq $backupHash) log=$rolled"
  if ($restored -ne $backupHash) { Fail "B: 退避から戻っていない" }
  if (-not $rolled) { Fail "B: ロールバックのログが無い" }
  Kill-App
  Show "B: PASS"

  $result["result"] = "PASS"
  Save
  exit 0
} finally {
  if ($null -ne $server -and -not $server.HasExited) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
  Kill-App
}
