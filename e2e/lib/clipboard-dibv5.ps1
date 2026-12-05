# PNG を CF_DIBV5 としてクリップボードに置く（Windows の Win+Shift+S と同じ形式）。
#
# Win+Shift+S の切り取りは CF_DIBV5 を置く。PowerShell の Clipboard.SetImage は
# CF_BITMAP になるので、DIBV5 を直接 SetClipboardData する。
#
#   powershell.exe -NoProfile -NonInteractive -STA -File clipboard-dibv5.ps1 -Path shot.png
#   → 成功なら "ok <width>x<height>" を出力
param(
  [Parameter(Mandatory = $true)][string]$Path
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

Add-Type -Namespace W -Name Native -MemberDefinition @'
  [DllImport("user32.dll", SetLastError = true)] public static extern bool OpenClipboard(IntPtr hWndNewOwner);
  [DllImport("user32.dll", SetLastError = true)] public static extern bool EmptyClipboard();
  [DllImport("user32.dll", SetLastError = true)] public static extern IntPtr SetClipboardData(uint uFormat, IntPtr hMem);
  [DllImport("user32.dll", SetLastError = true)] public static extern bool CloseClipboard();
  [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr GlobalAlloc(uint uFlags, UIntPtr dwBytes);
  [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr GlobalLock(IntPtr hMem);
  [DllImport("kernel32.dll", SetLastError = true)] public static extern bool GlobalUnlock(IntPtr hMem);
'@

$CF_DIBV5 = 17
$GMEM_MOVEABLE = 2

$src = [System.Drawing.Bitmap]::FromFile($Path)
$w = $src.Width
$h = $src.Height

# 32bpp ARGB に均す（透過は白背景に合成）。
$bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::White)
$g.DrawImage($src, 0, 0, $w, $h)
$g.Dispose()
$src.Dispose()

$rect = New-Object System.Drawing.Rectangle(0, 0, $w, $h)
$data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$stride = $data.Stride
$pixels = New-Object byte[] ($stride * $h)
[System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $pixels, 0, $pixels.Length)
$bmp.UnlockBits($data)
$bmp.Dispose()

# BITMAPV5HEADER (124 bytes) + 画素（DIB は下から上の行順）。
$headerSize = 124
$size = $headerSize + $stride * $h
$buf = New-Object byte[] $size
$u32 = { param($off, $value) [System.BitConverter]::GetBytes([uint32]$value).CopyTo($buf, $off) }
$u16 = { param($off, $value) [System.BitConverter]::GetBytes([uint16]$value).CopyTo($buf, $off) }
& $u32 0 124                  # bV5Size
& $u32 4 $w                   # bV5Width
& $u32 8 $h                   # bV5Height（正 = 下から上）
& $u16 12 1                   # bV5Planes
& $u16 14 32                  # bV5BitCount
& $u32 16 3                   # bV5Compression = BI_BITFIELDS
& $u32 20 ($stride * $h)      # bV5SizeImage
& $u32 40 16711680            # bV5RedMask
& $u32 44 65280               # bV5GreenMask
& $u32 48 255                 # bV5BlueMask
& $u32 52 4278190080          # bV5AlphaMask
& $u32 56 1934772034          # bV5CSType = 'sRGB'

for ($y = 0; $y -lt $h; $y++) {
  # 出力は下から上なので、元画像の最終行から詰める。
  $srcRow = ($h - 1 - $y) * $stride
  $dstRow = $headerSize + $y * $stride
  [System.Array]::Copy($pixels, $srcRow, $buf, $dstRow, $stride)
}

if (-not [W.Native]::OpenClipboard([IntPtr]::Zero)) { throw "OpenClipboard failed: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
try {
  if (-not [W.Native]::EmptyClipboard()) { throw "EmptyClipboard failed" }
  $hMem = [W.Native]::GlobalAlloc([uint32]$GMEM_MOVEABLE, [System.UIntPtr]::new([uint64]$size))
  if ($hMem -eq [IntPtr]::Zero) { throw "GlobalAlloc failed" }
  $ptr = [W.Native]::GlobalLock($hMem)
  if ($ptr -eq [IntPtr]::Zero) { throw "GlobalLock failed" }
  [System.Runtime.InteropServices.Marshal]::Copy($buf, 0, $ptr, $size)
  [void][W.Native]::GlobalUnlock($hMem)
  if ([W.Native]::SetClipboardData([uint32]$CF_DIBV5, $hMem) -eq [IntPtr]::Zero) { throw "SetClipboardData failed" }
} finally {
  [void][W.Native]::CloseClipboard()
}

# 置いた内容を Windows 自身にも読ませる（自作 DIBV5 が壊れていないかの自己点検）。
Add-Type -AssemblyName System.Windows.Forms
$check = [System.Windows.Forms.Clipboard]::GetImage()
if ($null -eq $check) {
  Write-Output "readback none"
} else {
  Write-Output "readback $($check.Width)x$($check.Height)"
}
Write-Output "ok ${w}x${h}"
