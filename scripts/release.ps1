<#
.SYNOPSIS
    Build the portable (green) distribution package for VideoIndex.

.DESCRIPTION
    Runs three steps:
      1. tauri build with --no-bundle  -> src-tauri\target\release\video-index.exe
      2. assemble dist-portable\VideoIndex (exe + tools\ffmpeg.exe + tools\ffprobe.exe)
      3. compress into dist-portable\VideoIndex-<version>.zip

    The existing data\ folder inside dist-portable\VideoIndex is preserved, so you
    can keep testing against your own library. The zip is built from a clean
    staging directory and never contains data\.

.PARAMETER Version
    Override the version string. Defaults to the value in src-tauri\tauri.conf.json.

.PARAMETER SkipBuild
    Skip the cargo/tauri build step and reuse the existing release exe.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\release.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -SkipBuild
#>
param(
    [string]$Version = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# ffmpeg is not committed (too large), must be built locally first
$ffmpeg = Join-Path $root 'tools\ffmpeg.exe'
$ffprobe = Join-Path $root 'tools\ffprobe.exe'
foreach ($tool in @($ffmpeg, $ffprobe)) {
    if (-not (Test-Path $tool)) {
        Write-Host "ERROR: missing $tool" -ForegroundColor Red
        Write-Host "Build it first: run 'bash tools/build-ffmpeg.sh' inside an MSYS2 MINGW64 shell"
        exit 1
    }
}

if (-not $Version) {
    # 必须显式指定 UTF8：Windows PowerShell 5.1 默认按 ANSI 读取，
    # tauri.conf.json 里的中文窗口标题会被错误解码，进而让 ConvertFrom-Json 解析失败
    $confPath = Join-Path $root 'src-tauri\tauri.conf.json'
    $conf = Get-Content $confPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $Version = $conf.version
}
Write-Host "Version: $Version" -ForegroundColor Cyan

# --- step 1: build -----------------------------------------------------------
$exe = Join-Path $root 'src-tauri\target\release\video-index.exe'
if ($SkipBuild) {
    Write-Host "Skipping build, reusing existing exe" -ForegroundColor Yellow
    if (-not (Test-Path $exe)) {
        Write-Host "ERROR: $exe not found, cannot skip build" -ForegroundColor Red
        exit 1
    }
} else {
    Write-Host "Building (this takes a few minutes)..." -ForegroundColor Cyan
    & npm.cmd run tauri build -- --no-bundle
    if ($LASTEXITCODE -ne 0) {
        Write-Host "Build failed with exit code $LASTEXITCODE" -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

# --- step 2: assemble --------------------------------------------------------
$running = Get-Process VideoIndex -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "ERROR: VideoIndex.exe is running (PID $($running[0].Id)). Close it and retry." -ForegroundColor Red
    exit 1
}

$dist = Join-Path $root 'dist-portable'
$pkg = Join-Path $dist 'VideoIndex'
$toolsDir = Join-Path $pkg 'tools'

# 只重建 exe 与 tools，保留 data\（用户的库和设置不该被构建脚本清掉）
New-Item -ItemType Directory -Force -Path $pkg | Out-Null
if (Test-Path $toolsDir) { [System.IO.Directory]::Delete($toolsDir, $true) }
New-Item -ItemType Directory -Force -Path $toolsDir | Out-Null

Copy-Item $exe (Join-Path $pkg 'VideoIndex.exe') -Force
Copy-Item $ffmpeg (Join-Path $toolsDir 'ffmpeg.exe') -Force
Copy-Item $ffprobe (Join-Path $toolsDir 'ffprobe.exe') -Force

Write-Host ""
Write-Host "Assembled for local run:" -ForegroundColor Cyan
Get-ChildItem $pkg -File | ForEach-Object {
    Write-Host ("  {0,8:N1} MB  {1}" -f ($_.Length / 1MB), $_.Name)
}
Write-Host ("  {0,8:N1} MB  tools\  (2 files)" -f ((Get-ChildItem $toolsDir | Measure-Object Length -Sum).Sum / 1MB))
if (Test-Path (Join-Path $pkg 'data')) {
    Write-Host "  data\ preserved (not included in the zip)" -ForegroundColor DarkGray
}

# --- step 3: zip from a clean staging dir ------------------------------------
$stage = Join-Path $env:TEMP "videoindex-stage-$Version"
if (Test-Path $stage) { [System.IO.Directory]::Delete($stage, $true) }
New-Item -ItemType Directory -Force -Path (Join-Path $stage 'VideoIndex\tools') | Out-Null

Copy-Item (Join-Path $pkg 'VideoIndex.exe') (Join-Path $stage 'VideoIndex\VideoIndex.exe') -Force
Copy-Item (Join-Path $toolsDir 'ffmpeg.exe') (Join-Path $stage 'VideoIndex\tools\ffmpeg.exe') -Force
Copy-Item (Join-Path $toolsDir 'ffprobe.exe') (Join-Path $stage 'VideoIndex\tools\ffprobe.exe') -Force

$zip = Join-Path $dist "VideoIndex-$Version.zip"
if (Test-Path $zip) { [System.IO.File]::Delete($zip) }
Compress-Archive -Path (Join-Path $stage 'VideoIndex') -DestinationPath $zip -CompressionLevel Optimal
[System.IO.Directory]::Delete($stage, $true)

Write-Host ""
Write-Host ("Done: {0}  ({1:N1} MB)" -f $zip, ((Get-Item $zip).Length / 1MB)) -ForegroundColor Green
Write-Host ""
Write-Host "Publish it with:"
Write-Host "  gh release create v$Version `"$zip`" --title `"VideoIndex v$Version`" --notes `"release notes here`""
