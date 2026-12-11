# Windows: 自己更新のインストーラ（NSIS）が 180 秒待っても終わらない件の計測。
#
#   powershell -File e2e/phase0/update-flake-probe.ps1 `
#       -OldP <0.7.4 /P の setup.exe> -OldS <0.7.4 /S の setup.exe> `
#       -FeedDir <latest.json と NSIS> -Work <作業 dir> -Port 8793 -Repeat 5 `
#       [-CpuLoad 6] [-PollDuringApply 1]
#
# 1 回ごとに: 旧版を /S で入れ直す → 起動 → check → download → 適用を監視。
# 監視では 250ms ごとに次を記録する（180 秒のあいだインストーラが何をしていたか）。
#   - インストーラのプロセス（%TEMP%\baton-update-*.exe）の生存・子プロセス
#   - そのプロセスが持つウィンドウ（タイトル・クラス・中身のテキスト）。
#     メッセージボックスなら class=#32770 になる
#   - インストール先 exe を書き込みで開けるか（共有違反 = 誰かが掴んでいる）と、
#     Restart Manager で見た「掴んでいるプロセス」の一覧
#   - baton-desktop / baton-update-worker-* の生存
# -PollDuringApply 1 のときは、e2e 本体と同じように適用中も 1 秒ごとに
# `--update-probe` で exe の版を確かめる（これが exe を掴むため、インストーラの
# 書き込みと衝突しうる）。0 にするとインストーラが終わってから確かめる。
param(
  [Parameter(Mandatory = $true)][string]$OldP,
  [Parameter(Mandatory = $true)][string]$OldS,
  [Parameter(Mandatory = $true)][string]$FeedDir,
  [Parameter(Mandatory = $true)][string]$Work,
  [int]$Port = 8793,
  [int]$Repeat = 5,
  [int]$CpuLoad = 0,
  [int]$PollDuringApply = 1,
  [int]$IterationTimeout = 75,
  [string]$OldVersion = "0.7.4",
  [string]$NewVersion = "0.7.5"
)

$ErrorActionPreference = "Stop"
$lines = New-Object System.Collections.Generic.List[string]
function Show([string]$text) {
  Write-Host "    │ $text"
  $lines.Add($text) | Out-Null
}

if (-not ("Win32Probe" -as [type])) {
  Add-Type @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;

public class Win32Probe {
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr hWnd, EnumWindowsProc cb, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll")]
  public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int max);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern int GetClassName(IntPtr hWnd, StringBuilder name, int max);

  // ── Restart Manager（インストーラが使うのと同じ API）────────────
  [StructLayout(LayoutKind.Sequential)]
  public struct RM_UNIQUE_PROCESS { public int dwProcessId; public FILETIME ProcessStartTime; }

  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct RM_PROCESS_INFO {
    public RM_UNIQUE_PROCESS Process;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string strAppName;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string strServiceShortName;
    public int ApplicationType;
    public uint AppStatus;
    public uint TSSessionId;
    [MarshalAs(UnmanagedType.Bool)] public bool bRestartable;
  }

  [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
  static extern int RmStartSession(out uint handle, int flags, string key);
  [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
  static extern int RmRegisterResources(uint handle, uint nFiles, string[] files,
    uint nApplications, RM_UNIQUE_PROCESS[] applications, uint nServices, string[] services);
  [DllImport("rstrtmgr.dll")]
  static extern int RmGetList(uint handle, out uint needed, ref uint count,
    [In, Out] RM_PROCESS_INFO[] infos, ref uint rebootReasons);
  [DllImport("rstrtmgr.dll")]
  static extern int RmEndSession(uint handle);

  // そのファイルを掴んでいるプロセス（"pid:name"）を返す。空なら誰も掴んでいない。
  public static string[] GetFileHolders(string path) {
    uint session;
    string key = Guid.NewGuid().ToString();
    if (RmStartSession(out session, 0, key) != 0) return new string[0];
    try {
      if (RmRegisterResources(session, 1, new[] { path }, 0, null, 0, null) != 0)
        return new string[0];
      uint needed = 0, count = 0, reasons = 0;
      int rc = RmGetList(session, out needed, ref count, null, ref reasons);
      if (rc == 234 && needed > 0) {
        var infos = new RM_PROCESS_INFO[needed];
        count = needed;
        rc = RmGetList(session, out needed, ref count, infos, ref reasons);
        if (rc == 0) {
          var result = new string[count];
          for (int i = 0; i < count; i++)
            result[i] = infos[i].Process.dwProcessId + ":" + infos[i].strAppName;
          return result;
        }
      }
      return new string[0];
    } finally {
      RmEndSession(session);
    }
  }

  // 指定 PID のトップレベルウィンドウ。子ウィンドウのテキストも読む。
  public static string[] WindowsOf(int[] pids) {
    var result = new List<string>();
    var set = new HashSet<int>(pids);
    EnumWindows((h, l) => {
      uint pid;
      GetWindowThreadProcessId(h, out pid);
      if (set.Contains((int)pid)) {
        var title = new StringBuilder(256);
        GetWindowText(h, title, 256);
        var cls = new StringBuilder(256);
        GetClassName(h, cls, 256);
        string vis = IsWindowVisible(h) ? "vis" : "hid";
        var children = new List<string>();
        EnumChildWindows(h, (c, l2) => {
          var text = new StringBuilder(512);
          GetWindowText(c, text, 512);
          if (text.Length > 0) children.Add(text.ToString());
          return true;
        }, IntPtr.Zero);
        string extra = children.Count > 0 ? " text=[" + string.Join("|", children) + "]" : "";
        result.Add(vis + "/" + title + "(" + cls + ")" + extra);
      }
      return true;
    }, IntPtr.Zero);
    return result.ToArray();
  }
}
"@
}

function Kill-App {
  Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Get-Process | Where-Object { $_.ProcessName -like "baton-update*" } | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 600
}
function AppExe {
  foreach ($path in @(
      (Join-Path $env:LOCALAPPDATA "Baton\baton-desktop.exe"),
      (Join-Path $env:LOCALAPPDATA "Programs\Baton\baton-desktop.exe"))) {
    if (Test-Path $path) { return $path }
  }
  return $null
}
function Test-ExeLock([string]$path) {
  if (-not $path -or -not (Test-Path $path)) { return "missing" }
  try {
    $fs = [System.IO.File]::Open($path, [System.IO.FileMode]::Open,
      [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
    $fs.Close()
    return "free"
  } catch {
    return "locked"
  }
}
function Control([string]$cmd, [string]$arg) {
  $payload = @{ cmd = $cmd }
  if ($arg) { $payload.arg = $arg }
  $json = ($payload | ConvertTo-Json -Compress) + "`n"
  $client = New-Object System.Net.Sockets.TcpClient
  try {
    $client.ReceiveTimeout = 5000
    $client.SendTimeout = 5000
    $connect = $client.BeginConnect("127.0.0.1", 41791, $null, $null)
    if (-not $connect.AsyncWaitHandle.WaitOne(2000)) { $client.Close(); return $null }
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
    Start-Sleep -Milliseconds 500
  }
  return $null
}
function Wait-Server([int]$seconds) {
  $deadline = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $deadline) {
    try {
      $response = Invoke-WebRequest -Uri "http://127.0.0.1:$Port/latest.json" -UseBasicParsing -TimeoutSec 5
      if ($response.StatusCode -eq 200) { return $true }
    } catch { }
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
    $null = Wait-Process -Id $p.Id -Timeout 5 -ErrorAction SilentlyContinue
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    if (Test-Path $out) { return ((Get-Content $out -Raw) -replace "\s+$", "").Trim() }
    return ""
  } catch {
    return ""
  } finally {
    Remove-Item $out, $err -ErrorAction SilentlyContinue
  }
}

function Invoke-Iteration([string]$label, [string]$setup, [int]$index) {
  Show ("{0} #{1} start (poll={2} load={3})" -f $label, $index, $PollDuringApply, $CpuLoad)
  Kill-App
  $install = Start-Process -FilePath $setup -ArgumentList "/S" -Wait -PassThru
  Start-Sleep -Milliseconds 1500
  $exe = AppExe
  if (-not $exe) { throw "baton-desktop.exe が無い（旧版のインストールに失敗）" }
  $installedVersion = Probe-Version $exe
  if ($installedVersion -ne $OldVersion) {
    throw "old install failed: probe='$installedVersion' expect=$OldVersion (exit $($install.ExitCode))"
  }

  $configDir = Join-Path $env:APPDATA "baton"
  New-Item -ItemType Directory -Force $configDir | Out-Null
  $configPath = Join-Path $configDir "config.json"
  $config = Get-Content $configPath -Raw | ConvertFrom-Json
  $config.update_check = $false
  $config.update_apply = $true
  $config.language = "ja"
  $config | ConvertTo-Json -Depth 6 | Set-Content -Path $configPath -Encoding utf8

  $env:BATON_E2E = "1"
  $env:BATON_CONFIG_DIR = $configDir
  $env:BATON_UPDATE_ENDPOINT = "http://127.0.0.1:$Port/latest.json"
  $env:WIN_DEV_NO_AUTOHIDE = "1"

  $log = Join-Path $Work ("$label-$index-app.log")
  $err = Join-Path $Work ("$label-$index-app.err")
  Start-Process -FilePath $exe -ArgumentList "--show" `
    -RedirectStandardOutput $log -RedirectStandardError $err | Out-Null

  $state = Wait-State 60 { param($s) "$($s.version)" -eq $OldVersion }
  if ($null -eq $state) { throw "the old version never answered" }

  $null = Control "check" $null
  $available = Wait-State 90 { param($s) $null -ne $s.update -and $s.update.phase -eq "available" }
  if ($null -eq $available) { throw "the update never became available" }

  $load = @()
  if ($CpuLoad -gt 0) {
    for ($i = 0; $i -lt $CpuLoad; $i++) {
      $load += Start-Process -FilePath "powershell" -ArgumentList @(
        "-NoProfile", "-Command", "while (`$true) { 1..200000 | ForEach-Object { `$_ } }"
      ) -WindowStyle Hidden -PassThru
    }
    Start-Sleep -Milliseconds 800
  }

  try {
    $null = Control "download" $null
    $start = Get-Date
    $samples = New-Object System.Collections.Generic.List[string]
    $applied = $false
    $failure = ""
    $sawInstaller = $false
    $seenAt = 0.0
    $lastInstallAt = 0.0
    $nextSample = 0.0
    while (((Get-Date) - $start).TotalSeconds -lt $IterationTimeout) {
      $elapsed = ((Get-Date) - $start).TotalSeconds
      if ($elapsed -ge $nextSample) {
        $nextSample = $elapsed + 0.5
        $installers = @(Get-Process | Where-Object {
            $_.ProcessName -like "baton-update*" -and $_.ProcessName -notlike "baton-update-worker*"
          })
        $apps = @(Get-Process -Name "baton-desktop" -ErrorAction SilentlyContinue)
        $windows = if ($installers.Count -gt 0) { [Win32Probe]::WindowsOf([int[]]@($installers | ForEach-Object { $_.Id })) } else { @() }
        $lock = Test-ExeLock $exe
        $holders = if ($lock -eq "locked") { [Win32Probe]::GetFileHolders($exe) } else { @() }
        $samples.Add(("{0,6:N1}s inst={1} win=[{2}] exe={3} holders=[{4}] app={5}" -f
            $elapsed, $installers.Count, ($windows -join ";"), $lock, ($holders -join ","), $apps.Count))
        if ($installers.Count -gt 0) {
          if (-not $sawInstaller) { $sawInstaller = $true; $seenAt = $elapsed }
          $lastInstallAt = $elapsed
        } elseif ($sawInstaller -and ($elapsed - $lastInstallAt) -gt 1.5) {
          # インストーラが終わった（ここで初めて exe を実行して版を確かめる）。
          $probe = Probe-Version $exe
          $samples.Add(("  installer gone after {0:N1}s; probe={1}" -f ($lastInstallAt - $seenAt), $probe))
          if ($probe -eq $NewVersion) { $applied = $true } else { $failure = "installer exited but probe=$probe" }
          break
        } elseif (-not $sawInstaller -and $elapsed -gt 40) {
          $failure = "the installer never started (40s)"
          break
        }
        # poll=1: e2e 本体と同じように、適用中も exe を実行して版を確かめる（衝突の再現）。
        if ($PollDuringApply -eq 1 -and $installers.Count -gt 0) {
          $null = Probe-Version $exe
        }
        $state = State
        if ($null -ne $state -and $null -ne $state.update -and $state.update.phase -eq "error") {
          $failure = $state.update.message
          break
        }
      }
      Start-Sleep -Milliseconds 200
    }
    if (-not $applied -and $failure -eq "") {
      $failure = "the installer did not finish in {0}s" -f $IterationTimeout
    }
    $duration = ((Get-Date) - $start).TotalSeconds
    if (-not $applied -and $PollDuringApply -eq 0) {
      # 適用中に触らない構成では、インストーラが終わってから確かめる。
      $applied = (Probe-Version $exe) -eq $NewVersion
    }
    $verdict = if ($applied) { "ok" } else { "FAIL" }
    Show ("{0} #{1} {2} {3:N1}s poll={4} load={5} {6}" -f
      $label, $index, $verdict, $duration, $PollDuringApply, $CpuLoad, $failure)
    $first = $samples | Select-Object -First 3
    $last = $samples | Select-Object -Last 4
    foreach ($s in @($first) + @("...") + @($last)) { Show ("    " + $s) }
    $script:results += [pscustomobject]@{
      mode = $label; index = $index; ok = $applied; seconds = [math]::Round($duration, 1)
      failure = $failure; cpu_load = $CpuLoad; poll = $PollDuringApply
      samples = ($samples -join "`n")
    }
    return $applied
  } finally {
    foreach ($p in $load) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
    Kill-App
  }
}

New-Item -ItemType Directory -Force $Work | Out-Null
Kill-App
$script:results = @()

$server = Start-Process -FilePath "node" -ArgumentList @((Join-Path $PSScriptRoot "serve.mjs"), $FeedDir, "$Port") `
  -PassThru -RedirectStandardOutput (Join-Path $Work "serve.log") -RedirectStandardError (Join-Path $Work "serve.err")
try {
  if (-not (Wait-Server 30)) { throw "the feed server did not start" }
  Show ("stage: feed ready (poll={0} load={1} repeat={2})" -f $PollDuringApply, $CpuLoad, $Repeat)

  $configDir = Join-Path $env:APPDATA "baton"
  $configPath = Join-Path $configDir "config.json"
  New-Item -ItemType Directory -Force $configDir | Out-Null
  if (-not (Test-Path $configPath)) {
    [ordered]@{
      version = 1
      identity = [ordered]@{ device_id = "d-flake"; public_key = "k"; private_key = "k" }
      host = [ordered]@{ server = "wss://127.0.0.1:1/phase0/v1/link"; deviceId = "d-host"; identityKey = "h"; name = "mock-host" }
      paired_at = 1765000000000
      theme = "dark"; language = "ja"; update_check = $true; update_apply = $true
    } | ConvertTo-Json -Depth 6 | Set-Content -Path $configPath -Encoding utf8
  }

  # 製品の比較: /P と /S を同じ条件で交互に回す（片方だけ先に偏らないように）。
  for ($i = 1; $i -le $Repeat; $i++) {
    foreach ($mode in @(@("P", $OldP), @("S", $OldS))) {
      try {
        $null = Invoke-Iteration $mode[0] $mode[1] $i
      } catch {
        Show ("{0} #{1} FAIL setup: {2}" -f $mode[0], $i, $_.Exception.Message)
        $script:results += [pscustomobject]@{
          mode = $mode[0]; index = $i; ok = $false; seconds = 0
          failure = "setup: $($_.Exception.Message)"; cpu_load = $CpuLoad; poll = $PollDuringApply; samples = ""
        }
        Kill-App
      }
    }
  }
} catch {
  Show ("probe aborted: " + $_.Exception.Message)
  Show ("  at: " + ($_.ScriptStackTrace -replace "`n", " / "))
  throw
} finally {
  Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
}

Show ""
foreach ($mode in @("P", "S")) {
  $rows = @($script:results | Where-Object { $_.mode -eq $mode })
  $ok = @($rows | Where-Object { $_.ok }).Count
  $times = @($rows | Where-Object { $_.ok } | ForEach-Object { $_.seconds })
  $avg = if ($times.Count -gt 0) { ($times | Measure-Object -Average).Average } else { 0 }
  Show ("SUMMARY {0}: {1}/{2} ok avg={3:N1}s (poll={4} load={5})" -f $mode, $ok, $rows.Count, $avg, $PollDuringApply, $CpuLoad)
}
foreach ($row in $script:results | Where-Object { -not $_.ok }) {
  Show ("FAILED {0} #{1}: {2}" -f $row.mode, $row.index, $row.failure)
  foreach ($s in ($row.samples -split "`n")) { Show ("    " + $s) }
}
$json = $script:results | ConvertTo-Json -Depth 4
Set-Content -Path (Join-Path $Work "flake-probe.json") -Value $json -Encoding utf8
$lines | Set-Content -Path (Join-Path $Work "flake-probe.txt") -Encoding utf8
