# Windows: egui 0.7.1 → egui 0.7.2 を **egui 版クライアント自身の更新経路**（NSIS /S）で
# 受け取れるか。
#
#   powershell -File e2e/phase0/egui-update-windows.ps1 -FeedDir <latest.json と NSIS> \
#       -Work <作業 dir> -Port 8789
#
# 前提: 0.7.1 の NSIS が既にインストールされている（phase0-update の Windows job の続き）。
# 見るもの:
#   - 0.7.1 が latest.json（windows-x86_64）を読み、署名を検証して NSIS を起動できるか
#   - インストーラ（silent）の後に登録版と exe が 0.7.2 になるか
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

# GUI subsystem（2）か console subsystem（3）か。PE の Optional Header を見る。
# インストーラ・スタートメニューから起動したときに cmd の窓が出ないことの判定に使う。
function Get-PeSubsystem([string]$path) {
  $bytes = [System.IO.File]::ReadAllBytes($path)
  $lfanew = [BitConverter]::ToInt32($bytes, 0x3C)
  $optional = $lfanew + 4 + 20
  return [BitConverter]::ToUInt16($bytes, $optional + 68)
}

if (-not ("Win32E2E" -as [type])) {
  Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class Win32E2E {
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern int GetClassName(IntPtr hWnd, StringBuilder name, int max);
}
"@
}

# 可視のコンソールウインドウ（ConsoleWindowClass）の数。
function Count-ConsoleWindows {
  $script:e2eConsoleCount = 0
  [Win32E2E]::EnumWindows({
    param($h, $l)
    if ([Win32E2E]::IsWindowVisible($h)) {
      $sb = New-Object System.Text.StringBuilder 256
      [void][Win32E2E]::GetClassName($h, $sb, 256)
      if ($sb.ToString() -eq "ConsoleWindowClass") { $script:e2eConsoleCount++ }
    }
    return $true
  }, [IntPtr]::Zero) | Out-Null
  return $script:e2eConsoleCount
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
    $client.ReceiveTimeout = 5000
    $client.SendTimeout = 5000
    $connect = $client.BeginConnect("127.0.0.1", 41791, $null, $null)
    if (-not $connect.AsyncWaitHandle.WaitOne(2000)) {
      $client.Close()
      return $null
    }
    $client.EndConnect($connect)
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

# 入っている exe に版を聞く（製品の --update-probe。壊れた/書き込み途中なら空）。
function Wait-Server([int]$seconds) {
  $deadline = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $deadline) {
    try {
      $response = Invoke-WebRequest -Uri "http://127.0.0.1:$Port/latest.json" `
        -UseBasicParsing -TimeoutSec 5
      if ($response.StatusCode -eq 200) { return $true }
    } catch {
      # まだ立ち上がっていない
    }
    Start-Sleep -Milliseconds 300
  }
  return $false
}

function Probe-Version([string]$path) {
  $out = Join-Path $Work ("probe-" + [guid]::NewGuid().ToString("N") + ".txt")
  $err = "$out.err"
  try {
    $p = Start-Process -FilePath $path -ArgumentList "--update-probe" `
      -RedirectStandardOutput $out -RedirectStandardError $err -PassThru -WindowStyle Hidden
    $null = Wait-Process -Id $p.Id -Timeout 15 -ErrorAction SilentlyContinue
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    if (Test-Path $out) { return ((Get-Content $out -Raw) -replace "\s+$", "").Trim() }
    return ""
  } catch {
    return ""
  } finally {
    Remove-Item $out, $err -ErrorAction SilentlyContinue
  }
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
# 旧版の起動時に自動確認/自動適用が走ると、制御チャネルを読む前に新版へ
# 置き換わってしまう（flaky の原因）。ここでは自動確認を止め、旧版を観測してから
# 制御チャネルで check → download を明示的に送る。
$config.update_check = $false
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
  if (-not (Wait-Server 30)) { Fail "配信サーバーが上がらない（port $Port）" }
  Show "stage: server ready"

  # 古い版を起動する（自動確認は切ってあるので、ここでは更新は走らない）。
  # v0.7.5 以降は GUI subsystem なので、起動してもコンソールの窓は増えない。
  $subsystem = Get-PeSubsystem $exe
  Show ("old exe subsystem: $subsystem (2 = GUI, 3 = console)")
  if ($subsystem -ne 2) { Fail "the app is not a GUI-subsystem build (subsystem=$subsystem) - a console window would appear" }
  $consoleBefore = Count-ConsoleWindows
  Show ("console windows before start: $consoleBefore")
  Start-Process -FilePath $exe -ArgumentList "--show" `
    -RedirectStandardOutput (Join-Path $Work "app.log") -RedirectStandardError (Join-Path $Work "app.err") | Out-Null
  $consoleAfter = Count-ConsoleWindows
  Show ("console windows after start: $consoleAfter")
  if ($consoleAfter -gt $consoleBefore) {
    Fail "starting the app opened a console window ($consoleBefore -> $consoleAfter)"
  }
  Show "stage: old app started (no console window)"

  # 1. 旧版を必ず観測する（ここが flaky の原因だった。失敗しても先へ進めない）。
  $before = Wait-State 90 { param($s) "$($s.version)" -eq $OldVersion }
  if ($null -eq $before) {
    $alive = @(Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue)
    Show ("old version was NOT observed: alive=" + $alive.Count + " expected=" + $OldVersion)
    if ($alive.Count -gt 0) {
      Get-NetTCPConnection -LocalPort 41791 -ErrorAction SilentlyContinue | ForEach-Object { Show ("port: " + $_.State) }
    }
    Fail "旧版 ${OldVersion} の制御チャネルを観測できない"
  }
  $oldObserved = "$($before.version)"
  Show "old version observed (control): $oldObserved"
  Show "stage: old observed"

  # リダイレクトしたログ（app.err）が今までどおり書かれているか。
  $appErr = Join-Path $Work "app.err"
  $appErrSize = if (Test-Path $appErr) { (Get-Item $appErr).Length } else { 0 }
  Show ("app.err bytes: $appErrSize")
  if ($appErrSize -le 0) { Fail "app.err is empty - the redirected log is not written" }

  # 2. 明示的に確認 → 取得。固定 sleep ではなく状態で待つ。
  Show "stage: requesting check"
  $null = Control "check" $null
  $available = $null
  $deadline = (Get-Date).AddSeconds(90)
  while ((Get-Date) -lt $deadline) {
    $state = State
    if ($null -ne $state -and $null -ne $state.update) {
      if ($state.update.phase -eq "available") { $available = $state; break }
      if ($state.update.phase -eq "error") {
        Fail ("更新の確認に失敗した: " + $state.update.message)
      }
    }
    Start-Sleep -Milliseconds 500
  }
  if ($null -eq $available) { Fail "更新が available にならない" }
  Show ("update available: " + $available.update.version)

  Show "stage: requesting download"
  $null = Control "download" $null
  # 3. 適用後の exe が本当に新版か（終了コードや登録版ではなく実物で）待つ。
  #
  # インストーラが動いている間にインストール先の exe を実行すると、そのプロセスが
  # ファイルを掴んでインストーラの書き込みと衝突する（NSIS はダイアログを出し、
  # 非対話セッションでは誰も閉じられず 180 秒のタイムアウト → ロールバック）。
  # 適用中は exe に触らず、インストーラのプロセスが消えてから確かめる。
  $probeVersion = ""
  $deadline = (Get-Date).AddSeconds(240)
  $installerSeenAt = $null
  $installerGoneAt = $null
  while ((Get-Date) -lt $deadline) {
    $state = State
    if ($null -ne $state -and $null -ne $state.update -and $state.update.phase -eq "error") {
      Fail ("更新の適用に失敗した: " + $state.update.message)
    }
    $installing = @(Get-Process -ErrorAction SilentlyContinue | Where-Object {
        $_.ProcessName -like "baton-update*" -and $_.ProcessName -notlike "baton-update-worker*"
      })
    if ($installing.Count -gt 0) {
      if ($null -eq $installerSeenAt) {
        $installerSeenAt = Get-Date
        Show ("installer: pid=$($installing[0].Id) name=$($installing[0].ProcessName)")
      }
      $installerGoneAt = $null
    } else {
      if ($null -ne $installerSeenAt -and $null -eq $installerGoneAt) {
        $installerGoneAt = Get-Date
        Show ("installer finished in {0:N1}s" -f ($installerGoneAt - $installerSeenAt).TotalSeconds)
      }
      $exeNow = AppExe
      if ($null -ne $exeNow) {
        $probeVersion = Probe-Version $exeNow
        if ($probeVersion -eq $NewVersion) { break }
      }
    }
    Start-Sleep -Milliseconds 700
  }
  if ($probeVersion -ne $NewVersion) { Fail "入っている exe が ${NewVersion} にならない（probe='${probeVersion}'）" }
  Show "installed exe probe: $probeVersion"
  Show "stage: installed exe is the new one"

  # 4. 登録版（補助）と設定。
  $regAfter = InstalledRows
  Show ("installed after: " + (($regAfter | ForEach-Object { "$($_.DisplayName)/$($_.DisplayVersion)" }) -join ", "))
  $newRow = $regAfter | Where-Object { $_.DisplayVersion -eq $NewVersion } | Select-Object -First 1
  $versionAfter = if ($null -ne $newRow) {
    $NewVersion
  } elseif ($regAfter.Count -gt 0) {
    $regAfter[0].DisplayVersion
  } else {
    "<none>"
  }
  if ($versionAfter -ne $NewVersion) { Fail "登録版が $NewVersion にならない（${versionAfter}）" }

  $configAfter = Sha $configPath
  Show "config after: $configAfter"

  # 5. 新版が起動して新版と答えること（worker の再起動に任せ、来なければ自分で起動）。
  $after = Wait-State 60 { param($s) "$($s.version)" -eq $NewVersion }
  if ($null -eq $after) {
    Kill-App
    $exe = AppExe
    Start-Process -FilePath $exe -ArgumentList "--show" `
      -RedirectStandardOutput (Join-Path $Work "new-app.log") -RedirectStandardError (Join-Path $Work "new-app.err") | Out-Null
    $after = Wait-State 90 { param($s) "$($s.version)" -eq $NewVersion }
  }
  if ($null -eq $after) { Fail "$NewVersion が起動しない（制御チャネルが応答しない）" }
  $newObserved = "$($after.version)"
  Show "new version observed (control): $newObserved"
  Show "stage: new observed"
  Control "quit" $null | Out-Null
  Start-Sleep -Milliseconds 500
  Kill-App

  $checks = [ordered]@{
    config_before     = $configBefore
    config_after      = $configAfter
    config_unchanged  = ($configBefore -eq $configAfter)
    old_version       = $OldVersion
    old_observed      = $oldObserved
    old_observed_ok   = ($oldObserved -eq $OldVersion)
    new_version       = $NewVersion
    new_observed      = $newObserved
    new_observed_ok   = ($newObserved -eq $NewVersion)
    installed_probe   = $probeVersion
    probe_ok          = ($probeVersion -eq $NewVersion)
    registry_version  = $versionAfter
    gui_subsystem     = $subsystem
    console_before    = $consoleBefore
    console_after     = $consoleAfter
    console_unchanged = ($consoleAfter -le $consoleBefore)
    app_err_bytes     = $appErrSize
  }
  Show ("checks: " + ($checks | ConvertTo-Json -Compress))
  $ok = $checks["config_unchanged"] -and $checks["old_observed_ok"] -and $checks["new_observed_ok"] -and $checks["probe_ok"] -and ($checks["registry_version"] -eq $NewVersion)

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
