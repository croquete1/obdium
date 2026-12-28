$ErrorActionPreference = 'Stop'
$wrapper = Join-Path $PSScriptRoot '..\docker\validate-linux.ps1'
$snapshotTestRealGit = (Get-Command git.exe -CommandType Application | Select-Object -First 1).Source
$testRoot = Join-Path ([System.IO.Path]::GetTempPath()) "obdium-validation-integrity-test-$([guid]::NewGuid().ToString('N'))"
if (Test-Path -LiteralPath $testRoot) { throw 'Generated test directory unexpectedly exists.' }
[void][System.IO.Directory]::CreateDirectory($testRoot)

# All Docker operations are synthetic. Do not start a daemon, mount a volume,
# contact a registry, or use the real checkout as the validation input.
function git {
    & $snapshotTestRealGit @args
    if ($LASTEXITCODE -eq 0 -and $scenario.Kind -eq 'before-copy' -and
        $args.Count -ge 3 -and $args[0] -eq '-C' -and $args[1] -eq $scenario.Root -and
        $args[2] -eq 'ls-files' -and -not $scenario.Mutated) {
        [System.IO.File]::WriteAllText((Join-Path $scenario.Root 'tracked.txt'), 'second dirty state')
        $scenario.Mutated = $true
    }
}

function Assert-GeneratedValidationPath {
    param([string]$Path, [string]$Leaf)
    $full = (Resolve-Path -LiteralPath $Path).Path
    $parent = Split-Path -Parent $full
    if ((Split-Path -Leaf $full) -ne $Leaf -or
        (Split-Path -Leaf $parent) -notmatch '^obdium-linux-validation-[0-9a-f]{32}$' -or
        (Split-Path -Parent $parent) -ne [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd('\', '/')) {
        throw 'Fake Docker received an unexpected validation staging path.'
    }
    return $full
}

function docker {
    $global:LASTEXITCODE = 0
    switch ($args[0]) {
        'info' { return 'linux' }
        'build' {
            $scenario.Builds += 1
            $context = Assert-GeneratedValidationPath -Path $args[-1] -Leaf 'build'
            $iidIndex = [Array]::IndexOf($args, '--iidfile')
            if ($iidIndex -lt 0) { throw 'Synthetic build missing image ID path.' }
            $iid = [System.IO.Path]::GetFullPath($args[$iidIndex + 1])
            if ($iid -ne (Join-Path (Split-Path -Parent $context) 'image-id.txt')) {
                throw 'Unexpected synthetic image ID output location.'
            }
            [System.IO.File]::WriteAllText($iid, 'sha256:' + ('a' * 64))
            if ($scenario.Kind -eq 'during-build') {
                [System.IO.File]::AppendAllText((Join-Path $context 'Dockerfile'), "`n# synthetic change")
                $scenario.Mutated = $true
            }
            return
        }
        'volume' { return 'synthetic-volume' }
        'run' {
            $mode = $args[-1]
            if ($mode -notin @('fetch','validate')) { throw 'Unexpected fake Docker run mode.' }
            $scenario.Runs.Add($mode)
            $source = @($args | Where-Object { $_ -match '^type=bind,source=.+,target=/source,readonly$' })
            if ($source.Count -ne 1) { throw 'Missing unique readonly synthetic source mount.' }
            $root = Assert-GeneratedValidationPath -Path ($source[0] -replace '^type=bind,source=(.+),target=/source,readonly$', '$1') -Leaf 'source'
            if ($scenario.Kind -eq "during-$mode") {
                [System.IO.File]::WriteAllText((Join-Path $root 'tracked.txt'), 'mutated synthetic snapshot')
                $scenario.Mutated = $true
            }
            return
        }
        default { throw 'Unexpected Docker command in synthetic regression.' }
    }
}

$failures = [System.Collections.Generic.List[string]]::new()
try {
    foreach ($kind in @('control', 'before-copy', 'during-build', 'during-fetch', 'during-validate')) {
        $root = Join-Path $testRoot $kind
        [void][System.IO.Directory]::CreateDirectory((Join-Path $root 'backend'))
        [System.IO.File]::WriteAllText((Join-Path $root 'backend\Cargo.toml'), 'synthetic manifest')
        [System.IO.File]::WriteAllText((Join-Path $root 'backend\Cargo.lock'), 'synthetic lock')
        $tracked = Join-Path $root 'tracked.txt'
        [System.IO.File]::WriteAllText($tracked, 'baseline')
        & $snapshotTestRealGit -C $root init --quiet
        if ($LASTEXITCODE -ne 0) { throw 'Synthetic Git init failed.' }
        & $snapshotTestRealGit -C $root add -- backend/Cargo.toml backend/Cargo.lock tracked.txt
        if ($LASTEXITCODE -ne 0) { throw 'Synthetic Git add failed.' }
        & $snapshotTestRealGit -C $root -c 'user.name=Snapshot Test' -c 'user.email=snapshot@example.invalid' commit --quiet -m baseline
        if ($LASTEXITCODE -ne 0) { throw 'Synthetic Git commit failed.' }
        [System.IO.File]::WriteAllText($tracked, 'first dirty state')
        $scenario = @{ Kind=$kind; Root=$root; Builds=0; Runs=[System.Collections.Generic.List[string]]::new(); Mutated=$false }
        $exception = $null
        try { & $wrapper -WorkspacePath $root | Out-Null }
        catch { $exception = $_.Exception.Message }
        $actualRuns = $scenario.Runs -join ','
        if ($kind -eq 'control') {
            if ($null -ne $exception -or $scenario.Builds -ne 1 -or $actualRuns -ne 'fetch,validate') {
                $failures.Add("Control rejected: $exception; builds=$($scenario.Builds), runs=$actualRuns")
            }
            continue
        }
        $expectedBuilds = if ($kind -eq 'before-copy') { 0 } else { 1 }
        $expectedRuns = switch ($kind) { 'during-fetch' {'fetch'} 'during-validate' {'fetch,validate'} default {''} }
        if (-not $scenario.Mutated -or $null -eq $exception -or $exception -notmatch 'contents changed|fingerprint|snapshot' -or
            $scenario.Builds -ne $expectedBuilds -or $actualRuns -ne $expectedRuns) {
            $failures.Add("$kind failed closed incorrectly: changed=$($scenario.Mutated); error=$exception; builds=$($scenario.Builds); runs=$actualRuns")
        }
    }
    if ($failures.Count -gt 0) { throw ($failures -join "`n") }
    Write-Output 'Docker validation snapshot integrity: 5 scenarios passed.'
}
finally {
    $resolved = (Resolve-Path -LiteralPath $testRoot).Path
    $expectedParent = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd('\', '/')
    if ((Split-Path -Parent $resolved) -ne $expectedParent -or
        (Split-Path -Leaf $resolved) -notmatch '^obdium-validation-integrity-test-[0-9a-f]{32}$') {
        throw 'Refusing to remove a test directory outside its generated Temp path.'
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
