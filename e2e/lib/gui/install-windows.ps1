# Windows: setup.exe を /S で入れ、WebView2 に合う msedgedriver を用意する。
# 成功すると exe-path.txt と driver-path.txt を書く（呼び側が読む）。
param(
  [string]$PkgDir = "pkg"
)
$ErrorActionPreference = "Stop"

Get-ChildItem $PkgDir | ForEach-Object { Write-Host "pkg: $($_.Name)" }
$setup = Get-ChildItem $PkgDir -Filter "*setup.exe" | Select-Object -First 1
if ($null -eq $setup) { throw "setup.exe が無い" }
Write-Host "installing $($setup.Name)"
$process = Start-Process -FilePath $setup.FullName -ArgumentList "/S" -Wait -PassThru
Write-Host "installer exit: $($process.ExitCode)"

# v0.5.0 で Baton に改名（インストール先は LOCALAPPDATA\Baton）。旧名も見る。
$candidates = @(
  (Join-Path $env:LOCALAPPDATA "Baton\baton-desktop.exe"),
  (Join-Path $env:LOCALAPPDATA "Baton\Baton.exe"),
  (Join-Path $env:LOCALAPPDATA "Programs\Baton\baton-desktop.exe"),
  (Join-Path $env:ProgramFiles "Baton\baton-desktop.exe"),
  (Join-Path $env:LOCALAPPDATA "win-dev\win-dev-desktop.exe")
)
$exe = $null
foreach ($path in $candidates) {
  Write-Host "look: $path"
  if (Test-Path $path) { $exe = Get-Item $path; break }
}
if ($null -eq $exe) {
  foreach ($root in @("Baton", "win-dev")) {
    $dir = Join-Path $env:LOCALAPPDATA $root
    if (-not (Test-Path $dir)) { continue }
    Write-Host "fallback: recursive search under $dir"
    $exe = Get-ChildItem -Path $dir -Filter "*.exe" -Recurse -ErrorAction SilentlyContinue |
      Where-Object { $_.Name -notlike "*uninstall*" } | Select-Object -First 1
    if ($null -ne $exe) { break }
  }
}
if ($null -eq $exe) { throw "インストールされたデスクトップ exe が見つからない" }
Write-Host "app: $($exe.FullName)"

$key = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
$ver = (Get-ItemProperty $key -ErrorAction SilentlyContinue).pv
if ([string]::IsNullOrWhiteSpace($ver) -and (Test-Path "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")) {
  $ver = (Get-Item "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe").VersionInfo.ProductVersion
  Write-Host "WebView2: fell back to the Edge version"
}
Write-Host "WebView2 runtime: $ver"
if ([string]::IsNullOrWhiteSpace($ver)) { throw "WebView2 の版が取れない" }

$zip = Join-Path $env:RUNNER_TEMP "msedgedriver.zip"
$dir = Join-Path $env:RUNNER_TEMP "msedgedriver"
$url = "https://msedgedriver.microsoft.com/$ver/edgedriver_win64.zip"
try {
  Invoke-WebRequest -Uri $url -OutFile $zip -ErrorAction Stop
} catch {
  $major = ($ver -split '\\.')[0]
  $stable = (Invoke-WebRequest -Uri "https://msedgedriver.microsoft.com/LATEST_RELEASE_$major" -UseBasicParsing).Content.Trim()
  Write-Host "fallback msedgedriver: $stable"
  Invoke-WebRequest -Uri "https://msedgedriver.microsoft.com/$stable/edgedriver_win64.zip" -OutFile $zip
}
Expand-Archive -Path $zip -DestinationPath $dir -Force
$driver = Get-ChildItem $dir -Filter "msedgedriver.exe" -Recurse | Select-Object -First 1
if ($null -eq $driver) { throw "msedgedriver.exe が見つからない" }
Write-Host "driver: $($driver.FullName)"

$exe.FullName | Out-File -Encoding utf8 exe-path.txt
$driver.FullName | Out-File -Encoding utf8 driver-path.txt
