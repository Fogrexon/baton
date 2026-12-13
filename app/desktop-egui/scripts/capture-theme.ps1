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
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern int GetWindowRgn(IntPtr hWnd, IntPtr hRgn);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern int GetClassName(IntPtr hWnd, System.Text.StringBuilder name, int max);
  [DllImport("user32.dll")] public static extern int SetWindowRgn(IntPtr hWnd, IntPtr hRgn, bool redraw);
  [DllImport("gdi32.dll")] public static extern IntPtr CreateRectRgn(int left, int top, int right, int bottom);
  [DllImport("gdi32.dll")] public static extern IntPtr CreateRoundRectRgn(int left, int top, int right, int bottom, int w, int h);
  [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr obj);
  [DllImport("gdi32.dll")] public static extern bool PtInRegion(IntPtr rgn, int x, int y);
  [DllImport("gdi32.dll")] public static extern int GetRgnBox(IntPtr rgn, out RECT rect);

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
# 可視のコンソールウインドウ（ConsoleWindowClass）の数。
function Count-ConsoleWindows {
  $script:consoleCount = 0
  [Win32Visual]::EnumWindows({
    param($h, $l)
    if ([Win32Visual]::IsWindowVisible($h)) {
      $sb = New-Object System.Text.StringBuilder 256
      [void][Win32Visual]::GetClassName($h, $sb, 256)
      if ($sb.ToString() -eq "ConsoleWindowClass") { $script:consoleCount++ }
    }
    return $true
  }, [IntPtr]::Zero) | Out-Null
  return $script:consoleCount
}

# PE の Optional Header の Subsystem（2 = GUI / 3 = コンソール）。
function Get-PeSubsystem([string]$path) {
  $bytes = [System.IO.File]::ReadAllBytes($path)
  $lfanew = [BitConverter]::ToInt32($bytes, 0x3C)
  $optional = $lfanew + 4 + 20
  return [BitConverter]::ToUInt16($bytes, $optional + 68)
}

# 窓に region が付いているか。
function Has-Region([IntPtr]$hwnd) {
  $rgn = [Win32Visual]::CreateRectRgn(0, 0, 1, 1)
  try {
    return ([Win32Visual]::GetWindowRgn($hwnd, $rgn) -ne 0)
  } finally {
    [void][Win32Visual]::DeleteObject($rgn)
  }
}

# 窓の実形状（region）を測る。角丸の半径は「上辺/左辺で内側が始まる座標」で見る。
function Measure-Region([IntPtr]$hwnd, [int]$expectRadius) {
  $rgn = [Win32Visual]::CreateRectRgn(0, 0, 1, 1)
  try {
    $type = [Win32Visual]::GetWindowRgn($hwnd, $rgn)
    if ($type -eq 0) { throw "the window has no region (the shape is still a rectangle)" }
    $box = New-Object RECT
    [void][Win32Visual]::GetRgnBox($rgn, [ref]$box)
    $w = $box.Right - $box.Left
    $h = $box.Bottom - $box.Top

    # 上辺（y=0）と左辺（x=0）で、内側に入る最初/最後の座標。
    function First-Inside([int]$axis, [int]$max) {
      for ($i = 0; $i -lt $max; $i++) {
        $inside = if ($axis -eq 0) { [Win32Visual]::PtInRegion($rgn, $i, 0) } else { [Win32Visual]::PtInRegion($rgn, 0, $i) }
        if ($inside) { return $i }
      }
      return -1
    }
    function Last-Inside([int]$axis, [int]$max) {
      for ($i = $max - 1; $i -ge 0; $i--) {
        $inside = if ($axis -eq 0) { [Win32Visual]::PtInRegion($rgn, $i, 0) } else { [Win32Visual]::PtInRegion($rgn, 0, $i) }
        if ($inside) { return $i }
      }
      return -1
    }
    $topLeft = First-Inside 0 $w
    $topRight = ($w - 1) - (Last-Inside 0 $w)
    $leftTop = First-Inside 1 $h
    $leftBottom = ($h - 1) - (Last-Inside 1 $h)

    $result = [ordered]@{
      type          = $type
      width         = $w
      height        = $h
      radius_top    = $topLeft
      radius_right  = $topRight
      radius_left   = $leftTop
      radius_bottom = $leftBottom
      corner_1_1    = [Win32Visual]::PtInRegion($rgn, 1, 1)
      corner_w_1    = [Win32Visual]::PtInRegion($rgn, $w - 1, 1)
      corner_1_h_1  = [Win32Visual]::PtInRegion($rgn, 1, $h - 1)
      corner_wh     = [Win32Visual]::PtInRegion($rgn, $w - 1, $h - 1)
      edge_top      = [Win32Visual]::PtInRegion($rgn, [int]($w / 2), 0)
      edge_left     = [Win32Visual]::PtInRegion($rgn, 0, [int]($h / 2))
      center        = [Win32Visual]::PtInRegion($rgn, [int]($w / 2), [int]($h / 2))
    }
    Write-Host ("REGION type={0} {1}x{2} r(top={3},right={4},left={5},bottom={6}) expect={7} corners={8}/{9}/{10}/{11} edges={12}/{13} center={14}" -f `
      $result.type, $w, $h, $topLeft, $topRight, $leftTop, $leftBottom, $expectRadius, `
      $result.corner_1_1, $result.corner_w_1, $result.corner_1_h_1, $result.corner_wh, `
      $result.edge_top, $result.edge_left, $result.center)

    # region はクライアントを覆う（CreateRoundRectRgn(0,0,w+1,h+1) なので +1 まで許す）。
    if ($w -lt $script:clientWidth -or $w -gt ($script:clientWidth + 1) -or
        $h -lt $script:clientHeight -or $h -gt ($script:clientHeight + 1)) {
      throw "the window region is $($w)x$($h) but the client is $($script:clientWidth)x$($script:clientHeight)"
    }
    foreach ($corner in @("corner_1_1", "corner_w_1", "corner_1_h_1", "corner_wh")) {
      if ($result[$corner]) { throw "the window region is not rounded ($corner is inside)" }
    }
    foreach ($edge in @("edge_top", "edge_left", "center")) {
      if (-not $result[$edge]) { throw "the window region is missing the $edge point" }
    }
    foreach ($measured in @($topLeft, $topRight, $leftTop, $leftBottom)) {
      if ([Math]::Abs($measured - $expectRadius) -gt 2) {
        throw "the region radius $measured does not match the drawn corner $expectRadius"
      }
    }
    return $result
  } finally {
    [void][Win32Visual]::DeleteObject($rgn)
  }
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
# スナップショットの中でパネルが占める範囲（マゼンタ＝窓の外か透明な部分を除く）。
function Measure-Panel([string]$path, [int]$w, [int]$h) {
  $bmp = [System.Drawing.Bitmap]::FromFile($path)
  try {
    $row = [int]($h / 2)
    $left = 0
    while ($left -lt $w -and (Is-Magenta $bmp.GetPixel($left, $row))) { $left++ }
    $right = $w - 1
    while ($right -ge 0 -and (Is-Magenta $bmp.GetPixel($right, $row))) { $right-- }
    $col = [int]($w / 2)
    $top = 0
    while ($top -lt $h -and (Is-Magenta $bmp.GetPixel($col, $top))) { $top++ }
    $bottom = $h - 1
    while ($bottom -ge 0 -and (Is-Magenta $bmp.GetPixel($col, $bottom))) { $bottom-- }
    return [ordered]@{
      left = $left; right = $right; top = $top; bottom = $bottom
      width = ($right - $left + 1); height = ($bottom - $top + 1)
    }
  } finally {
    $bmp.Dispose()
  }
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
  # DWM の 1px フレームぶん、クライアント原点は窓の上端より 1px 下になる。
  # 画面から撮れるのは「窓の中の可視クライアント」だけなので、窓の矩形で切る。
  $window = New-Object RECT
  [void][Win32Visual]::GetWindowRect($hwnd, [ref]$window)
  $w = [Math]::Min($w, $window.Right - $origin.X)
  $h = [Math]::Min($h, $window.Bottom - $origin.Y)
  if ($w -le 0 -or $h -le 0) { throw "the visible client is empty" }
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
    [System.Windows.Forms.Application]::DoEvents()
    Start-Sleep -Milliseconds 250
  }
  return $null
}

# 窓の高さが `quietSec` 秒のあいだ変わらなくなるまで待つ。エラー帯（4 秒で消える）が
# 出ている間は窓が帯の分だけ伸びるので、帯が引くまで待ってから「帯なし」を撮る。
function Wait-Stable([IntPtr]$hwnd, [double]$quietSec = 5.0, [int]$timeoutSec = 40) {
  $deadline = (Get-Date).AddSeconds($timeoutSec)
  $last = -1
  $since = Get-Date
  while ((Get-Date) -lt $deadline) {
    $rect = New-Object RECT
    [void][Win32Visual]::GetClientRect($hwnd, [ref]$rect)
    $height = $rect.Bottom - $rect.Top
    if ($height -ne $last) {
      $last = $height
      $since = Get-Date
    } elseif (((Get-Date) - $since).TotalSeconds -ge $quietSec) {
      return $height
    }
    [System.Windows.Forms.Application]::DoEvents()
    Start-Sleep -Milliseconds 150
  }
  Write-Host ("WAIT_STABLE timed out (height still changing, last={0})" -f $last)
  return $last
}

# 試験用の制御チャネル（BATON_E2E=1 の localhost:41791）へ 1 コマンド送る。
function Send-Control([string]$cmd, [string]$arg = "") {
  $client = New-Object System.Net.Sockets.TcpClient
  try {
    $client.Connect("127.0.0.1", 41791)
    $stream = $client.GetStream()
    $json = (@{ cmd = $cmd; arg = $arg } | ConvertTo-Json -Compress) + "`n"
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($json)
    $stream.Write($bytes, 0, $bytes.Length)
    $stream.Flush()
    $reader = New-Object System.IO.StreamReader($stream, [System.Text.Encoding]::UTF8)
    return $reader.ReadLine()
  } finally {
    $client.Close()
  }
}

# 撮った PNG をログへ base64 で出す（`gh run view --log` から復元する）。
function Emit-Png([string]$name) {
  $bytes = [System.IO.File]::ReadAllBytes((Join-Path $Out "$name.png"))
  $b64 = [Convert]::ToBase64String($bytes)
  $tag = $name.ToUpper().Replace("-", "_")
  Write-Host ("PNG_B64_" + $tag + "_BEGIN")
  for ($i = 0; $i -lt $b64.Length; $i += 60000) {
    Write-Host $b64.Substring($i, [Math]::Min(60000, $b64.Length - $i))
  }
  Write-Host ("PNG_B64_" + $tag + "_END")
}

# 画面全体をマゼンタで覆う（角丸の外側が透明＝窓の外ならここが見える）。
# 別プロセスのジョブで Application.Run まで回す（メッセージループが無いと描かれない）。
$backdropJob = Start-Job -ScriptBlock {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $form = New-Object System.Windows.Forms.Form
  $form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::None
  $form.StartPosition = [System.Windows.Forms.FormStartPosition]::Manual
  $form.Bounds = New-Object System.Drawing.Rectangle 0, 0, 4000, 4000
  $form.BackColor = [System.Drawing.Color]::Magenta
  # ランナーのコンソールより前に出す（アプリはさらに後から出るので、上に来る）。
  $form.TopMost = $true
  $form.Show()
  [System.Windows.Forms.Application]::Run($form)
}
Start-Sleep -Seconds 2

# 背景（マゼンタ）が実際に描かれているかを、窓の外の点で確かめる。
function Test-Backdrop {
  $bmp = New-Object System.Drawing.Bitmap 64, 64
  $gfx = [System.Drawing.Graphics]::FromImage($bmp)
  try {
    $gfx.CopyFromScreen(2, 2, 0, 0, (New-Object System.Drawing.Size 64, 64))
  } finally {
    $gfx.Dispose()
  }
  $c = $bmp.GetPixel(2, 2)
  $bmp.Dispose()
  Write-Host ("BACKDROP rgb={0},{1},{2} magenta={3}" -f $c.R, $c.G, $c.B, (Is-Magenta $c))
  return (Is-Magenta $c)
}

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
  # GUI subsystem なら新しいコンソールは作られない（数を比べる）。
  $consoleBefore = Count-ConsoleWindows
  Write-Host ("CONSOLE before={0}" -f $consoleBefore)
  $subsystem = Get-PeSubsystem $App
  Write-Host ("SUBSYSTEM={0} (2 = GUI, 3 = console)" -f $subsystem)
  Set-Theme 0
  $appProc = Start-Process -FilePath $App -ArgumentList "--show" `
    -RedirectStandardOutput (Join-Path $Out "app.out") `
    -RedirectStandardError (Join-Path $Out "app.err") -PassThru
  $deadline = (Get-Date).AddSeconds(30)
  $hwnd = [IntPtr]::Zero
  while ((Get-Date) -lt $deadline) {
    # 背景のフォームを描かせる（非対話セッションでもここで描画されることがある）。
    [System.Windows.Forms.Application]::DoEvents()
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
  for ($i = 0; $i -lt 8; $i++) {
    [System.Windows.Forms.Application]::DoEvents()
    Start-Sleep -Milliseconds 100
  }
  $consoleAfter = Count-ConsoleWindows
  Write-Host ("CONSOLE after={0}" -f $consoleAfter)
  # GUI subsystem（release）のときだけ「コンソールの窓が増えない」ことを要求する。
  # debug ビルドは端末向けに console subsystem のままなので数えるだけ。
  if ($subsystem -eq 2 -and $consoleAfter -gt $consoleBefore) {
    throw "starting the app opened a console window ($consoleBefore -> $consoleAfter)"
  }
  $script:backdropVisible = Test-Backdrop
  $dpi = [Win32Visual]::GetDpiForWindow($hwnd)
  Write-Host ("DPI={0} scale={1}" -f $dpi, ($dpi / 96.0))

  $darkLuma = Wait-Theme (Join-Path $Out "dark.png") "dark" $hwnd 15
  if ($null -eq $darkLuma) { throw "the app did not start in the dark theme" }
  # 窓のサイズが落ち着いてから撮り直す（遷移中の 1px と、起動直後のエラー帯を掴まない）。
  $null = Wait-Stable $hwnd 5.0 40
  $darkSize = Capture-Png (Join-Path $Out "dark.png") $hwnd

  Set-Theme 1
  $lightLuma = Wait-Theme (Join-Path $Out "light.png") "light" $hwnd 20
  if ($null -eq $lightLuma) { throw "the app did not follow the light theme" }
  # 安定した画像を 1 枚撮り直す（エラー帯が引いてから）。
  $null = Wait-Stable $hwnd 5.0 40
  $lightSize = Capture-Png (Join-Path $Out "light.png") $hwnd
  $lightCenter = Sample-Png (Join-Path $Out "light.png") ([int]($lightSize.width / 2)) ([int]($lightSize.height / 2))

  Write-Host ("SHOT_SIZE dark={0}x{1} light={2}x{3}" -f $darkSize.width, $darkSize.height, $lightSize.width, $lightSize.height)
  foreach ($name in @("dark", "light")) {
    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $Out "$name.png"))
    $b64 = [Convert]::ToBase64String($bytes)
    Write-Host ("PNG_B64_" + $name.ToUpper() + "_BEGIN")
    for ($i = 0; $i -lt $b64.Length; $i += 60000) {
      Write-Host $b64.Substring($i, [Math]::Min(60000, $b64.Length - $i))
    }
    Write-Host ("PNG_B64_" + $name.ToUpper() + "_END")
  }
  if ($darkSize.width -ne $lightSize.width -or $darkSize.height -ne $lightSize.height) {
    throw "the window changed size between the two shots ($($darkSize.width)x$($darkSize.height) vs $($lightSize.width)x$($lightSize.height))"
  }
  $script:captureSize = $lightSize
  $w = $lightSize.width
  $h = $lightSize.height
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
      # 角丸の外側は窓の外（＝背景が見える）でなければならない。
      # 窓が矩形のままだと、ここが背景色（マゼンタ）にならず、パネル色か黒になる。
      if ($p.name -eq "corner2" -and $script:backdropVisible -and -not (Is-Magenta $c)) {
        throw "$label`: the window still covers the rounded corner (corner2 is not the backdrop - the window shape is not rounded)"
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

  # 窓の実形状（角丸 region）が描画の弧と同じ半径・同じ位置かを数値で確かめる。
  $clientRect = New-Object RECT
  [void][Win32Visual]::GetClientRect($hwnd, [ref]$clientRect)
  $script:clientWidth = $clientRect.Right - $clientRect.Left
  $script:clientHeight = $clientRect.Bottom - $clientRect.Top
  $scale = [Win32Visual]::GetDpiForWindow($hwnd) / 96.0
  # theme::RADIUS_PANEL（14 論理px）を物理ピクセルへ。
  $expectRadius = [int][Math]::Round(14 * $scale)
  $checks["region"] = Measure-Region $hwnd $expectRadius
  $checks["region_expect_radius"] = $expectRadius
  $checks["dpi_scale"] = $scale
  $checks["backdrop_visible"] = $script:backdropVisible
  $checks["console_windows_before"] = $consoleBefore
  $checks["console_windows_after"] = $consoleAfter

  # 撮影の座標がずれていないかを確かめる（クライアント原点と画面の画素）。
  $wr = New-Object RECT
  [void][Win32Visual]::GetWindowRect($hwnd, [ref]$wr)
  $origin = New-Object POINT
  $origin.X = 0; $origin.Y = 0
  [void][Win32Visual]::ClientToScreen($hwnd, [ref]$origin)
  Write-Host ("RECT window={0},{1}-{2},{3} client_origin={4},{5} client={6}x{7}" -f `
    $wr.Left, $wr.Top, $wr.Right, $wr.Bottom, $origin.X, $origin.Y, $w, $h)
  $screen = New-Object System.Drawing.Bitmap 1200, 800
  $sg = [System.Drawing.Graphics]::FromImage($screen)
  try { $sg.CopyFromScreen(0, 0, 0, 0, (New-Object System.Drawing.Size 1200, 800)) } finally { $sg.Dispose() }
  foreach ($y in @(($origin.Y + $h - 3)..($origin.Y + $h + 2))) {
    $c = $screen.GetPixel($origin.X + 400, $y)
    Write-Host ("SCREEN x={0} y={1} rgb={2},{3},{4}" -f ($origin.X + 400), $y, $c.R, $c.G, $c.B)
  }
  $screen.Dispose()

  # パネルがクライアント全面を覆っているか（中央行/列の端から端まで非マゼンタ）。
  $panel = Measure-Panel (Join-Path $Out "dark.png") $w $h
  Write-Host ("PANEL dark left={0} right={1} top={2} bottom={3} ({4}x{5} vs {6}x{7})" -f `
    $panel.left, $panel.right, $panel.top, $panel.bottom, $panel.width, $panel.height, $w, $h)
  foreach ($y in @(($h - 5)..($h - 1))) {
    $c = Sample-Png (Join-Path $Out "dark.png") ([int]($w / 2)) $y
    Write-Host ("PIXEL dark x={0} y={1} rgb={2},{3},{4}" -f [int]($w / 2), $y, $c.R, $c.G, $c.B)
  }
  $checks["panel"] = $panel
  $checks["panel_fills_client"] = ($panel.width -eq $w -and $panel.height -eq $h)

  # 比較用: region を外した状態（v0.7.4 と同じ「矩形の窓＋透明な角」）も撮る。
  [Win32Visual]::SetWindowRgn($hwnd, [IntPtr]::Zero, $true) | Out-Null
  Start-Sleep -Milliseconds 700
  $null = Capture-Png (Join-Path $Out "before-shape-light.png") $hwnd
  $beforeCorner = Sample-Png (Join-Path $Out "before-shape-light.png") 2 2
  Write-Host ("SHAPE before(no region) corner2 rgb={0},{1},{2} backdrop={3}" -f $beforeCorner.R, $beforeCorner.G, $beforeCorner.B, (Is-Magenta $beforeCorner))
  # ダークでも同じ比較を撮る（テーマは最後に戻す）。
  Set-Theme 0
  $null = Wait-Theme (Join-Path $Out "before-shape-dark.png") "dark" $hwnd 15
  Start-Sleep -Milliseconds 400
  $null = Capture-Png (Join-Path $Out "before-shape-dark.png") $hwnd
  $beforePanel = Measure-Panel (Join-Path $Out "before-shape-light.png") $w $h
  Write-Host ("PANEL before-shape left={0} right={1} top={2} bottom={3} ({4}x{5})" -f `
    $beforePanel.left, $beforePanel.right, $beforePanel.top, $beforePanel.bottom, $beforePanel.width, $beforePanel.height)
  $checks["before_corner2"] = [ordered]@{ r = $beforeCorner.R; g = $beforeCorner.G; b = $beforeCorner.B; backdrop = (Is-Magenta $beforeCorner) }
  $checks["before_panel"] = $beforePanel
  # 比較用の 2 枚もログから取り出せるようにする。
  foreach ($name in @("before-shape-light", "before-shape-dark")) {
    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $Out "$name.png"))
    $b64 = [Convert]::ToBase64String($bytes)
    Write-Host ("PNG_B64_" + $name.ToUpper().Replace("-", "_") + "_BEGIN")
    for ($i = 0; $i -lt $b64.Length; $i += 60000) {
      Write-Host $b64.Substring($i, [Math]::Min(60000, $b64.Length - $i))
    }
    Write-Host ("PNG_B64_" + $name.ToUpper().Replace("-", "_") + "_END")
  }
  # 角丸 region を戻す（アプリ側は「設定済み」のままなので、ここで戻さないと以降が矩形になる）。
  $restore = [Win32Visual]::CreateRoundRectRgn(0, 0, $w + 1, $h + 1, $expectRadius * 2, $expectRadius * 2)
  if ($restore -eq [IntPtr]::Zero) { throw "cannot recreate the rounded region" }
  [Win32Visual]::SetWindowRgn($hwnd, $restore, $true) | Out-Null
  if (-not (Has-Region $hwnd)) { throw "the rounded region was not restored after the comparison shot" }

  # アプリ自身が測った窓とパネルの大きさ（app.err の起動ログ）。
  $appErr = Join-Path $Out "app.err"
  if (Test-Path $appErr) {
    Get-Content $appErr | Where-Object { $_ -match "baton: window:" } | ForEach-Object { Write-Host ("APP_LOG: " + $_) }
  }

  # 最大化では領域を外し、戻すと角丸に戻る（画面の端で欠けない）。
  [Win32Visual]::ShowWindow($hwnd, 3) | Out-Null   # SW_MAXIMIZE
  Start-Sleep -Milliseconds 1500
  $maximized = [Win32Visual]::IsZoomed($hwnd)
  $regionWhenMax = Has-Region $hwnd
  Write-Host ("MAXIMIZE zoomed={0} region={1}" -f $maximized, $regionWhenMax)
  $checks["maximize_zoomed"] = $maximized
  $checks["maximize_region"] = $regionWhenMax
  if ($maximized -and $regionWhenMax) {
    throw "the maximized window still has the rounded region (the screen edge would be clipped)"
  }
  [Win32Visual]::ShowWindow($hwnd, 9) | Out-Null    # SW_RESTORE
  Start-Sleep -Milliseconds 1500
  if ($maximized) {
    if ([Win32Visual]::IsZoomed($hwnd)) { throw "the window did not come back from maximize" }
    if (-not (Has-Region $hwnd)) { throw "the rounded region did not come back after restore" }
    $script:clientWidth = $w
    $script:clientHeight = $h
    $checks["restored_region"] = Measure-Region $hwnd $expectRadius
    Write-Host "MAXIMIZE restored with the rounded region"
  }

  if (-not $checks["panel_fills_client"]) {
    throw "the panel does not fill the client ($($panel.width)x$($panel.height) vs ${w}x${h})"
  }

  # メイン画面の「エラー帯なし / あり」をライト・ダークで撮る。
  # 帯は入力欄の下の 1 行（一覧がその分下がり、窓も伸びる）。出したあと帯が引いて窓が
  # 元の高さへ戻り、角丸の region も付いたままであることも見る。
  $errorText = "接続に失敗しました: the private key is invalid"
  foreach ($mode in @(@{ name = "dark"; value = 0 }, @{ name = "light"; value = 1 })) {
    $name = $mode.name
    Set-Theme $mode.value
    $null = Wait-Theme (Join-Path $Out "main-$name.png") $name $hwnd 20
    $plainClient = Wait-Stable $hwnd 5.0 40
    $plain = Capture-Png (Join-Path $Out "main-$name.png") $hwnd
    Emit-Png "main-$name"
    $reply = Send-Control "toast" $errorText
    Write-Host ("CONTROL toast -> {0}" -f $reply)
    Start-Sleep -Milliseconds 1200
    $withError = Capture-Png (Join-Path $Out "main-error-$name.png") $hwnd
    Emit-Png "main-error-$name"
    Write-Host ("ERROR_BANNER {0}: plain={1}x{2} with_error={3}x{4}" -f `
      $name, $plain.width, $plain.height, $withError.width, $withError.height)
    if ($withError.height -le $plain.height) {
      throw "$name`: the window did not grow for the error banner ($($plain.height) -> $($withError.height))"
    }
    # 伸びた窓でも下の角が丸い（region が新しい大きさに付き直っている）。
    $bottomCorner = Sample-Png (Join-Path $Out "main-error-$name.png") 2 ($withError.height - 3)
    Write-Host ("ERROR_BANNER {0}: bottom-left corner rgb={1},{2},{3} backdrop={4}" -f `
      $name, $bottomCorner.R, $bottomCorner.G, $bottomCorner.B, (Is-Magenta $bottomCorner))
    $checks["error_banner_$name"] = [ordered]@{
      plain_height = $plain.height
      with_error_height = $withError.height
      bottom_corner_backdrop = (Is-Magenta $bottomCorner)
    }
    if ($script:backdropVisible -and -not (Is-Magenta $bottomCorner)) {
      throw "$name`: the bottom corner of the grown window is not rounded"
    }
    # 帯が引いて、窓が元の高さへ戻るまで待つ。
    $settled = Wait-Stable $hwnd 5.0 40
    Write-Host ("ERROR_BANNER {0}: settled client height={1} (plain {2})" -f $name, $settled, $plainClient)
    if ($settled -ne $plainClient) {
      throw "$name`: the window did not return to its plain height after the banner went away ($settled vs $plainClient)"
    }
  }

  # 設定画面（Ctrl+, で開く）も撮る。行・スイッチ・フッターの文字の縦位置の証拠。
  # 送れない環境でも撮影全体は止めない（ログにだけ残す）。
  try {
    [Win32Visual]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Milliseconds 300
    [System.Windows.Forms.SendKeys]::SendWait("^,")
    Start-Sleep -Milliseconds 1000
    $settingsSize = Capture-Png (Join-Path $Out "settings.png") $hwnd
    Write-Host ("SETTINGS_SHOT={0}x{1}" -f $settingsSize.width, $settingsSize.height)
    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $Out "settings.png"))
    $b64 = [Convert]::ToBase64String($bytes)
    Write-Host "PNG_B64_SETTINGS_BEGIN"
    for ($i = 0; $i -lt $b64.Length; $i += 60000) {
      Write-Host $b64.Substring($i, [Math]::Min(60000, $b64.Length - $i))
    }
    Write-Host "PNG_B64_SETTINGS_END"
    # 一覧の下（スイッチ行・更新欄・host 情報）まで送って撮る。
    for ($i = 0; $i -lt 4; $i++) {
      [System.Windows.Forms.SendKeys]::SendWait("{PGDN}")
      Start-Sleep -Milliseconds 200
    }
    Start-Sleep -Milliseconds 600
    $bottomSize = Capture-Png (Join-Path $Out "settings-bottom.png") $hwnd
    Write-Host ("SETTINGS_BOTTOM_SHOT={0}x{1}" -f $bottomSize.width, $bottomSize.height)
    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $Out "settings-bottom.png"))
    $b64 = [Convert]::ToBase64String($bytes)
    Write-Host "PNG_B64_SETTINGS_BOTTOM_BEGIN"
    for ($i = 0; $i -lt $b64.Length; $i += 60000) {
      Write-Host $b64.Substring($i, [Math]::Min(60000, $b64.Length - $i))
    }
    Write-Host "PNG_B64_SETTINGS_BOTTOM_END"
    [System.Windows.Forms.SendKeys]::SendWait("{ESC}")
    Start-Sleep -Milliseconds 400
  } catch {
    Write-Host ("SETTINGS_SHOT_FAILED=" + $_.Exception.Message)
  }

  $checks["result"] = "PASS"
  $checks | ConvertTo-Json -Depth 6 | Set-Content -Path (Join-Path $Out "capture-result.json") -Encoding utf8
  Write-Host ("RESULT: PASS client={0}x{1} dark_luma={2} light_luma={3}" -f $w, $h, $checks["dark_center_luma"], $checks["light_center_luma"])
  Write-Host ("PANEL: {0}x{1} (client {2}x{3})" -f $panel.width, $panel.height, $w, $h)
  Write-Host ("SHOT_DARK=" + (Join-Path $Out "dark.png"))
  Write-Host ("SHOT_LIGHT=" + (Join-Path $Out "light.png"))
  # アプリの起動ログ（egui の raw.system_theme とレジストリの実測）を出す。
  $appErr = Join-Path $Out "app.err"
  if (Test-Path $appErr) {
    Get-Content $appErr | Where-Object { $_ -match "system theme" } | ForEach-Object { Write-Host ("APP_LOG: " + $_) }
  }
  exit 0
} catch {
  Write-Host ("RESULT: FAIL " + $_.Exception.Message)
  exit 1
} finally {
  if ($null -ne $appProc) {
    try { $appProc.Kill() } catch {}
  }
  try { Stop-Job $backdropJob -ErrorAction SilentlyContinue; Remove-Job $backdropJob -Force -ErrorAction SilentlyContinue } catch {}
  if ($hadValue) { Set-Theme $oldValue } else {
    Remove-ItemProperty -Path $registryPath -Name AppsUseLightTheme -ErrorAction SilentlyContinue
  }
}
