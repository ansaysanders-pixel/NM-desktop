param(
    [string]$IosDir = (Split-Path -Parent $PSScriptRoot)
)
# Static checks for the Swift sources, for machines without a Swift toolchain: bracket
# balance per file (outside strings and comments) and, for the project's own types,
# every `Type.member` and `variable.member` reference against what the type declares.
# A compiler catches more; this catches typos and most wrong member names.
$ErrorActionPreference = 'Stop'
$source = Join-Path $IosDir 'NemoDesktop'
$files = @(Get-ChildItem -LiteralPath $source -Recurse -Filter *.swift | Where-Object { $_.FullName -notmatch '\.xcassets' } | Sort-Object FullName)
$problems = New-Object System.Collections.ArrayList

# --- Strip strings and comments, keeping line numbers and all other characters ----------

function Strip([string]$Text) {
    $out = New-Object System.Text.StringBuilder ($Text.Length)
    $modes = New-Object System.Collections.Stack
    $modes.Push('code')
    # Paren depth of each open string interpolation, so its closing ')' returns to the string.
    $interp = New-Object System.Collections.Stack
    $i = 0
    $blockDepth = 0
    $lineComment = $false
    while ($i -lt $Text.Length) {
        $c = $Text[$i]
        $next = if ($i + 1 -lt $Text.Length) { $Text[$i + 1] } else { [char]0 }
        $third = if ($i + 2 -lt $Text.Length) { $Text[$i + 2] } else { [char]0 }
        if ($c -eq "`n") {
            [void]$out.Append($c)
            $lineComment = $false
            $i++
            continue
        }
        if ($lineComment) { $i++; continue }
        if ($blockDepth -gt 0) {
            if ($c -eq '/' -and $next -eq '*') { $blockDepth++; $i += 2; continue }
            if ($c -eq '*' -and $next -eq '/') { $blockDepth--; $i += 2; continue }
            $i++
            continue
        }
        $mode = $modes.Peek()
        if ($mode -eq 'string' -or $mode -eq 'string3') {
            if ($c -eq '\') {
                if ($next -eq '(') { $modes.Push('interp'); $interp.Push(1); [void]$out.Append('('); $i += 2; continue }
                $i += 2
                continue
            }
            if ($mode -eq 'string' -and $c -eq '"') { $modes.Pop(); $i++; continue }
            if ($mode -eq 'string3' -and $c -eq '"' -and $next -eq '"' -and $third -eq '"') { $modes.Pop(); $i += 3; continue }
            if ($c -eq "`n") { [void]$out.Append($c) }
            $i++
            continue
        }
        # code or interp: comments, nested strings and brackets are kept.
        if ($c -eq '/' -and $next -eq '/') { $lineComment = $true; $i += 2; continue }
        if ($c -eq '/' -and $next -eq '*') { $blockDepth = 1; $i += 2; continue }
        if ($c -eq '"' -and $next -eq '"' -and $third -eq '"') { $modes.Push('string3'); $i += 3; continue }
        if ($c -eq '"') { $modes.Push('string'); $i++; continue }
        if ($mode -eq 'interp') {
            if ($c -eq '(') { $interp.Push($interp.Pop() + 1) }
            elseif ($c -eq ')') {
                $depth = $interp.Pop() - 1
                if ($depth -le 0) { $modes.Pop(); [void]$out.Append(')'); $i++; continue }
                $interp.Push($depth)
            }
        }
        [void]$out.Append($c)
        $i++
    }
    return $out.ToString()
}

function Line-Of([string]$Text, [int]$Index) {
    $count = 0
    for ($i = 0; $i -lt $Index -and $i -lt $Text.Length; $i++) { if ($Text[$i] -eq "`n") { $count++ } }
    return $count + 1
}

# --- Bracket balance -------------------------------------------------------------------------

$stripped = @{}
foreach ($file in $files) {
    $clean = Strip ([IO.File]::ReadAllText($file.FullName))
    $stripped[$file.FullName] = $clean
    $stack = New-Object System.Collections.ArrayList
    for ($i = 0; $i -lt $clean.Length; $i++) {
        $c = $clean[$i]
        if ($c -eq '(' -or $c -eq '[' -or $c -eq '{') { [void]$stack.Add(@($c, $i)) }
        elseif ($c -eq ')' -or $c -eq ']' -or $c -eq '}') {
            if ($stack.Count -eq 0) {
                [void]$problems.Add("$($file.Name):$(Line-Of $clean $i): '$c' closes nothing")
                continue
            }
            $open = $stack[$stack.Count - 1]
            $expected = switch ($open[0]) { '(' { ')' } '[' { ']' } default { '}' } }
            if ($expected -ne $c) {
                [void]$problems.Add("$($file.Name):$(Line-Of $clean $i): '$($open[0])' from line $(Line-Of $clean $open[1]) is closed by '$c'")
            }
            $stack.RemoveAt($stack.Count - 1)
        }
    }
    foreach ($open in $stack) {
        [void]$problems.Add("$($file.Name): '$($open[0])' opened at line $(Line-Of $clean $open[1]) is never closed")
    }
}

# --- Declarations of the project's own types -------------------------------------------------

function Body-After([string]$Text, [int]$Open) {
    $depth = 0
    for ($i = $Open; $i -lt $Text.Length; $i++) {
        if ($Text[$i] -eq '{') { $depth++ }
        elseif ($Text[$i] -eq '}') {
            $depth--
            if ($depth -eq 0) { return $Text.Substring($Open, $i - $Open + 1) }
        }
    }
    return $Text.Substring($Open)
}

# Simple or qualified name -> list of @{ Static; Instance } (several types share a simple name).
$types = @{}
function Register([string]$Name, [string]$Body) {
    if (-not $script:types.ContainsKey($Name)) { $script:types[$Name] = (New-Object System.Collections.ArrayList) }
    $entry = @{ Static = @{}; Instance = @{} }
    foreach ($member in [regex]::Matches($Body, '\bstatic\s+(?:lazy\s+)?(?:let|var|func)\s+([A-Za-z_]\w*)')) {
        $entry.Static[$member.Groups[1].Value] = $true
    }
    foreach ($member in [regex]::Matches($Body, '(?<!\bstatic\s)(?<!\bfunc\s)(?<!\bvar\s)(?<!\blet\s)\b(?:let|var)\s+([A-Za-z_]\w*)')) {
        $entry.Instance[$member.Groups[1].Value] = $true
    }
    foreach ($member in [regex]::Matches($Body, '\bfunc\s+([A-Za-z_]\w*)')) { $entry.Instance[$member.Groups[1].Value] = $true }
    foreach ($member in [regex]::Matches($Body, '\binit\b')) { $entry.Instance['init'] = $true }
    foreach ($member in [regex]::Matches($Body, '\bcase\s+([A-Za-z_]\w*(?:\s*,\s*[A-Za-z_]\w*)*)')) {
        foreach ($caseName in ($member.Groups[1].Value -split ',')) {
            $entry.Static[$caseName.Trim()] = $true
        }
    }
    [void]$script:types[$Name].Add($entry)
    return $entry
}

$declaration = [regex]'(?m)\b(enum|struct|class)\s+([A-Za-z_]\w*)[^{;]*\{'
foreach ($file in $files) {
    $clean = $stripped[$file.FullName]
    foreach ($match in $declaration.Matches($clean)) {
        $name = $match.Groups[2].Value
        $open = $match.Index + $match.Value.Length - 1
        $body = Body-After $clean $open
        $entry = Register $name $body
        # Nested types are reachable as Outer.Nested.
        foreach ($nested in $declaration.Matches($body)) {
            $entry.Static[$nested.Groups[2].Value] = $true
            $innerOpen = $open + $nested.Index + $nested.Value.Length - 1
            $inner = Register "$($name).$($nested.Groups[2].Value)" (Body-After $clean $innerOpen)
            $inner.Static['__skip'] = $true
        }
    }
    foreach ($match in [regex]::Matches($clean, '(?m)\bextension\s+([A-Za-z_][\w.]*)[^{]*\{')) {
        $name = $match.Groups[1].Value
        if (-not $types.ContainsKey($name)) { continue }
        $open = $match.Index + $match.Value.Length - 1
        $body = Body-After $clean $open
        foreach ($entry in $types[$name]) {
            foreach ($member in [regex]::Matches($body, '\bstatic\s+(?:let|var|func)\s+([A-Za-z_]\w*)')) { $entry.Static[$member.Groups[1].Value] = $true }
            foreach ($member in [regex]::Matches($body, '\bfunc\s+([A-Za-z_]\w*)')) { $entry.Instance[$member.Groups[1].Value] = $true }
            foreach ($member in [regex]::Matches($body, '\b(?:let|var)\s+([A-Za-z_]\w*)')) { $entry.Instance[$member.Groups[1].Value] = $true }
            # Types declared inside an extension are reachable as Outer.Nested too.
            foreach ($nested in $declaration.Matches($body)) {
                $entry.Static[$nested.Groups[2].Value] = $true
                $innerOpen = $open + $nested.Index + $nested.Value.Length - 1
                $inner = Register "$($name).$($nested.Groups[2].Value)" (Body-After $clean $innerOpen)
                $inner.Static['__skip'] = $true
            }
        }
    }
}

function Known([string]$Type, [string]$Member, [bool]$OnInstance) {
    if (-not $types.ContainsKey($Type)) { return $true }
    foreach ($entry in $types[$Type]) {
        if ($entry.Static.ContainsKey($Member) -and $entry.ContainsKey('__skip')) { return $false }
    }
    foreach ($entry in $types[$Type]) {
        if ($entry.Static.ContainsKey($Member)) { return $true }
        if ($OnInstance -and $entry.Instance.ContainsKey($Member)) { return $true }
    }
    return $false
}

# --- References ------------------------------------------------------------------------------

# Expressions whose value is an instance of a project type, though the type is not spelled out.
$factories = @{
    'L10n.current' = 'Strings'
    'LanguageStore.shared' = 'LanguageStore'
    'AppLanguage.stored' = 'AppLanguage'
}
# Members inherited from UIKit/Foundation that a project subclass does not redeclare.
$inherited = @('setNeedsDisplay', 'setNeedsLayout', 'layoutIfNeeded', 'layoutSubviews', 'draw', 'removeFromSuperview',
    'addSubview', 'insertSubview', 'bringSubviewToFront', 'sizeThatFits', 'intrinsicContentSize', 'isHidden', 'frame',
    'bounds', 'center', 'alpha', 'backgroundColor', 'font', 'textColor', 'textAlignment', 'numberOfLines', 'text',
    'isOpaque', 'isUserInteractionEnabled', 'isMultipleTouchEnabled', 'layer', 'contentEdgeInsets', 'titleLabel',
    'setTitle', 'setTitleColor', 'addAction', 'addTarget', 'sizeToFit', 'systemLayoutSizeFitting')

foreach ($file in $files) {
    if ($file.Name -eq 'Strings+Generated.swift') { continue }
    $clean = $stripped[$file.FullName]

    # Variables of a project type: `name = Type.shared/.current`, `name = Type(`, `name: Type =`, parameters.
    # A `Type.method()` call is NOT a constructor and must not be mapped to the type.
    $variables = @{}
    $declarationPattern = '\b(?:let|var)\s+([A-Za-z_]\w*)\s*(?::\s*([A-Za-z_][\w.]*)\??\s*)?=\s*(?:([A-Z]\w*(?:\.[A-Z]\w*)*\.(?:shared|current))\b|([A-Z]\w*(?:\.[A-Z]\w*)*)\s*\()'
    foreach ($match in [regex]::Matches($clean, $declarationPattern)) {
        $declared = $match.Groups[2].Value
        $raw = if ($match.Groups[3].Success) { $match.Groups[3].Value } else { $match.Groups[4].Value }
        $type = if ($factories.ContainsKey($raw)) { $factories[$raw] } else { $raw }
        if ($declared) { $type = $declared }
        if ($type.EndsWith('.shared') -or $type.EndsWith('.current')) { $type = $type.Substring(0, $type.LastIndexOf('.')) }
        if ($types.ContainsKey($type) -or $type -eq 'PendingSendFile') { $variables[$match.Groups[1].Value] = $type }
    }
    foreach ($match in [regex]::Matches($clean, '\bfunc\s+[A-Za-z_]\w*\s*(?:<[^>]*>)?\(([^()]*)\)')) {
        foreach ($parameter in ($match.Groups[1].Value -split ',')) {
            if ($parameter -match '^\s*(?:@\w+\s+)*(?:inout\s+)?([A-Za-z_]\w*)\s*:\s*(@?[A-Za-z_][\w.]*)') {
                $type = $Matches[2].TrimStart('@')
                if ($types.ContainsKey($type) -or $type -eq 'PendingSendFile') { $variables[$Matches[1]] = $type }
            }
        }
    }

    foreach ($match in [regex]::Matches($clean, '\b([A-Z][\w.]*)\.([A-Za-z_]\w*)')) {
        $type = $match.Groups[1].Value
        $member = $match.Groups[2].Value
        if ($member -eq 'self' -or $member -eq 'Type' -or $member -eq 'Protocol') { continue }
        # Members synthesized by protocol conformance (CaseIterable, RawRepresentable).
        if ($member -eq 'allCases' -or $member -eq 'rawValue') { continue }
        if (-not $types.ContainsKey($type)) { continue }
        if (-not (Known $type $member $false)) {
            $onInstance = $false
            foreach ($entry in $types[$type]) { if ($entry.Instance.ContainsKey($member)) { $onInstance = $true } }
            $hint = if ($onInstance) { ' (declared on instances only)' } else { '' }
            [void]$problems.Add("$($file.Name):$(Line-Of $clean $match.Index): $type.$member is not declared$hint")
        }
    }
    foreach ($name in $variables.Keys) {
        $type = $variables[$name]
        foreach ($match in [regex]::Matches($clean, "(?<![A-Za-z0-9_.])$name\.([A-Za-z_]\w*)")) {
            $member = $match.Groups[1].Value
            if ($member -in $inherited) { continue }
            if ($type -eq 'PendingSendFile') {
                if ($member -notin @('take', 'close')) { [void]$problems.Add("$($file.Name):$(Line-Of $clean $match.Index): $name.$member is not declared on PendingSendFile") }
                continue
            }
            if (-not (Known $type $member $true)) {
                [void]$problems.Add("$($file.Name):$(Line-Of $clean $match.Index): $name.$member is not declared on $type")
            }
        }
    }
}

if ($problems.Count -gt 0) {
    Write-Output "$($problems.Count) problem(s):"
    $problems | ForEach-Object { Write-Output "  $_" }
    exit 1
}
Write-Output ("OK: {0} Swift files, brackets balanced, members of {1} project type names all resolve" -f $files.Count, $types.Count)
