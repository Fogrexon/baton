param(
  [Parameter(Mandatory = $true)][string]$Action,
  [string]$Text = '',
  [string]$Key = 'enter',
  [int]$X = 0,
  [int]$Y = 0,
  [string]$Path = '',
  [string]$Title = 'win-dev'
)

# GUI スモーク用の Windows 側ヘルパー。1 ファイルで action を切り替える。
# 出力は 1 行のテキスト（呼び側の Node が解釈する）。

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WinDevW {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string name);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
}
"@

$hwnd = [WinDevW]::FindWindow($null, $Title)

switch ($Action) {
  'screenSize' {
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    Write-Output "$($bounds.Width) $($bounds.Height)"
  }
  'window' {
    if ($hwnd -eq [IntPtr]::Zero) { Write-Output 'none'; break }
    $rect = New-Object WinDevW+RECT
    [void][WinDevW]::GetWindowRect($hwnd, [ref]$rect)
    $visible = [int][WinDevW]::IsWindowVisible($hwnd)
    Write-Output "$($rect.Left) $($rect.Top) $($rect.Right - $rect.Left) $($rect.Bottom - $rect.Top) $visible"
  }
  'focus' {
    if ($hwnd -ne [IntPtr]::Zero) { [void][WinDevW]::SetForegroundWindow($hwnd) }
    Write-Output 'ok'
  }
  'hotkey' {
    # Alt+Space。グローバルホットキーなのでフォーカスは問わない。
    [System.Windows.Forms.SendKeys]::SendWait('% ')
    Write-Output 'ok'
  }
  'type' {
    [System.Windows.Forms.SendKeys]::SendWait($Text)
    Write-Output 'ok'
  }
  'key' {
    $sequence = switch ($Key) {
      'enter' { '{ENTER}' }
      'escape' { '{ESC}' }
      'tab' { '{TAB}' }
      'space' { ' ' }
      default { throw "unknown key: $Key" }
    }
    [System.Windows.Forms.SendKeys]::SendWait($sequence)
    Write-Output 'ok'
  }
  'click' {
    [void][WinDevW]::SetCursorPos($X, $Y)
    Start-Sleep -Milliseconds 60
    [WinDevW]::mouse_event(0x0002, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 40
    [WinDevW]::mouse_event(0x0004, 0, 0, 0, [IntPtr]::Zero)
    Write-Output 'ok'
  }
  'shot' {
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($bounds.X, $bounds.Y, 0, 0, $bitmap.Size)
    $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose()
    $bitmap.Dispose()
    Write-Output 'ok'
  }
  'alive' {
    $process = Get-Process -Name win-dev -ErrorAction SilentlyContinue
    if ($null -eq $process) { Write-Output 'no' } else { Write-Output 'yes' }
  }
  'kill' {
    Get-Process -Name win-dev -ErrorAction SilentlyContinue | Stop-Process -Force
    Write-Output 'ok'
  }
  default { throw "unknown action: $Action" }
}
