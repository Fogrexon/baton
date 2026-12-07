# Windows: egui 版（v0.7.1）の NSIS インストーラの**現状の挙動**を測る。製品コードは触らない。
#
#   pwsh -File e2e/phase0/nsis-modes.ps1 -Installer pkg/Baton_0.7.1_x64-setup.exe \
#       -Work nsis-work -Json nsis-modes.json
#
# 測るもの:
#   1. 既定の install mode（per-user / per-machine）: インストール先とレジストリのハイブ
#   2. `/S` の完全サイレント（窓が出ないか・終了コード・所要秒数）と `/P` との差
#   3. `/ALLUSERS`（machine-wide）が既定の NSIS で効くか
#   4. 更新の適用が失敗したときのロールバック（旧 exe が残るか・起動できるか）
#
# 「失敗した」も結果なので、失敗しても止めずに記録する（通るように緩めない）。

param(
  [Parameter(Mandatory = $true)][string]$Installer,
  [string]$Work = "nsis-work",
  [string]$Json = "nsis-modes.json"
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Work | Out-Null
$log = Join-Path $Work "transcript.txt"
$results = [ordered]@{}
$lines = New-Object System.Collections.Generic.List[string]

function Show([string]$text) {
  Write-Host "    │ $text"
  $lines.Add($text) | Out-Null
  # 途中で落ちても痕跡が残るように、その場でファイルにも書く。
  Add-Content -Path (Join-Path $Work "run.log") -Value $text -Encoding utf8 -ErrorAction SilentlyContinue
}

function Save {
  $lines | Set-Content -Path $log -Encoding utf8
  $results["transcript"] = $lines
  $results | ConvertTo-Json -Depth 8 | Set-Content -Path $Json -Encoding utf8
  Write-Host "    │ result json: $Json"
}

function Reg-Value([string]$path, [string]$name) {
  try { return (Get-ItemProperty -Path $path -Name $name -ErrorAction Stop).$name } catch { return $null }
}

# Uninstall の 4 か所（HKCU / HKLM、32bit / 64bit ビュー）から Baton を探す。
function Find-Uninstall {
  $places = @(
    @{ Hive = "HKCU"; Path = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall" },
    @{ Hive = "HKLM64"; Path = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall" },
    @{ Hive = "HKLM32"; Path = "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall" }
  )
  $found = @()
  foreach ($place in $places) {
    if (-not (Test-Path $place.Path)) { continue }
    Get-ChildItem $place.Path -ErrorAction SilentlyContinue | ForEach-Object {
      $name = (Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue).DisplayName
      if ($null -ne $name -and $name -match "Baton") {
        $found += [ordered]@{
          hive            = $place.Hive
          key             = $_.PSChildName
          display_name    = $name
          display_version = (Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue).DisplayVersion
          install_location = (Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue).InstallLocation
          uninstall       = (Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue).UninstallString
        }
      }
    }
  }
  return $found
}

function Dirs {
  $paths = @(
    (Join-Path $env:LOCALAPPDATA "Baton"),
    (Join-Path $env:LOCALAPPDATA "Programs\Baton"),
    (Join-Path $env:ProgramFiles "Baton"),
    (Join-Path ${env:ProgramFiles(x86)} "Baton"),
    (Join-Path $env:APPDATA "baton")
  )
  $out = @()
  foreach ($path in $paths) {
    if (Test-Path $path) {
      $exe = Join-Path $path "baton-desktop.exe"
      $out += [ordered]@{
        path    = $path
        exe     = (Test-Path $exe)
        version = $(if (Test-Path $exe) { (Get-Item $exe).VersionInfo.FileVersion } else { $null })
        sha256  = $(if (Test-Path $exe) { (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower() } else { $null })
      }
    }
  }
  return $out
}

function Shortcuts {
  $roots = @(
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"),
    (Join-Path $env:ProgramData "Microsoft\Windows\Start Menu\Programs"),
    ([Environment]::GetFolderPath("Desktop"))
  )
  $out = @()
  foreach ($root in $roots) {
    if (-not (Test-Path $root)) { continue }
    Get-ChildItem $root -Recurse -Filter "*.lnk" -ErrorAction SilentlyContinue | Where-Object { $_.Name -match "Baton" } | ForEach-Object {
      $out += $_.FullName
    }
  }
  return $out
}

function Snapshot([string]$label) {
  return [ordered]@{
    label      = $label
    uninstall  = @(Find-Uninstall)
    dirs       = @(Dirs)
    shortcuts  = @(Shortcuts)
    appdata    = (Test-Path (Join-Path $env:APPDATA "baton\config.json"))
  }
}

# インストーラを起動して、窓が出たか・終了コード・所要秒数を返す。
#
# 窓を見たいとき（/S と /P の差）だけポーリングする。ロールバックの段では -Wait で
# 終了コードだけを取る（ポーリング中に子プロセスが落ちる環境があるため）。
function Run-Installer([string]$arguments, [bool]$watchWindow = $false) {
  $started = Get-Date
  if (-not $watchWindow) {
    $p = Start-Process -FilePath $Installer -ArgumentList $arguments -PassThru -Wait
    $seconds = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
    $code = $null
    try { $code = $p.ExitCode } catch {}
    return [ordered]@{ arguments = $arguments; exit_code = $code; seconds = $seconds; saw_window = $null }
  }
  $p = Start-Process -FilePath $Installer -ArgumentList $arguments -PassThru
  $sawWindow = $false
  $deadline = $started.AddSeconds(180)
  while (-not $p.HasExited) {
    Start-Sleep -Milliseconds 200
    try { $p.Refresh() } catch { break }
    if ($p.MainWindowHandle -ne 0) { $sawWindow = $true }
    if ((Get-Date) -gt $deadline) { try { $p.Kill() } catch {} ; break }
  }
  $seconds = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
  $code = $null
  try { $code = $p.ExitCode } catch {}
  return [ordered]@{ arguments = $arguments; exit_code = $code; seconds = $seconds; saw_window = $sawWindow }
}

function Uninstall-Any {
  $entries = Find-Uninstall
  foreach ($entry in $entries) {
    if ([string]::IsNullOrWhiteSpace($entry.uninstall)) { continue }
    $command = $entry.uninstall.Trim()
    # "C:\...\uninstall.exe" /S の形。引用符を外して実行する。
    if ($command.StartsWith('"')) {
      $close = $command.IndexOf('"', 1)
      $exe = $command.Substring(1, $close - 1)
      $rest = $command.Substring($close + 1).Trim()
    } else {
      $parts = $command.Split(' ', 2)
      $exe = $parts[0]
      $rest = if ($parts.Length -gt 1) { $parts[1] } else { "" }
    }
    if (-not (Test-Path $exe)) { continue }
    Show "uninstall: $exe $rest /S"
    $p = Start-Process -FilePath $exe -ArgumentList "$rest /S".Trim() -PassThru -Wait
    Show "uninstall exit: $($p.ExitCode)"
  }
  Start-Sleep -Seconds 2
}

function Kill-App {
  Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 500
}

# 壊れた/残った exe が「起動できるか」だけを見る（制御チャネルは使わない）。
function Launch-Check([string]$exe) {
  if (-not (Test-Path $exe)) { return [ordered]@{ started = $false; reason = "exe が無い" } }
  Kill-App
  $env:BATON_E2E = "1"
  try {
    $p = Start-Process -FilePath $exe -ArgumentList "--show" -PassThru
  } catch {
    return [ordered]@{
      started      = $false
      error        = $_.Exception.Message
      file_version = (Get-Item $exe).VersionInfo.FileVersion
      sha256       = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
    }
  }
  Start-Sleep -Seconds 4
  $alive = $false
  try { $alive = -not $p.HasExited } catch {}
  $code = $null
  try { $code = $p.ExitCode } catch {}
  Kill-App
  return [ordered]@{
    started      = $alive
    exit_code    = $code
    file_version    = (Get-Item $exe).VersionInfo.FileVersion
    product_version = (Get-Item $exe).VersionInfo.ProductVersion
    sha256          = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
  }
}

try {
  Show "installer: $Installer"
  Show "size: $((Get-Item $Installer).Length) bytes"
  Show "sha256: $((Get-FileHash $Installer -Algorithm SHA256).Hash.ToLower())"

  # ── 環境 ──────────────────────────────────────────────
  $os = Get-CimInstance Win32_OperatingSystem
  $results["environment"] = [ordered]@{
    os                 = $os.Caption
    build              = $os.BuildNumber
    whoami             = (whoami)
    elevated           = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    enable_lua         = (Reg-Value "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System" "EnableLUA")
    consent_prompt     = (Reg-Value "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System" "ConsentPromptBehaviorAdmin")
    local_appdata      = $env:LOCALAPPDATA
    program_files      = $env:ProgramFiles
  }
  foreach ($key in $results["environment"].Keys) { Show "$key = $($results["environment"][$key])" }

  # ── ベースライン ──────────────────────────────────────
  Uninstall-Any
  Kill-App
  $baseline = Snapshot "baseline"
  $results["baseline"] = $baseline
  Show "baseline: uninstall=$($baseline.uninstall.Count) dirs=$($baseline.dirs.Count) shortcuts=$($baseline.shortcuts.Count)"

  # ── 1. 既定の install mode（/S）──────────────────────
  $silent = Run-Installer "/S" $true
  Start-Sleep -Seconds 2
  $silent["snapshot"] = Snapshot "after-silent"
  $results["silent"] = $silent
  Show "/S: exit=$($silent.exit_code) seconds=$($silent.seconds) window=$($silent.saw_window)"
  foreach ($entry in $silent.snapshot.uninstall) {
    Show "/S uninstall: hive=$($entry.hive) version=$($entry.display_version) location=$($entry.install_location)"
  }
  foreach ($dir in $silent.snapshot.dirs) { Show "/S dir: $($dir.path) version=$($dir.version)" }

  # 起動確認（per-user でも動くか）
  $exe = $null
  foreach ($dir in $silent.snapshot.dirs) {
    if ($dir.exe) { $exe = Join-Path $dir.path "baton-desktop.exe"; break }
  }
  if ($null -ne $exe) {
    $results["silent_launch"] = Launch-Check $exe
    Show "launch after /S: started=$($results['silent_launch'].started) version=$($results['silent_launch'].file_version)"
  } else {
    Show "launch after /S: exe が見つからない"
  }

  # ── 2. /P（passive）との差 ────────────────────────────
  Uninstall-Any
  Kill-App
  $passive = Run-Installer "/P" $true
  Start-Sleep -Seconds 2
  $passive["snapshot"] = Snapshot "after-passive"
  $results["passive"] = $passive
  Show "/P: exit=$($passive.exit_code) seconds=$($passive.seconds) window=$($passive.saw_window)"
  foreach ($entry in $passive.snapshot.uninstall) {
    Show "/P uninstall: hive=$($entry.hive) version=$($entry.display_version) location=$($entry.install_location)"
  }

  # ── 3. /ALLUSERS（machine-wide）──────────────────────
  Uninstall-Any
  Kill-App
  $allusers = Run-Installer "/S /ALLUSERS" $true
  Start-Sleep -Seconds 2
  $allusers["snapshot"] = Snapshot "after-allusers"
  $results["allusers"] = $allusers
  Show "/S /ALLUSERS: exit=$($allusers.exit_code) seconds=$($allusers.seconds) window=$($allusers.saw_window)"
  foreach ($entry in $allusers.snapshot.uninstall) {
    Show "/ALLUSERS uninstall: hive=$($entry.hive) version=$($entry.display_version) location=$($entry.install_location)"
  }
  foreach ($dir in $allusers.snapshot.dirs) { Show "/ALLUSERS dir: $($dir.path) version=$($dir.version)" }
  $results["allusers_installed_under_program_files"] = [bool]($allusers.snapshot.dirs | Where-Object { $_.path -like "$env:ProgramFiles*" })
  Show "/ALLUSERS put anything under Program Files: $($results['allusers_installed_under_program_files'])"

  # ── 4. ロールバック（適用の失敗）────────────────────
  Uninstall-Any
  Kill-App
  $first = Run-Installer "/S"
  Start-Sleep -Seconds 2
  $installed = Snapshot "before-rollback"
  $results["rollback_install"] = $first
  $exe = $null
  foreach ($dir in $installed.dirs) { if ($dir.exe) { $exe = Join-Path $dir.path "baton-desktop.exe"; break } }
  $rollback = [ordered]@{}
  if ($null -eq $exe) {
    $rollback["error"] = "exe が見つからない（rollback の前提が作れない）"
  } else {
    $before = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
    $rollback["installed_exe"] = $exe
    $rollback["before"] = $before
    Show "rollback: installed $exe"

    # 4-a. アプリを起動したまま上書きインストールする（実際の更新と同じ状況）。
    # exe の末尾に 1 バイト足してから入れる（置換されたら hash が元に戻る）。
    try {
      Kill-App
      [System.IO.File]::AppendAllText($exe, "X")
      $marker = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
      Show "rollback 4-a: marked hash=$($marker.Substring(0,12))"
      $app = Start-Process -FilePath $exe -ArgumentList "--show" -PassThru
      Start-Sleep -Seconds 3
      $running = -not $app.HasExited
      Show "rollback 4-a: app running=$running"
      $whileRunning = Run-Installer "/S"
      Start-Sleep -Seconds 2
      $stillRunning = $false
      try { $stillRunning = -not $app.HasExited } catch {}
      $after = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
      $rollback["app_running_install"] = [ordered]@{
        installer         = $whileRunning
        app_was_running   = $running
        app_still_running = $stillRunning
        marked_hash       = $marker
        hash_before       = $before
        hash_after        = $after
        replaced          = ($after -eq $before -and $marker -ne $before)
        launch            = (Launch-Check $exe)
      }
      Show "rollback 4-a: exit=$($whileRunning.exit_code) app_alive=$stillRunning replaced=$($after -eq $before) launch=$($rollback['app_running_install'].launch.started)"
    } catch {
      $rollback["app_running_install"] = [ordered]@{ error = $_.Exception.Message }
      Show "rollback 4-a ERROR: $($_.Exception.Message)"
    } finally {
      Kill-App
      Save
    }

    # 4-b. インストール先を書き込み不可にする。
    $dir = Split-Path $exe -Parent
    $user = $env:USERNAME
    try {
      Kill-App
      Show "rollback 4-b: denying write on $dir for $user"
      $null = icacls $dir /deny "${user}:(OI)(CI)(W)" 2>&1
      $denied = Run-Installer "/S"
      Show "rollback 4-b: installer exit=$($denied.exit_code) seconds=$($denied.seconds)"
      Start-Sleep -Seconds 2
      $after = $null
      $hashError = $null
      try { $after = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower() } catch { $hashError = $_.Exception.Message }
      $launch = $null
      try { $launch = Launch-Check $exe } catch { $launch = [ordered]@{ started = $false; error = $_.Exception.Message } }
      $rollback["readonly_dir"] = [ordered]@{
        installer    = $denied
        hash_before  = $before
        hash_after   = $after
        hash_error   = $hashError
        unchanged    = ($before -eq $after)
        launch       = $launch
      }
      Show "rollback (dir denied): exit=$($denied.exit_code) unchanged=$($before -eq $after) launch=$($launch.started)"
    } catch {
      $rollback["readonly_dir"] = [ordered]@{ error = $_.Exception.Message }
      Show "rollback 4-b ERROR: $($_.Exception.Message)"
    } finally {
      $null = icacls $dir /remove:d "${user}" 2>&1
      Save
    }

    # 4-c. 新しい exe を壊す（NSIS は旧版を残さないので、起動できなくなるはず）。
    try {
      Kill-App
      $reinstalled = Run-Installer "/S"
      Start-Sleep -Seconds 2
      $good = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
      $bytes = [System.IO.File]::ReadAllBytes($exe)
      for ($i = 0; $i -lt [Math]::Min(4096, $bytes.Length); $i++) { $bytes[$i] = 0x90 }
      try { [System.IO.File]::WriteAllBytes($exe, $bytes) } catch { Show "rollback 4-c: 壊せない: $($_.Exception.Message)" }
      $broken = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
      $backups = @(Get-ChildItem $dir -File -ErrorAction SilentlyContinue | Where-Object {
        $_.Name -match '\.(bak|old|orig)$' -or ($_.Name -match 'baton-desktop.*\.exe$' -and $_.Name -ne 'baton-desktop.exe')
      } | ForEach-Object { $_.Name })
      $rollback["broken_exe"] = [ordered]@{
        installer_rerun = $reinstalled
        hash_good       = $good
        hash_broken     = $broken
        backups         = $backups
        launch          = (Launch-Check $exe)
      }
      Show "rollback 4-c: broken launch=$($rollback['broken_exe'].launch.started) backups=$($backups.Count)"
    } catch {
      $rollback["broken_exe"] = [ordered]@{ error = $_.Exception.Message }
      Show "rollback 4-c ERROR: $($_.Exception.Message)"
    } finally {
      Save
    }
  }
  $results["rollback"] = $rollback

  # ── 後片付け ─────────────────────────────────────────
  Kill-App
  Uninstall-Any
  $results["after_cleanup"] = Snapshot "after-cleanup"
  Show "cleanup: uninstall=$($results['after_cleanup'].uninstall.Count) dirs=$($results['after_cleanup'].dirs.Count)"
  Show "done"
  Save
} catch {
  Show "ERROR: $($_.Exception.Message)"
  Show "$($_.ScriptStackTrace)"
  Save
  exit 1
}
