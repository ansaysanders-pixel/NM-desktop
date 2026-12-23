param(
    [switch]$Offline,
    [switch]$DebugBuild,
    [switch]$IncludeX86_64
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$javaDir = Get-ChildItem (Join-Path $root '.toolchains\java') -Directory | Select-Object -First 1
if (-not $javaDir) { throw 'JDK not found in .toolchains\java' }
$env:JAVA_HOME = $javaDir.FullName
$env:ANDROID_HOME = Join-Path $root '.toolchains\android'
$env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
$env:ANDROID_USER_HOME = Join-Path $root '.toolchains\android-user'
$env:GRADLE_USER_HOME = Join-Path $root '.toolchains\gradle-cache'
$env:CARGO_HOME = Join-Path $root '.cargo-local'
$env:CARGO_INCREMENTAL = '0'
$env:PATH = (Join-Path $env:USERPROFILE '.cargo\bin') + ';' + $env:PATH

$ndkBin = Join-Path $env:ANDROID_HOME 'ndk\27.2.12479018\toolchains\llvm\prebuilt\windows-x86_64\bin'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $ndkBin 'aarch64-linux-android26-clang.cmd'
$env:CC_aarch64_linux_android = $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER
$env:AR_aarch64_linux_android = Join-Path $ndkBin 'llvm-ar.exe'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS = '-C link-arg=-Wl,-z,max-page-size=16384'

$env:CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER = Join-Path $ndkBin 'x86_64-linux-android26-clang.cmd'
$env:CC_x86_64_linux_android = $env:CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER
$env:AR_x86_64_linux_android = Join-Path $ndkBin 'llvm-ar.exe'
$env:CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS = '-C link-arg=-Wl,-z,max-page-size=16384'

New-Item -ItemType Directory -Force -Path (Join-Path $root '.toolchains\tmp') | Out-Null
New-Item -ItemType Directory -Force -Path $env:ANDROID_USER_HOME | Out-Null
$env:TEMP = Join-Path $root '.toolchains\tmp'
$env:TMP = $env:TEMP

$targets = @(,@('aarch64-linux-android', 'arm64-v8a'))
if ($IncludeX86_64) {
    $targets += ,@('x86_64-linux-android', 'x86_64')
}
$abiList = ($targets | ForEach-Object { $_[1] }) -join ','
$profileDir = if ($DebugBuild) { 'debug' } else { 'release' }

$jniRoot = Join-Path $PSScriptRoot 'app\build\generated\nm\jniLibs'
if (Test-Path -LiteralPath $jniRoot) { Remove-Item -LiteralPath $jniRoot -Recurse -Force }

foreach ($entry in $targets) {
    $cargoArgs = @('build', '-j', '6', '--manifest-path', (Join-Path $root 'core-net\Cargo.toml'), '--lib', '--target', $entry[0])
    if (-not $DebugBuild) { $cargoArgs += '--release' }
    if ($Offline) { $cargoArgs += '--offline' }
    $savedPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & cargo @cargoArgs
    $cargoExit = $LASTEXITCODE
    $ErrorActionPreference = $savedPreference
    if ($cargoExit -ne 0) { throw "Android Rust build failed: $cargoExit" }
    $jni = Join-Path $jniRoot $entry[1]
    New-Item -ItemType Directory -Force -Path $jni | Out-Null
    Copy-Item -LiteralPath (Join-Path $root "core-net\target\$($entry[0])\$profileDir\libnm_core_net_probe.so") -Destination $jni -Force
    $savedPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & (Join-Path $ndkBin 'llvm-strip.exe') --strip-unneeded (Join-Path $jni 'libnm_core_net_probe.so')
    $stripExit = $LASTEXITCODE
    $ErrorActionPreference = $savedPreference
    if ($stripExit -ne 0) { throw "Android native symbol stripping failed: $stripExit" }
}

$keystore = Join-Path $env:ANDROID_USER_HOME 'nm-release.p12'
$storePass = 'nmdesktop2026'
$keyAlias = 'nmdesktop'
if (-not (Test-Path -LiteralPath $keystore)) {
    $keytool = Join-Path $env:JAVA_HOME 'bin\keytool.exe'
    $savedPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & $keytool -genkeypair -v -storetype PKCS12 -keystore $keystore -storepass $storePass -keypass $storePass `
        -alias $keyAlias -keyalg RSA -keysize 2048 -validity 10000 `
        -dname 'CN=NM Desktop, OU=Engineering, O=NMDesktop, L=Kunming, ST=YN, C=CN' | Out-Null
    $keytoolExit = $LASTEXITCODE
    $ErrorActionPreference = $savedPreference
    if ($keytoolExit -ne 0) { throw "Failed to create Android release signing keystore: $keytoolExit" }
}

$java = Join-Path $env:JAVA_HOME 'bin\java.exe'
$launcher = Join-Path $root '.toolchains\gradle\gradle-8.9\lib\gradle-launcher-8.9.jar'
$gradleTask = if ($DebugBuild) { 'assembleDebug' } else { 'assembleRelease' }
$outSubdir = if ($DebugBuild) { 'debug\app-debug.apk' } else { 'release\app-release.apk' }
$apk = Join-Path $PSScriptRoot "app\build\outputs\apk\$outSubdir"
if (Test-Path -LiteralPath $apk) { Remove-Item -LiteralPath $apk -Force }

$jvmArgs = @(
    '--add-opens=java.base/java.util=ALL-UNNAMED',
    '--add-opens=java.base/java.lang=ALL-UNNAMED',
    '--add-opens=java.base/java.lang.invoke=ALL-UNNAMED',
    '--add-opens=java.prefs/java.util.prefs=ALL-UNNAMED',
    '--add-exports=jdk.compiler/com.sun.tools.javac.api=ALL-UNNAMED',
    '--add-exports=jdk.compiler/com.sun.tools.javac.util=ALL-UNNAMED',
    '--add-opens=java.base/java.nio.charset=ALL-UNNAMED',
    '--add-opens=java.base/java.net=ALL-UNNAMED',
    '--add-opens=java.base/java.util.concurrent.atomic=ALL-UNNAMED',
    '-Xmx2048m',
    '-Dfile.encoding=UTF-8',
    '-Duser.country=CN',
    '-Duser.language=zh',
    '-Duser.variant=',
    '-Dorg.gradle.internal.instrumentation.agent=false',
    '-Dorg.gradle.jvmargs=-Xmx2048m -Dfile.encoding=UTF-8',
    '-cp', $launcher,
    'org.gradle.launcher.GradleMain',
    '-p', $PSScriptRoot,
    '--no-daemon',
    '--max-workers', '2',
    '--console', 'plain',
    '-Pkotlin.compiler.execution.strategy=in-process',
    "-PnmAbis=$abiList",
    "-PnmReleaseStore=$keystore",
    "-PnmReleasePass=$storePass",
    "-PnmReleaseAlias=$keyAlias",
    $gradleTask
)
if ($Offline) { $jvmArgs += '--offline' }
$savedPreference = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
$gradleLog = Join-Path $PSScriptRoot 'gradle-build.log'
if (Test-Path -LiteralPath $gradleLog) { Remove-Item -LiteralPath $gradleLog -Force }
& $java @jvmArgs 2>&1 | ForEach-Object { $text = $_.ToString(); Add-Content -LiteralPath $gradleLog -Value $text -Encoding UTF8; Write-Host $text }
$gradleExit = $LASTEXITCODE
$ErrorActionPreference = $savedPreference
if ($gradleExit -ne 0) { throw "Android build failed: $gradleExit (see android/gradle-build.log)" }
if (-not (Test-Path -LiteralPath $apk)) { throw "Expected APK output not found at $apk" }

$releaseDir = Join-Path $root 'release'
New-Item -ItemType Directory -Force -Path $releaseDir | Out-Null
$releaseApk = Join-Path $releaseDir 'NM-Desktop-Android-arm64-release.apk'
if (-not $DebugBuild) {
    Copy-Item -LiteralPath $apk -Destination $releaseApk -Force
    Write-Host "Built $releaseApk"
} else {
    Write-Host "Built $apk"
}
