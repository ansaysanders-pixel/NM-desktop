param(
    [switch]$SkipCore,
    [switch]$CheckOnly
)
$ErrorActionPreference = 'Stop'
$macosDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent $macosDir

if ($CheckOnly) {
    & bash "$macosDir/Scripts/build-core.sh" --check
    python "$macosDir/Scripts/check-sources.py"
    exit $LASTEXITCODE
}

if (-not $SkipCore) {
    & bash "$macosDir/Scripts/build-core.sh"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

python "$macosDir/Scripts/check-sources.py"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host ''
Write-Host 'macOS 通用核心静态库已生成：' -ForegroundColor Green
Write-Host "  $macosDir/NemoDesktopMac/Vendor/NMCore/lib/libNMCore.a"
Write-Host "  $root/release/libNMCore-macos-universal.a"
Write-Host ''
Write-Host 'Swift 应用外壳与 .app 打包需要在 macOS（Xcode Command Line Tools）上执行：' -ForegroundColor Yellow
Write-Host '  cd macos; ./build.sh --skip-core'
Write-Host '此步骤会运行 swift build -c release、生成 release/Nemo desktop.app 并本地签名。'
