# Windows の実画面で、ライト/ダーク両方のスクリーンショットを撮り、
# 角丸・縁・パネルがウインドウの実形状と一致しているかを確かめる。
#
#   powershell -File app/desktop-egui/scripts/capture-theme.ps1 `
#       -App <baton-desktop.exe> -Out <dir> -ConfigDir <temp dir>
#
# 仕組み:
#   - 画面全体をマゼンタのフォームで覆い、その手前にアプリ（常に最前面）を出す。
#     角丸の外側（透明な部分）はマゼンタに見えるはず。
#   - レジストリの AppsUseLightTheme を 0 → 1 に切り替え、アプリを再起動せずに
#     配色が変わること（追従）を見る。
#   - クライアント矩形を撮り、中心の明るさ（ライト/ダーク）、辺の内側 2px/6px が
#     マゼンタ（＝透明な帯）でないこと、四隅が角丸になっていることを検査する。
#   - 終了時にレジストリを元へ戻し、アプリとフォームを閉じる。

param(
  [Parameter(Mandatory = $true)][string]$App,
  [Parameter(Mandatory = $true)][string]$Out,
  [string]$ConfigDir = ""
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
if ([string]::IsNullOrWhiteSpace($ConfigDir)) {
  $ConfigDir = Join-Path $env:TEMP ("baton-visual-" + [guid]::NewGuid().ToString("N"))
}
New-Item -ItemType Directory -Force $ConfigDir | Out-Null

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public struct RECT { public int Left, Top, Right, Bottom; }
public struct POINT { public int X, Y; }
public class Win32Visual {
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern IntPtr FindWindow(string lpClassName, string lpWindowName);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);

  // プロセスの可視ウインドウのうち、クライアントが一番大きいものを返す。
  public static IntPtr FindLargest(int pid) {
    IntPtr best = IntPtr.Zero; int bestArea = 0;
    EnumWindows(delegate(IntPtr h, IntPtr l) {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != (uint)pid) return true;
      if (!IsWindowVisible(h)) return true;
      RECT r; if (!GetClientRect(h, out r)) return true;
      int area = (r.Right - r.Left) * (r.Bottom - r.Top);
      if (area > bestArea) { bestArea = area; best = h; }
      return true;
    }, IntPtr.Zero);
    return best;
  }
}
"@

$personalize = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
$registryPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
$hadValue = $false
$oldValue = 1
try {
  $oldValue = (Get-ItemProperty -Path $registryPath -Name AppsUseLightTheme -ErrorAction Stop).AppsUseLightTheme
  $hadValue = $true
} catch {
  $hadValue = $false
}
function Set-Theme([int]$light) {
  New-ItemProperty -Path $registryPath -Name AppsUseLightTheme -Value $light `
    -PropertyType DWord -Force | Out-Null
}
function Get-Luma([System.Drawing.Color]$c) {
  return (0.2126 * $c.R + 0.7152 * $c.G + 0.0722 * $c.B)
}
function Is-Magenta([System.Drawing.Color]$c) {
  return ($c.R -gt 190 -and $c.G -lt 90 -and $c.B -gt 190)
}
function Capture-Png([string]$path, [IntPtr]$hwnd) {
  $rect = New-Object RECT
  if (-not [Win32Visual]::GetClientRect($hwnd, [ref]$rect)) { throw "GetClientRect failed (hwnd=$hwnd)" }
  $w = $rect.Right - $rect.Left
  $h = $rect.Bottom - $rect.Top
  if ($w -le 0 -or $h -le 0) {
    throw "bad client rect: hwnd=$hwnd left=$($rect.Left) top=$($rect.Top) right=$($rect.Right) bottom=$($rect.Bottom)"
  }
  $origin = New-Object POINT
  $origin.X = 0; $origin.Y = 0
  if (-not [Win32Visual]::ClientToScreen($hwnd, [ref]$origin)) { throw "ClientToScreen failed" }
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $gfx = [System.Drawing.Graphics]::FromImage($bmp)
  $gfx.CopyFromScreen($origin.X, $origin.Y, 0, 0, (New-Object System.Drawing.Size $w, $h))
  $gfx.Dispose()
  $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
  return @{ width = $w; height = $h; x = $origin.X; y = $origin.Y }
}
function Sample-Png([string]$path, [int]$x, [int]$y) {
  $bmp = [System.Drawing.Bitmap]::FromFile($path)
  try { return $bmp.GetPixel($x, $y) } finally { $bmp.Dispose() }
}
function Wait-Theme([string]$path, [string]$direction, [IntPtr]$hwnd, [int]$timeoutSec = 20) {
  $deadline = (Get-Date).AddSeconds($timeoutSec)
  while ((Get-Date) -lt $deadline) {
    $script:captureSize = Capture-Png $path $hwnd
    $p = Sample-Png $path ([int]($script:captureSize.width / 2)) ([int]($script:captureSize.height / 2))
    $luma = Get-Luma $p
    if ($direction -eq "light" -and $luma -gt 140) { return $luma }
    if ($direction -eq "dark" -and $luma -lt 90) { return $luma }
    Start-Sleep -Milliseconds 250
  }
  return $null
}

# 画面全体をマゼンタで覆う（角丸の外側が透明ならここが見える）。
$form = New-Object System.Windows.Forms.Form
$form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::None
$form.WindowState = [System.Windows.Forms.FormWindowState]::Maximized
$form.BackColor = [System.Drawing.Color]::Magenta
$form.Show()
[System.Windows.Forms.Application]::DoEvents()

# メイン画面（ペアリング済み）を出すための最小の設定。
$config = [ordered]@{
  version    = 1
  identity   = [ordered]@{ device_id = "d-visual"; public_key = "visual-public"; private_key = "visual-private" }
  host       = [ordered]@{ server = "wss://127.0.0.1:1/visual"; deviceId = "d-visual-host"; identityKey = "visual-host-key"; name = "visual-host" }
  paired_at  = 1765000000000
  theme      = "system"
  language   = "ja"
  update_check = $false
  update_apply = $false
}
$config | ConvertTo-Json -Depth 6 | Set-Content -Path (Join-Path $ConfigDir "config.json") -Encoding utf8

$appProc = $null
$checks = [ordered]@{}
try {
  $env:BATON_E2E = "1"
  $env:BATON_CONFIG_DIR = $ConfigDir
  $env:WIN_DEV_NO_AUTOHIDE = "1"
  Set-Theme 0
  $appProc = Start-Process -FilePath $App -ArgumentList "--show" `
    -RedirectStandardOutput (Join-Path $Out "app.out") `
    -RedirectStandardError (Join-Path $Out "app.err") -PassThru
  $deadline = (Get-Date).AddSeconds(30)
  $hwnd = [IntPtr]::Zero
  while ((Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 250
    $candidate = [Win32Visual]::FindWindow($null, "Baton")
    if ($candidate -eq [IntPtr]::Zero) { $candidate = [Win32Visual]::FindLargest($appProc.Id) }
    if ($candidate -ne [IntPtr]::Zero) {
      $rect = New-Object RECT
      if ([Win32Visual]::GetClientRect($candidate, [ref]$rect)) {
        $area = ($rect.Right - $rect.Left) * ($rect.Bottom - $rect.Top)
        if ($area -ge 100000) { $hwnd = $candidate; break }
      }
    }
  }
  if ($hwnd -eq [IntPtr]::Zero) { throw "the app window did not appear (a visible window with a real client area)" }
  [Win32Visual]::ShowWindow($hwnd, 5) | Out-Null
  Write-Host ("HWND=" + $hwnd + " pid=" + $appProc.Id + " exited=" + $appProc.HasExited)
  $wr = New-Object RECT
  if ([Win32Visual]::GetWindowRect($hwnd, [ref]$wr)) {
    Write-Host ("WINDOW_RECT=" + $wr.Left + "," + $wr.Top + "," + $wr.Right + "," + $wr.Bottom)
  } else {
    Write-Host "WINDOW_RECT=<failed>"
  }
  [Win32Visual]::SetForegroundWindow($hwnd) | Out-Null
  Start-Sleep -Milliseconds 800

  $darkLuma = Wait-Theme (Join-Path $Out "dark.png") "dark" $hwnd 15
  if ($null -eq $darkLuma) { throw "the app did not start in the dark theme" }

  Set-Theme 1
  $lightLuma = Wait-Theme (Join-Path $Out "light.png") "light" $hwnd 20
  if ($null -eq $lightLuma) { throw "the app did not follow the light theme" }
  # 安定した画像を 1 枚撮り直す。
  Start-Sleep -Milliseconds 400
  $script:captureSize = Capture-Png (Join-Path $Out "light.png") $hwnd
  $lightCenter = Sample-Png (Join-Path $Out "light.png") ([int]($script:captureSize.width / 2)) ([int]($script:captureSize.height / 2))

  $w = $script:captureSize.width
  $h = $script:captureSize.height
  $checks["client"] = "$w x $h"

  function Edge-Checks([string]$path, [string]$label) {
    $points = @(
      @{ name = "top2"; x = [int]($w / 2); y = 2 },
      @{ name = "top6"; x = [int]($w / 2); y = 6 },
      @{ name = "bottom2"; x = [int]($w / 2); y = $h - 3 },
      @{ name = "left2"; x = 2; y = [int]($h / 2) },
      @{ name = "left6"; x = 6; y = [int]($h / 2) },
      @{ name = "right2"; x = $w - 3; y = [int]($h / 2) },
      @{ name = "corner2"; x = 2; y = 2 },
      @{ name = "corner10"; x = 10; y = 10 }
    )
    $result = [ordered]@{}
    foreach ($p in $points) {
      $c = Sample-Png $path $p.x $p.y
      $result[$p.name] = [ordered]@{ r = $c.R; g = $c.G; b = $c.B; luma = [math]::Round((Get-Luma $c), 1); magenta = (Is-Magenta $c) }
      Write-Host ("EDGE {0} {1} rgb={2},{3},{4} magenta={5}" -f $label, $p.name, $c.R, $c.G, $c.B, (Is-Magenta $c))
      if ($p.name -in @("top2", "top6", "bottom2", "left2", "left6", "right2") -and (Is-Magenta $c)) {
        throw "$label`: the window edge at $($p.name) is transparent (magenta) - the panel does not fill the window"
      }
    }
    return $result
  }

  $darkEdges = Edge-Checks (Join-Path $Out "dark.png") "dark"
  $lightEdges = Edge-Checks (Join-Path $Out "light.png") "light"
  $checks["dark_edges"] = $darkEdges
  $checks["light_edges"] = $lightEdges
  $darkCenter = Sample-Png (Join-Path $Out "dark.png") ([int]($w / 2)) ([int]($h / 2))
  Write-Host ("EDGE dark center rgb={0},{1},{2}" -f $darkCenter.R, $darkCenter.G, $darkCenter.B)
  function Same-Color($a, $b) {
    return ([math]::Abs($a.R - $b.R) -le 6 -and [math]::Abs($a.G - $b.G) -le 6 -and [math]::Abs($a.B - $b.B) -le 6)
  }
  if (Same-Color $darkEdges["corner2"] $darkCenter -or Same-Color $lightEdges["corner2"] $lightCenter) {
    throw "the panel reaches the window corner (corner2 is the panel colour) - the window shape is not rounded"
  }
  $checks["dark_center_luma"] = [math]::Round($darkLuma, 1)
  $checks["light_center_luma"] = [math]::Round((Get-Luma $lightCenter), 1)
  if ($checks["dark_center_luma"] -ge 90) { throw "the dark theme is not dark" }
  if ($checks["light_center_luma"] -le 140) { throw "the light theme is not light" }

  # パネルがクライアント全面を覆っているか（中央行/列の端から端まで非マゼンタ）。
  $row = $h / 2
  $bmp = [System.Drawing.Bitmap]::FromFile((Join-Path $Out "dark.png"))
  try {
    $left = 0
    while ($left -lt $w -and (Is-Magenta $bmp.GetPixel($left, [int]$row))) { $left++ }
    $right = $w - 1
    while ($right -ge 0 -and (Is-Magenta $bmp.GetPixel($right, [int]$row))) { $right-- }
    $checks["panel_width"] = ($right - $left + 1)
    $col = $w / 2
    $top = 0
    while ($top -lt $h -and (Is-Magenta $bmp.GetPixel([int]$col, $top))) { $top++ }
    $bottom = $h - 1
    while ($bottom -ge 0 -and (Is-Magenta $bmp.GetPixel([int]$col, $bottom))) { $bottom-- }
    $checks["panel_height"] = ($bottom - $top + 1)
  } finally {
    $bmp.Dispose()
  }
  $checks["panel_fills_client"] = ($checks["panel_width"] -eq $w -and $checks["panel_height"] -eq $h)
  if (-not $checks["panel_fills_client"]) {
    throw "the panel does not fill the client ($($checks['panel_width'])x$($checks['panel_height']) vs ${w}x${h})"
  }

  $checks["result"] = "PASS"
  $checks | ConvertTo-Json -Depth 6 | Set-Content -Path (Join-Path $Out "capture-result.json") -Encoding utf8
  Write-Host ("RESULT: PASS client={0}x{1} dark_luma={2} light_luma={3}" -f $w, $h, $checks["dark_center_luma"], $checks["light_center_luma"])
  Write-Host ("PANEL: {0}x{1} (client {2}x{3})" -f $checks["panel_width"], $checks["panel_height"], $w, $h)
  Write-Host ("SHOT_DARK=" + (Join-Path $Out "dark.png"))
  Write-Host ("SHOT_LIGHT=" + (Join-Path $Out "light.png"))
  # アプリの起動ログ（egui の raw.system_theme とレジストリの実測）を出す。
  $appErr = Join-Path $Out "app.err"
  if (Test-Path $appErr) {
    Get-Content $appErr | Where-Object { $_ -match "system theme" } | ForEach-Object { Write-Host ("APP_LOG: " + $_) }
  }
  # 画像そのものをログから取り出せるように base64 で出す（60k 文字ずつ）。
  foreach ($name in @("dark", "light")) {
    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $Out "$name.png"))
    $b64 = [Convert]::ToBase64String($bytes)
    Write-Host ("PNG_B64_" + $name.ToUpper() + "_BEGIN")
    for ($i = 0; $i -lt $b64.Length; $i += 60000) {
      Write-Host $b64.Substring($i, [Math]::Min(60000, $b64.Length - $i))
    }
    Write-Host ("PNG_B64_" + $name.ToUpper() + "_END")
  }
  exit 0
} catch {
  Write-Host ("RESULT: FAIL " + $_.Exception.Message)
  exit 1
} finally {
  if ($null -ne $appProc) {
    try { $appProc.Kill() } catch {}
  }
  try { $form.Close(); $form.Dispose() } catch {}
  if ($hadValue) { Set-Theme $oldValue } else {
    Remove-ItemProperty -Path $registryPath -Name AppsUseLightTheme -ErrorAction SilentlyContinue
  }
}
