param([switch]$Offline, [string]$OutputDirectory, [switch]$SkipRust)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$output = if ($OutputDirectory) { [IO.Path]::GetFullPath($OutputDirectory) } else { Join-Path $root 'release' }
$fxDir = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$wpfDir = Join-Path $fxDir 'WPF'
$compiler = Join-Path $fxDir 'csc.exe'
$helper = Join-Path $root 'core-net\target\release\session.exe'
$artFont = Join-Path $PSScriptRoot 'nmdesk_art.otf'
if (-not (Test-Path -LiteralPath $compiler)) { throw '.NET Framework C# compiler not found.' }
if (-not (Test-Path -LiteralPath $artFont)) { throw 'Artistic font resource windows\nmdesk_art.otf not found.' }
$env:PATH = (Join-Path $env:USERPROFILE '.cargo\bin') + ';' + $env:PATH
if (Test-Path -LiteralPath (Join-Path $root '.cargo-local')) { $env:CARGO_HOME = Join-Path $root '.cargo-local' }
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
$offlineArg = if ($Offline) { '--offline' } else { '' }
if (-not $SkipRust) {
    $vcvars = 'C:\BuildTools\VC\Auxiliary\Build\vcvars64.bat'
    if (-not (Test-Path -LiteralPath $vcvars)) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        if (Test-Path -LiteralPath $vswhere) {
            $install = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
            if ($install) { $candidate = Join-Path $install 'VC\Auxiliary\Build\vcvars64.bat'; if (Test-Path -LiteralPath $candidate) { $vcvars = $candidate } }
        }
    }
    if (-not (Test-Path -LiteralPath $vcvars)) { throw 'Visual Studio C++ build tools (vcvars64.bat) not found.' }
    Push-Location $root
    try {
        & cmd.exe /c "call `"$vcvars`" >nul && cargo build --release -j 6 $offlineArg --manifest-path core-net\Cargo.toml --bin session"
        if ($LASTEXITCODE -ne 0) { throw "Rust session build failed: $LASTEXITCODE" }
    } finally { Pop-Location }
}
if (-not (Test-Path -LiteralPath $helper)) { throw 'Rust session binary not found.' }
New-Item -ItemType Directory -Force -Path $output | Out-Null
& $compiler /nologo /target:winexe /platform:anycpu /optimize+ /codepage:65001 `
    "/out:$output\NM-Desktop.exe" `
    "/resource:$helper,Nm.Session" `
    "/resource:$artFont,Nm.ArtFont" `
    "/resource:$PSScriptRoot\NMdesk.ico,Nm.Icon" `
    "/win32icon:$PSScriptRoot\NMdesk.ico" `
    "/reference:$wpfDir\PresentationFramework.dll" `
    "/reference:$wpfDir\PresentationCore.dll" `
    "/reference:$wpfDir\WindowsBase.dll" `
    "/reference:$fxDir\System.Xaml.dll" `
    /reference:System.Windows.Forms.dll `
    /reference:System.Drawing.dll `
    /reference:System.Security.dll `
    (Join-Path $PSScriptRoot 'Program.cs') `
    (Join-Path $PSScriptRoot 'Features.cs') `
    (Join-Path $PSScriptRoot 'DeviceId.cs') `
    (Join-Path $PSScriptRoot 'RecentConnections.cs')
if ($LASTEXITCODE -ne 0) { throw "Compilation failed: $LASTEXITCODE" }
Write-Host "Built $output\NM-Desktop.exe"
