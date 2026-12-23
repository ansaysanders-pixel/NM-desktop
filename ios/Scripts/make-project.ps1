param(
    [string]$IosDir = (Split-Path -Parent $PSScriptRoot)
)
# Writes ios/NemoDesktop.xcodeproj/project.pbxproj from the files on disk: adding a source
# file means re-running this script, not editing the project by hand. Which target a file
# belongs to is decided in Roles-Of. Object identifiers derive from names, so re-running
# yields the same project, and the result is checked for dangling references.
$ErrorActionPreference = 'Stop'
$utf8 = New-Object System.Text.UTF8Encoding($false)
$sha = [System.Security.Cryptography.SHA256]::Create()

$appName = 'Nemo Desktop'
$extName = 'NemoBroadcast'
$appSource = (Resolve-Path (Join-Path $IosDir 'NemoDesktop')).Path.TrimEnd('\', '/')
$projectFile = Join-Path $IosDir 'NemoDesktop.xcodeproj/project.pbxproj'

function Id([string]$Key) {
    $hash = $sha.ComputeHash([Text.Encoding]::UTF8.GetBytes("nemo:$Key"))
    return ([BitConverter]::ToString($hash) -replace '-', '').Substring(0, 24)
}

function Q([string]$Value) { '"' + $Value + '"' }
function Ref([string]$TheId, [string]$Name) {
    if ($Name.Length -gt 0) { return "$TheId /* $Name */" }
    return $TheId
}
function Arr([string[]]$Items) { '( ' + ($Items -join ', ') + ' )' }
function Field([string]$Key, [string]$Value) { "`t`t$Key = $Value;" }
function Raw([string]$Value) { return [pscustomobject]@{ Raw = $Value } }

function File-Type([string]$Name) {
    if ($Name -like '*.swift') { return 'sourcecode.swift' }
    if ($Name -like '*.xcassets') { return 'folder.assetcatalog' }
    if ($Name -like '*.xcstrings') { return 'text.json.xcstrings' }
    if ($Name -like '*.plist') { return 'text.plist.xml' }
    if ($Name -like '*.entitlements') { return 'text.plist.entitlements' }
    if ($Name -like '*.xcframework') { return 'wrapper.xcframework' }
    if ($Name -like '*.otf') { return 'file.otf' }
    if ($Name -like '*.wav') { return 'audio.wav' }
    throw "No Xcode file type known for $Name"
}

# Which build phases of which target a file under NemoDesktop/ takes part in.
function Roles-Of([string]$Rel) {
    if ($Rel -like '*.swift') {
        $roles = @()
        if ($Rel -match '^(App|Core|Store|Viewer|Shared)/') { $roles += 'app-src' }
        # The extension shares the link protocol, the byte codecs and the UI text loader.
        if ($Rel -match '^(Broadcast|Shared)/' -or $Rel -in @('Core/L10n.swift', 'Core/Support.swift', 'Core/Generated/Strings+Generated.swift')) {
            $roles += 'ext-src'
        }
        return $roles
    }
    switch -Regex ($Rel) {
        '^Resources/(Assets\.xcassets|nmdesk_art\.otf|Audio/silence\.wav|InfoPlist\.xcstrings)$' { return @('app-res') }
        '^Resources/Localizable\.xcstrings$' { return @('app-res', 'ext-res') }
        '^Broadcast/InfoPlist\.xcstrings$' { return @('ext-res') }
        # Info.plist files and entitlements are named by build settings.
        default { return @() }
    }
}

# --- What is on disk -------------------------------------------------------------------------

$files = New-Object System.Collections.ArrayList
$pending = New-Object System.Collections.Queue
$pending.Enqueue($appSource)
while ($pending.Count -gt 0) {
    $dir = $pending.Dequeue()
    foreach ($item in (Get-ChildItem -LiteralPath $dir | Sort-Object Name)) {
        if ($item.PSIsContainer -and $item.Name -notlike '*.xcassets') {
            $pending.Enqueue($item.FullName)
            continue
        }
        $rel = $item.FullName.Substring($appSource.Length + 1).Replace('\', '/')
        $dirRel = ''
        if ($rel.Contains('/')) { $dirRel = $rel.Substring(0, $rel.LastIndexOf('/')) }
        [void]$files.Add([pscustomobject]@{
            Rel = $rel
            Name = $item.Name
            Dir = $dirRel
            Type = File-Type $item.Name
            Roles = Roles-Of $rel
            Id = Id "file:$rel"
        })
    }
}

# --- Groups ----------------------------------------------------------------------------------

$groupIds = @{}
$groups = New-Object System.Collections.ArrayList

function Add-Group([string]$Name, [string]$Path) {
    $id = Id "group:$Path"
    [void]$script:groups.Add([pscustomobject]@{ Id = $id; Name = $Name; Path = $Path; Children = (New-Object System.Collections.ArrayList) })
    return $id
}

function Group-For([string]$DirRel) {
    if ($DirRel -eq '') { return $script:rootGroupId }
    if ($script:groupIds.ContainsKey($DirRel)) { return $script:groupIds[$DirRel] }
    $parent = Group-For ([string][IO.Path]::GetDirectoryName($DirRel))
    $leaf = [IO.Path]::GetFileName($DirRel)
    $id = Add-Group $leaf $leaf
    [void]($script:groups | Where-Object { $_.Id -eq $parent }).Children.Add($id)
    $script:groupIds[$DirRel] = $id
    return $id
}

$rootGroupId = Add-Group 'NemoDesktop' 'NemoDesktop'
foreach ($file in $files) {
    $groupId = Group-For $file.Dir
    [void]($groups | Where-Object { $_.Id -eq $groupId }).Children.Add((Ref $file.Id $file.Name))
}

$projectId = Id 'project'
$mainGroupId = Id 'group:main'
$vendorGroupId = Id 'group:Vendor'
$productsGroupId = Id 'group:Products'
$xcframeworkId = Id 'file:Vendor/NMCore.xcframework'
$appProductId = Id 'product:app'
$extProductId = Id 'product:ext'
$appTargetId = Id 'target:app'
$extTargetId = Id 'target:ext'

# --- Build files -----------------------------------------------------------------------------

$buildFiles = New-Object System.Collections.ArrayList
foreach ($file in $files) {
    foreach ($role in $file.Roles) {
        $phase = switch -Regex ($role) { '-src$' { 'Sources' } '-res$' { 'Resources' } }
        [void]$buildFiles.Add([pscustomobject]@{
            Id = Id "build:${role}:$($file.Rel)"
            FileId = $file.Id
            FileName = $file.Name
            Name = "$($file.Name) in $phase"
            Role = $role
        })
    }
}
$xcframeworkBuildId = Id 'build:app-frameworks'

$extEmbedBuildId = Id 'build:app-embed'

# --- Settings --------------------------------------------------------------------------------

$common = [ordered]@{
    ALWAYS_SEARCH_USER_PATHS = $false
    CLANG_ENABLE_MODULES = $true
    CLANG_ENABLE_OBJC_ARC = $true
    CLANG_ENABLE_OBJC_WEAK = $true
    COPY_PHASE_STRIP = $false
    ENABLE_STRICT_OBJC_MSGSEND = $true
    ENABLE_USER_SCRIPT_SANDBOXING = $false
    GCC_NO_COMMON_BLOCKS = $true
    IPHONEOS_DEPLOYMENT_TARGET = (Raw '16.0')
    LOCALIZATION_PREFERS_STRING_CATALOGS = $true
    SDKROOT = 'iphoneos'
    SWIFT_STRICT_CONCURRENCY = 'minimal'
    SWIFT_TREAT_WARNINGS_AS_ERRORS = $false
    SWIFT_VERSION = (Raw '5.0')
    TARGETED_DEVICE_FAMILY = '1,2'
}
$debug = [ordered]@{
    DEBUG_INFORMATION_FORMAT = 'dwarf'
    ENABLE_TESTABILITY = $true
    GCC_DYNAMIC_NO_PIC = $false
    GCC_OPTIMIZATION_LEVEL = 0
    GCC_PREPROCESSOR_DEFINITIONS = @('DEBUG=1', '$(inherited)')
    ONLY_ACTIVE_ARCH = $true
    SWIFT_ACTIVE_COMPILATION_CONDITIONS = 'DEBUG'
    SWIFT_OPTIMIZATION_LEVEL = '-Onone'
}
$release = [ordered]@{
    DEBUG_INFORMATION_FORMAT = 'dwarf-with-dsym'
    ENABLE_NS_ASSERTIONS = $false
    SWIFT_COMPILATION_MODE = (Raw 'wholemodule')
    SWIFT_OPTIMIZATION_LEVEL = '-O'
    VALIDATE_PRODUCT = $true
}
$appSettings = [ordered]@{
    ASSETCATALOG_COMPILER_APPICON_NAME = 'AppIcon'
    CODE_SIGN_ENTITLEMENTS = 'NemoDesktop/NemoDesktop.entitlements'
    CODE_SIGN_STYLE = 'Automatic'
    CURRENT_PROJECT_VERSION = 3
    GENERATE_INFOPLIST_FILE = $false
    INFOPLIST_FILE = 'NemoDesktop/Info.plist'
    LD_RUNPATH_SEARCH_PATHS = @('$(inherited)', '@executable_path/Frameworks')
    MARKETING_VERSION = '1.1.1'
    # The core links Security and CoreFoundation directly; rustls-platform-verifier needs resolv.
    OTHER_LDFLAGS = @('$(inherited)', '-framework', 'Security', '-framework', 'CoreFoundation', '-lresolv')
    PRODUCT_BUNDLE_IDENTIFIER = 'com.nmdesktop.NemoDesktop'
    PRODUCT_NAME = '$(TARGET_NAME)'
    # Makes the `NMCore` module importable whether or not the xcframework's own module map is picked up.
    SWIFT_INCLUDE_PATHS = @('$(inherited)', '$(SRCROOT)/Vendor/NMCore/Headers')
}
$extSettings = [ordered]@{
    CODE_SIGN_ENTITLEMENTS = 'NemoDesktop/Broadcast/NemoBroadcast.entitlements'
    CODE_SIGN_STYLE = 'Automatic'
    CURRENT_PROJECT_VERSION = 3
    GENERATE_INFOPLIST_FILE = $false
    INFOPLIST_FILE = 'NemoDesktop/Broadcast/Info.plist'
    LD_RUNPATH_SEARCH_PATHS = @('$(inherited)', '@executable_path/Frameworks', '@executable_path/../../Frameworks')
    MARKETING_VERSION = '1.1.1'
    PRODUCT_BUNDLE_IDENTIFIER = 'com.nmdesktop.NemoBroadcast'
    PRODUCT_NAME = '$(TARGET_NAME)'
    SKIP_INSTALL = $true
}

function Setting-Lines($Settings) {
    $lines = @()
    foreach ($key in $Settings.Keys) {
        $value = $Settings[$key]
        if ($value -is [bool]) { $text = if ($value) { 'YES' } else { 'NO' } }
        elseif ($value -is [int]) { $text = [string]$value }
        elseif ($value -is [array]) { $text = '( ' + (($value | ForEach-Object { Q ([string]$_) }) -join ', ') + ' )' }
        elseif ($value -is [pscustomobject]) { $text = $value.Raw }
        else { $text = Q ([string]$value) }
        $lines += "`t`t`t`t$key = $text;"
    }
    return $lines
}

# --- Emitting --------------------------------------------------------------------------------

$objects = New-Object System.Collections.ArrayList
function Object([string]$TheId, [string]$Name, [string[]]$Body) {
    [void]$script:objects.Add("`t`t" + (Ref $TheId $Name) + ' = {')
    [void]$script:objects.Add("`t`tisa = " + $Body[0] + ';')
    foreach ($line in $Body[1..($Body.Length - 1)]) { [void]$script:objects.Add($line) }
    [void]$script:objects.Add("`t`t};")
    [void]$script:objects.Add('')
}

# PBXBuildFile
foreach ($build in $buildFiles) {
    Object $build.Id $build.Name @('PBXBuildFile', (Field 'fileRef' (Ref $build.FileId $build.FileName)))
}
Object $xcframeworkBuildId 'NMCore.xcframework in Frameworks' @('PBXBuildFile', (Field 'fileRef' (Ref $xcframeworkId 'NMCore.xcframework')))
Object $extEmbedBuildId 'NemoBroadcast.appex in Embed Foundation Extensions' @('PBXBuildFile',
    (Field 'fileRef' (Ref $extProductId 'NemoBroadcast.appex')), "`t`tsettings = {ATTRIBUTES = (RemoveHeadersOnCopy); };")

# PBXFileReference
foreach ($file in $files) {
    Object $file.Id $file.Name @('PBXFileReference', (Field 'lastKnownFileType' $file.Type), (Field 'path' (Q $file.Name)),
        (Field 'sourceTree' '"<group>"'))
}
Object $xcframeworkId 'NMCore.xcframework' @('PBXFileReference', (Field 'lastKnownFileType' 'wrapper.xcframework'),
    (Field 'name' 'NMCore.xcframework'), (Field 'path' 'NMCore.xcframework'), (Field 'sourceTree' '"<group>"'))
Object $appProductId "$appName.app" @('PBXFileReference', (Field 'explicitFileType' 'wrapper.application'),
    (Field 'includeInIndex' '0'), (Field 'path' (Q "$appName.app")), (Field 'sourceTree' 'BUILT_PRODUCTS_DIR'))
Object $extProductId "$extName.appex" @('PBXFileReference', (Field 'explicitFileType' 'wrapper.app-extension'),
    (Field 'includeInIndex' '0'), (Field 'path' (Q "$extName.appex")), (Field 'sourceTree' 'BUILT_PRODUCTS_DIR'))

# Build phases
$mask = '2147483647'
$phaseIds = @{
    'app-Sources' = Id 'phase:app:Sources'; 'app-Frameworks' = Id 'phase:app:Frameworks'
    'app-Resources' = Id 'phase:app:Resources'; 'app-Embed' = Id 'phase:app:Embed'
    'ext-Sources' = Id 'phase:ext:Sources'; 'ext-Frameworks' = Id 'phase:ext:Frameworks'; 'ext-Resources' = Id 'phase:ext:Resources'
}
function Build-Files([string]$Role) {
    $items = @()
    foreach ($build in $script:buildFiles) {
        if ($build.Role -eq $Role) { $items += Ref $build.Id $build.Name }
    }
    return $items
}
$empty = @()
Object $phaseIds['app-Sources'] 'Sources' (@('PBXSourcesBuildPhase', (Field 'buildActionMask' $mask),
    (Field 'files' (Arr (Build-Files 'app-src'))), (Field 'runOnlyForDeploymentPostprocessing' '0')))
Object $phaseIds['ext-Sources'] 'Sources' (@('PBXSourcesBuildPhase', (Field 'buildActionMask' $mask),
    (Field 'files' (Arr (Build-Files 'ext-src'))), (Field 'runOnlyForDeploymentPostprocessing' '0')))
Object $phaseIds['app-Frameworks'] 'Frameworks' (@('PBXFrameworksBuildPhase', (Field 'buildActionMask' $mask),
    (Field 'files' (Arr @((Ref $xcframeworkBuildId 'NMCore.xcframework in Frameworks')))), (Field 'runOnlyForDeploymentPostprocessing' '0')))
Object $phaseIds['ext-Frameworks'] 'Frameworks' (@('PBXFrameworksBuildPhase', (Field 'buildActionMask' $mask),
    (Field 'files' (Arr $empty)), (Field 'runOnlyForDeploymentPostprocessing' '0')))
Object $phaseIds['app-Resources'] 'Resources' (@('PBXResourcesBuildPhase', (Field 'buildActionMask' $mask),
    (Field 'files' (Arr (Build-Files 'app-res'))), (Field 'runOnlyForDeploymentPostprocessing' '0')))
Object $phaseIds['ext-Resources'] 'Resources' (@('PBXResourcesBuildPhase', (Field 'buildActionMask' $mask),
    (Field 'files' (Arr (Build-Files 'ext-res'))), (Field 'runOnlyForDeploymentPostprocessing' '0')))
Object $phaseIds['app-Embed'] 'Embed Foundation Extensions' (@('PBXCopyFilesBuildPhase', (Field 'buildActionMask' $mask),
    (Field 'dstPath' '""'), (Field 'dstSubfolderSpec' '13'),
    (Field 'files' (Arr @((Ref $extEmbedBuildId 'NemoBroadcast.appex in Embed Foundation Extensions')))),
    (Field 'name' (Q 'Embed Foundation Extensions')), (Field 'runOnlyForDeploymentPostprocessing' '0')))

# Groups
foreach ($group in $groups) {
    Object $group.Id $group.Name (@('PBXGroup', (Field 'children' (Arr @($group.Children))),
        (Field 'path' (Q $group.Path)), (Field 'sourceTree' '"<group>"')))
}
Object $mainGroupId 'main' (@('PBXGroup',
    (Field 'children' (Arr @((Ref $rootGroupId 'NemoDesktop'), (Ref $vendorGroupId 'Vendor'), (Ref $productsGroupId 'Products')))),
    (Field 'sourceTree' '"<group>"')))
Object $vendorGroupId 'Vendor' (@('PBXGroup', (Field 'children' (Arr @((Ref $xcframeworkId 'NMCore.xcframework')))),
    (Field 'path' 'Vendor'), (Field 'sourceTree' '"<group>"')))
Object $productsGroupId 'Products' (@('PBXGroup',
    (Field 'children' (Arr @((Ref $appProductId "$appName.app"), (Ref $extProductId "$extName.appex")))),
    (Field 'name' 'Products'), (Field 'sourceTree' '"<group>"')))

# Targets
$dependencyId = Id 'dependency:app-on-ext'
$proxyId = Id 'proxy:ext'
$projectConfigsId = Id 'configs:project'
$appConfigsId = Id 'configs:app'
$extConfigsId = Id 'configs:ext'
Object $appTargetId $appName (@('PBXNativeTarget',
    (Field 'buildConfigurationList' (Ref $appConfigsId $appName)),
    (Field 'buildPhases' (Arr @((Ref $phaseIds['app-Sources'] 'Sources'), (Ref $phaseIds['app-Frameworks'] 'Frameworks'),
        (Ref $phaseIds['app-Resources'] 'Resources'), (Ref $phaseIds['app-Embed'] 'Embed Foundation Extensions')))),
    (Field 'buildRules' (Arr $empty)),
    (Field 'dependencies' (Arr @((Ref $dependencyId $extName)))),
    (Field 'name' (Q $appName)), (Field 'productName' (Q $appName)),
    (Field 'productReference' (Ref $appProductId "$appName.app")),
    (Field 'productType' (Q 'com.apple.product-type.application'))))
Object $extTargetId $extName (@('PBXNativeTarget',
    (Field 'buildConfigurationList' (Ref $extConfigsId $extName)),
    (Field 'buildPhases' (Arr @((Ref $phaseIds['ext-Sources'] 'Sources'), (Ref $phaseIds['ext-Frameworks'] 'Frameworks'),
        (Ref $phaseIds['ext-Resources'] 'Resources')))),
    (Field 'buildRules' (Arr $empty)),
    (Field 'dependencies' (Arr $empty)),
    (Field 'name' (Q $extName)), (Field 'productName' (Q $extName)),
    (Field 'productReference' (Ref $extProductId "$extName.appex")),
    (Field 'productType' (Q 'com.apple.product-type.app-extension'))))

# Dependency
Object $dependencyId $extName @('PBXTargetDependency', (Field 'target' (Ref $extTargetId $extName)),
    (Field 'targetProxy' (Ref $proxyId 'PBXContainerItemProxy')))
Object $proxyId 'PBXContainerItemProxy' @('PBXContainerItemProxy', (Field 'containerPortal' (Ref $projectId 'Project object')),
    (Field 'proxyType' '1'), (Field 'remoteGlobalIDString' $extTargetId), (Field 'remoteInfo' (Q $extName)))

# Project
$regions = @('en', 'Base', 'zh-Hans', 'zh-Hant', 'ja', 'ko', 'de', 'fr', 'es', 'ru', 'pt-BR')
$regionRefs = @($regions | ForEach-Object { if ($_ -match '-') { Q $_ } else { $_ } })
$targetAttributes = @(
    "`t`t`tTargetAttributes = {",
    "`t`t`t`t$(Ref $appTargetId $appName) = { CreatedOnToolsVersion = 15.0; };",
    "`t`t`t`t$(Ref $extTargetId $extName) = { CreatedOnToolsVersion = 15.0; };",
    "`t`t`t};"
)
$projectBody = @('PBXProject', "`t`tattributes = {", "`t`t`tBuildIndependentTargetsInParallel = 1;",
    "`t`t`tLastUpgradeCheck = 1500;") + $targetAttributes + @("`t`t};",
    (Field 'buildConfigurationList' (Ref $projectConfigsId 'XCConfigurationList')),
    (Field 'compatibilityVersion' (Q 'Xcode 14.0')),
    (Field 'developmentRegion' 'en'),
    (Field 'hasScannedForEncodings' '0'),
    (Field 'knownRegions' (Arr $regionRefs)),
    (Field 'mainGroup' $mainGroupId),
    (Field 'productRefGroup' (Ref $productsGroupId 'Products')),
    (Field 'projectDirPath' '""'),
    (Field 'projectRoot' '""'),
    (Field 'targets' (Arr @((Ref $appTargetId $appName), (Ref $extTargetId $extName)))))
Object $projectId 'Project object' $projectBody

# Build configurations
function Add-Config([string]$Key, [string]$Name, $Base, $Extra) {
    $settings = [ordered]@{}
    foreach ($k in $Base.Keys) { $settings[$k] = $Base[$k] }
    foreach ($k in $Extra.Keys) { $settings[$k] = $Extra[$k] }
    $id = Id "config:$Key"
    $body = @('XCBuildConfiguration', "`t`tbuildSettings = {") + (Setting-Lines $settings) + @("`t`t};", (Field 'name' $Name))
    Object $id $Name $body
    return $id
}
$projectDebug = Add-Config 'project:Debug' 'Debug' $common $debug
$projectRelease = Add-Config 'project:Release' 'Release' $common $release
$appDebug = Add-Config 'app:Debug' 'Debug' $appSettings $debug
$appRelease = Add-Config 'app:Release' 'Release' $appSettings $release
$extDebug = Add-Config 'ext:Debug' 'Debug' $extSettings $debug
$extRelease = Add-Config 'ext:Release' 'Release' $extSettings $release

function Add-ConfigList([string]$TheId, [string]$Name, [string[]]$Configs) {
    Object $TheId $Name (@('XCConfigurationList', (Field 'buildConfigurations' (Arr $Configs)),
        (Field 'defaultConfigurationIsVisible' '0'), (Field 'defaultConfigurationName' (Q 'Release'))))
}
Add-ConfigList $projectConfigsId 'XCConfigurationList' @((Ref $projectDebug 'Debug'), (Ref $projectRelease 'Release'))
Add-ConfigList $appConfigsId $appName @((Ref $appDebug 'Debug'), (Ref $appRelease 'Release'))
Add-ConfigList $extConfigsId $extName @((Ref $extDebug 'Debug'), (Ref $extRelease 'Release'))

# --- Write -----------------------------------------------------------------------------------

$lines = @('// !$*UTF8*$!', '{', "`tarchiveVersion = 1;", "`tclasses = {};", "`tobjectVersion = 56;", "`tobjects = {")
foreach ($entry in $objects) { $lines += [string]$entry }
$rootLine = "`t" + (Ref 'rootObject' '') + ' = ' + (Ref $projectId 'Project object') + ';'
$lines += @("`t};", $rootLine, '}')
[IO.Directory]::CreateDirectory((Split-Path -Parent $projectFile)) | Out-Null
[IO.File]::WriteAllText($projectFile, (($lines -join "`n") + "`n"), $utf8)

# --- Check -----------------------------------------------------------------------------------

$text = [IO.File]::ReadAllText($projectFile, $utf8)
$defined = New-Object 'System.Collections.Generic.HashSet[string]'
foreach ($match in [regex]::Matches($text, "(?m)^\t\t([0-9A-F]{24}) /\*")) { [void]$defined.Add($match.Groups[1].Value) }
$used = New-Object 'System.Collections.Generic.HashSet[string]'
foreach ($match in [regex]::Matches($text, '\b([0-9A-F]{24})\b')) { [void]$used.Add($match.Groups[1].Value) }
$missing = @($used | Where-Object { -not $defined.Contains($_) })
if ($missing.Count -gt 0) { throw "project refers to undefined objects: $($missing -join ', ')" }
$onDisk = @($files | ForEach-Object { $_.Rel })
foreach ($rel in $onDisk) {
    if (-not (Test-Path -LiteralPath (Join-Path $appSource $rel))) { throw "generated project lists $rel, which is not on disk" }
}
Write-Output ("Wrote {0}: {1} objects, every reference resolves; app {2} sources / {3} resources, extension {4} sources / {5} resources" -f
    $projectFile, $defined.Count, @(Build-Files 'app-src').Count, @(Build-Files 'app-res').Count, @(Build-Files 'ext-src').Count, @(Build-Files 'ext-res').Count)
