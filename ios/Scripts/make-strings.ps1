param(
    [string]$StringsDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'Strings'),
    [string]$ResourcesDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'NemoDesktop/Resources'),
    [string]$CoreDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'NemoDesktop/Core'),
    [string]$BroadcastDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'NemoDesktop/Broadcast')
)
# Turns the translation tables in ios/Strings/*.tsv into Xcode String Catalogs and a typed Swift API.
#
# Table format (tab separated, UTF-8): key, arguments, then one column per language in the order of the
# header. A key "a.b" becomes the Swift property "aB" on `Strings`; arguments are "name:Type" pairs
# (String -> %@, Int -> %ld, Double -> %.1f) formatted with String(format:).
$ErrorActionPreference = 'Stop'
$utf8 = New-Object System.Text.UTF8Encoding($false)
$languages = @('zh-Hans', 'zh-Hant', 'en', 'ja', 'ko', 'de', 'fr', 'es', 'ru', 'pt-BR')
$specifierPattern = New-Object System.Text.RegularExpressions.Regex('%(?:(\d+)\$)?(ld|d|@|\.1f)')

function Read-Table([string]$Path) {
    $rows = New-Object System.Collections.ArrayList
    $header = $null
    $lineNumber = 0
    foreach ($line in [IO.File]::ReadAllLines($Path, $utf8)) {
        $lineNumber++
        if ($line.Trim().Length -eq 0 -or $line.StartsWith('#')) { continue }
        $cells = $line.Split([char]9)
        if (-not $header) {
            if ((($cells | Select-Object -Skip 2) -join ',') -ne ($languages -join ',')) { throw "$Path : header must list $($languages -join ', ') after 'key' and 'args'" }
            $header = $cells
            continue
        }
        if ($cells.Length -ne 2 + $languages.Length) { throw "$Path :$lineNumber has $($cells.Length) columns, expected $(2 + $languages.Length)" }
        [void]$rows.Add([pscustomobject]@{ Key = $cells[0].Trim(); Args = $cells[1].Trim(); Values = @($cells | Select-Object -Skip 2); Line = $lineNumber; File = [IO.Path]::GetFileName($Path) })
    }
    if (-not $header) { throw "$Path has no header" }
    return $rows
}

function Property-Name([string]$Key) {
    $parts = $Key.Split('.')
    $name = $parts[0]
    for ($i = 1; $i -lt $parts.Length; $i++) { $name += ([char]::ToUpperInvariant($parts[$i][0])) + $parts[$i].Substring(1) }
    return $name
}

function Argument-Types([string]$Spec) {
    if (-not $Spec) { return ,@() }
    return ,@($Spec.Split(' ', [StringSplitOptions]::RemoveEmptyEntries) | ForEach-Object { ($_ -split ':')[1] })
}

# Resolves a format string into one type per argument, following positional specifiers when present.
function Specifier-Types([string]$Text, [string]$Where) {
    $positional = @{}
    $sequential = New-Object System.Collections.ArrayList
    foreach ($match in $specifierPattern.Matches($Text)) {
        $type = switch ($match.Groups[2].Value) { '@' { 'String' } '.1f' { 'Double' } default { 'Int' } }
        if ($match.Groups[1].Value) { $positional[[int]$match.Groups[1].Value] = $type } else { [void]$sequential.Add($type) }
    }
    if ($positional.Count -and $sequential.Count) { throw "$Where mixes positional and sequential format specifiers" }
    if ($sequential.Count) { return ,$sequential.ToArray() }
    if (-not $positional.Count) { return ,@() }
    $ordered = for ($i = 1; $i -le $positional.Count; $i++) { if (-not $positional.ContainsKey($i)) { throw "$Where skips a positional format specifier" }; $positional[$i] }
    return ,$ordered
}

function Json-String([string]$Text) {
    $builder = New-Object System.Text.StringBuilder
    [void]$builder.Append('"')
    foreach ($ch in $Text.ToCharArray()) {
        switch ([int]$ch) {
            0x22 { [void]$builder.Append('\"') }
            0x5C { [void]$builder.Append('\\') }
            0x0A { [void]$builder.Append('\n') }
            0x09 { [void]$builder.Append('\t') }
            default { if ([int]$ch -lt 0x20) { [void]$builder.Append(('\u{0:x4}' -f [int]$ch)) } else { [void]$builder.Append($ch) } }
        }
    }
    [void]$builder.Append('"')
    return $builder.ToString()
}

function Swift-String([string]$Text) {
    $builder = New-Object System.Text.StringBuilder
    [void]$builder.Append('"')
    foreach ($ch in $Text.ToCharArray()) {
        switch ([int]$ch) {
            0x22 { [void]$builder.Append('\"') }
            0x5C { [void]$builder.Append('\\') }
            0x0A { [void]$builder.Append('\n') }
            default { [void]$builder.Append($ch) }
        }
    }
    [void]$builder.Append('"')
    return $builder.ToString()
}

# Validates every row and returns the plain (unescaped) text with \n restored.
function Resolve-Rows($Rows, [string]$Source, [bool]$SwiftProperties = $true) {
    $properties = @{}
    $resolved = New-Object System.Collections.ArrayList
    foreach ($row in $Rows) {
        $property = ''
        if ($SwiftProperties) {
            if ($row.Key -notmatch '^[a-z][A-Za-z0-9]*(\.[A-Za-z0-9]+)+$') { throw "$Source :$($row.Line) has an invalid key '$($row.Key)'" }
            $property = Property-Name $row.Key
            if ($properties.ContainsKey($property)) { throw "$Source :$($row.Line) key '$($row.Key)' maps to the Swift property '$property', which is already used by '$($properties[$property])'" }
            $properties[$property] = $row.Key
        }
        $types = Argument-Types $row.Args
        if ($types | Where-Object { $_ -notin @('String', 'Int', 'Double') }) { throw "$Source :$($row.Line) has an unsupported argument type" }
        $texts = @()
        for ($i = 0; $i -lt $languages.Length; $i++) {
            $text = $row.Values[$i]
            if (-not $text.Trim()) { throw "$Source :$($row.Line) is missing the '$($languages[$i])' text for '$($row.Key)'" }
            $found = (Specifier-Types $text "$Source :$($row.Line) [$($languages[$i])]") -join ','
            if ($found -ne ($types -join ',')) { throw "$Source :$($row.Line) [$($languages[$i])] formats ($found) but the arguments are ($($types -join ','))" }
            $texts += $text.Replace('\n', "`n").Replace('\t', "`t")
        }
        [void]$resolved.Add([pscustomobject]@{ Key = $row.Key; Property = $property; Args = $row.Args; Types = $types; Texts = $texts })
    }
    return ,$resolved.ToArray()
}

function Write-Catalog([string]$Path, $Rows) {
    $builder = New-Object System.Text.StringBuilder
    [void]$builder.AppendLine("{")
    [void]$builder.AppendLine('  "sourceLanguage" : "zh-Hans",')
    [void]$builder.AppendLine('  "strings" : {')
    for ($r = 0; $r -lt $Rows.Length; $r++) {
        $row = $Rows[$r]
        [void]$builder.AppendLine("    $(Json-String $row.Key) : {")
        [void]$builder.AppendLine('      "extractionState" : "manual",')
        [void]$builder.AppendLine('      "localizations" : {')
        for ($i = 0; $i -lt $languages.Length; $i++) {
            $comma = if ($i -lt $languages.Length - 1) { ',' } else { '' }
            [void]$builder.AppendLine("        $(Json-String $languages[$i]) : {`n          `"stringUnit`" : {`n            `"state`" : `"translated`",`n            `"value`" : $(Json-String $row.Texts[$i])`n          }`n        }$comma")
        }
        [void]$builder.AppendLine('      }')
        [void]$builder.AppendLine("    }$(if ($r -lt $Rows.Length - 1) { ',' } else { '' })")
    }
    [void]$builder.AppendLine('  },')
    [void]$builder.AppendLine('  "version" : "1.0"')
    [void]$builder.AppendLine('}')
    Write-Utf8 $Path $builder.ToString()
    Write-Host "Wrote $Path ($($Rows.Length) strings x $($languages.Length) languages)"
}

function Write-Utf8([string]$Path, [string]$Text) {
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
    [IO.File]::WriteAllText($Path, $Text.Replace("`r`n", "`n"), $utf8)
}

function Write-Swift([string]$Path, $Rows) {
    $builder = New-Object System.Text.StringBuilder
    [void]$builder.AppendLine('// Generated by ios/Scripts/make-strings.ps1 from ios/Strings/*.tsv. Do not edit by hand.')
    [void]$builder.AppendLine('import Foundation')
    [void]$builder.AppendLine()
    [void]$builder.AppendLine('/// UI text of one language. Every key resolves to a typed property so a missing or misspalled key is a compile error.')
    [void]$builder.AppendLine('struct Strings {')
    [void]$builder.AppendLine('    /// BCP 47 code the text was loaded for, e.g. "zh-Hant".')
    [void]$builder.AppendLine('    let code: String')
    [void]$builder.AppendLine('    private let table: [String: String]')
    [void]$builder.AppendLine()
    [void]$builder.AppendLine('    init(code: String, table: [String: String]) {')
    [void]$builder.AppendLine('        self.code = code')
    [void]$builder.AppendLine('        self.table = table')
    [void]$builder.AppendLine('    }')
    [void]$builder.AppendLine()
    [void]$builder.AppendLine('    func tr(_ key: String) -> String { table[key] ?? key }')
    foreach ($row in $Rows) {
        $source = $row.Texts[0].Replace("`n", '\n')
        [void]$builder.AppendLine()
        [void]$builder.AppendLine("    /// $(Swift-String $source)")
        if ($row.Types.Length -eq 0) {
            [void]$builder.AppendLine("    var $($row.Property): String { tr($(Swift-String $row.Key)) }")
        } else {
            $names = @($row.Args.Split(' ', [StringSplitOptions]::RemoveEmptyEntries) | ForEach-Object { ($_ -split ':')[0] })
            $params = for ($i = 0; $i -lt $names.Length; $i++) { "_ $($names[$i]): $($row.Types[$i])" }
            [void]$builder.AppendLine("    var $($row.Property): ($($params -join ', ')) -> String {")
            [void]$builder.AppendLine("        { $($names -join ', ') in String(format: self.tr($(Swift-String $row.Key)), $($names -join ', ')) }")
            [void]$builder.AppendLine('    }')
        }
    }
    [void]$builder.AppendLine('}')
    Write-Utf8 $Path $builder.ToString()
    Write-Host "Wrote $Path ($($Rows.Length) properties)"
}

$uiRows = New-Object System.Collections.ArrayList
foreach ($file in Get-ChildItem -LiteralPath $StringsDir -Filter '*.tsv' | Where-Object { $_.Name -notlike 'InfoPlist-*' } | Sort-Object Name) {
    foreach ($row in Read-Table $file.FullName) { [void]$uiRows.Add($row) }
}
$keys = @{}
foreach ($row in $uiRows) { if ($keys.ContainsKey($row.Key)) { throw "Duplicate key '$($row.Key)' in $($row.File) :$($row.Line) and $($keys[$row.Key])" }; $keys[$row.Key] = "$($row.File) :$($row.Line)" }
$ui = Resolve-Rows $uiRows.ToArray() 'Strings'
Write-Catalog (Join-Path $ResourcesDir 'Localizable.xcstrings') $ui
$generatedDir = Join-Path $CoreDir 'Generated'
New-Item -ItemType Directory -Force -Path $generatedDir | Out-Null
Write-Swift (Join-Path $generatedDir 'Strings+Generated.swift') $ui

foreach ($target in @(@{ Name = 'InfoPlist-app.tsv'; Out = (Join-Path $ResourcesDir 'InfoPlist.xcstrings') }, @{ Name = 'InfoPlist-broadcast.tsv'; Out = (Join-Path $BroadcastDir 'InfoPlist.xcstrings') })) {
    $path = Join-Path $StringsDir $target.Name
    $rows = Resolve-Rows (Read-Table $path) $target.Name $false
    foreach ($row in $rows) { if ($row.Args) { throw "$($target.Name): Info.plist values take no arguments" } }
    Write-Catalog $target.Out $rows
}
