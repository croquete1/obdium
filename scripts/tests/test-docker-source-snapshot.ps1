$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '..\docker\source-snapshot.ps1')

$testRoot = Join-Path ([System.IO.Path]::GetTempPath()) "obdium-source-snapshot-test-$([guid]::NewGuid().ToString('N'))"
$sourceRoot = Join-Path $testRoot 'source'
$destinationRoot = Join-Path $testRoot 'destination'
if (Test-Path -LiteralPath $testRoot) {
    throw 'Generated snapshot test directory unexpectedly already exists.'
}
[void][System.IO.Directory]::CreateDirectory($sourceRoot)

function Add-SnapshotFixtureFile {
    param(
        [Parameter(Mandatory)][string]$Root,
        [Parameter(Mandatory)][string]$RelativePath
    )

    $filePath = Join-Path $Root ($RelativePath.Replace('/', '\'))
    [void][System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($filePath))
    [System.IO.File]::WriteAllText($filePath, 'synthetic fixture')
}

try {
    $includedFiles = @('README.md', 'backend/src/lib.rs')
    $excludedFiles = @(
        '.git/config',
        'target/debug/probe',
        'node_modules/module/index.js',
        '.codex/state.json',
        '.ssh/id_ed25519',
        '.aws/credentials',
        '.azure/accessTokens.json',
        '.kube/config',
        '.config/gh/hosts.yml',
        '.config/gcloud/application_default_credentials.json',
        'app/.env',
        'app/.env.local',
        'backend/.cargo/credentials.toml',
        'credentials.json',
        'secrets/session',
        'keys/id_rsa',
        'keys/id_ed25519',
        'keys/server.pem',
        'keys/server.key',
        'keys/server.p12',
        'keys/server.pfx',
        'keys/signing.asc',
        'keys/signing.gpg',
        'keys/signing.jks',
        'keys/signing.keystore',
        'keys/signing.ppk',
        'keys/server.crt',
        'keys/server.cer',
        'config/.netrc',
        'config/.npmrc',
        'config/.pypirc',
        'config/.git-credentials'
    )

    foreach ($relativePath in $includedFiles + $excludedFiles) {
        Add-SnapshotFixtureFile -Root $sourceRoot -RelativePath $relativePath
    }

    $summary = Copy-SanitizedWorkspace -SourceRoot $sourceRoot -DestinationRoot $destinationRoot
    if ($summary.CopiedFiles -ne $includedFiles.Count) {
        throw "Expected $($includedFiles.Count) copied fixture files, found $($summary.CopiedFiles)."
    }
    if ($summary.ExcludedEntries -lt $excludedFiles.Count) {
        throw "Expected at least $($excludedFiles.Count) excluded entries, found $($summary.ExcludedEntries)."
    }

    foreach ($relativePath in $includedFiles) {
        $copiedPath = Join-Path $destinationRoot ($relativePath.Replace('/', '\'))
        if (-not (Test-Path -LiteralPath $copiedPath -PathType Leaf)) {
            throw "Expected source file '$relativePath' was not copied."
        }
    }
    foreach ($relativePath in $excludedFiles) {
        $copiedPath = Join-Path $destinationRoot ($relativePath.Replace('/', '\'))
        if (Test-Path -LiteralPath $copiedPath) {
            throw "Sensitive or generated fixture '$relativePath' was copied."
        }
    }

    $gitRoot = Join-Path $testRoot 'git-worktree'
    [void][System.IO.Directory]::CreateDirectory($gitRoot)
    $trackedPath = Join-Path $gitRoot 'tracked.txt'
    [System.IO.File]::WriteAllText($trackedPath, 'baseline')
    & git -C $gitRoot init --quiet
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not initialize the synthetic Git worktree.'
    }
    & git -C $gitRoot add -- tracked.txt
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not stage the synthetic Git worktree baseline.'
    }
    & git -C $gitRoot -c 'user.name=Snapshot Test' -c 'user.email=snapshot@example.invalid' commit --quiet -m baseline -- tracked.txt
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not commit the synthetic Git worktree baseline.'
    }

    [System.IO.File]::WriteAllText($trackedPath, 'first dirty version')
    $statusBefore = Get-CheckedGitStatus -Root $gitRoot
    if ($statusBefore -ne ' M tracked.txt') {
        throw "Expected a tracked dirty file before fingerprint capture, found '$statusBefore'."
    }
    $fingerprintBefore = Get-SanitizedWorkspaceFingerprint -Root $gitRoot
    [System.IO.File]::WriteAllText($trackedPath, 'second dirty version')
    $statusAfter = Get-CheckedGitStatus -Root $gitRoot
    $fingerprintAfter = Get-SanitizedWorkspaceFingerprint -Root $gitRoot
    if ($statusAfter -ne $statusBefore) {
        throw 'Changing an already-dirty file unexpectedly changed its Git status.'
    }
    if ($fingerprintAfter -eq $fingerprintBefore) {
        throw 'The sanitized workspace fingerprint missed a content change to an already-dirty file.'
    }

    $fakeGitPath = Join-Path $testRoot 'git-failure.cmd'
    $fakeGitScript = [string]::Join([System.Environment]::NewLine, @('@echo off', 'echo synthetic failure', 'exit /b 17', ''))
    [System.IO.File]::WriteAllText($fakeGitPath, $fakeGitScript)
    $gitFailureMessage = $null
    try {
        $null = Get-CheckedGitStatus -Root $gitRoot -GitExecutable $fakeGitPath
    }
    catch {
        $gitFailureMessage = $_.Exception.Message
    }
    if ($gitFailureMessage -ne 'Unable to verify selected worktree Git status.') {
        throw 'A nonzero native Git status exit was not rejected by the checked status helper.'
    }

    $imageIdPath = Join-Path $testRoot 'image-id.txt'
    $validImageId = 'sha256:' + ('a' * 64)
    $missingRejected = $false
    try {
        $null = Read-ValidationImageId -Path $imageIdPath
    }
    catch {
        $missingRejected = $_.Exception.Message -eq 'Docker did not produce a validation image ID.'
    }
    if (-not $missingRejected) {
        throw 'A missing Docker image ID must fail validation.'
    }

    foreach ($invalidImageId in @('', 'latest', 'sha256:abc', ('sha256:' + ('G' * 64)), ($validImageId + [System.Environment]::NewLine + 'extra'))) {
        [System.IO.File]::WriteAllText($imageIdPath, $invalidImageId)
        $invalidRejected = $false
        try {
            $null = Read-ValidationImageId -Path $imageIdPath
        }
        catch {
            $invalidRejected = $_.Exception.Message -eq 'Docker produced an invalid validation image ID.'
        }
        if (-not $invalidRejected) {
            throw 'An invalid Docker image ID must fail validation.'
        }
    }

    [System.IO.File]::WriteAllText($imageIdPath, $validImageId + [System.Environment]::NewLine)
    if ((Read-ValidationImageId -Path $imageIdPath) -cne $validImageId) {
        throw 'A valid Docker image ID was not preserved.'
    }

    $wrapperSource = [System.IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\docker\validate-linux.ps1'))
    foreach ($requiredText in @('--iidfile $imageIdPath', '--pull=never', '''bridge'', $imageId, ''fetch''', '''none'', $imageId, ''validate''')) {
        if (-not $wrapperSource.Contains($requiredText)) {
            throw "Docker wrapper does not retain the required image identity guard: $requiredText"
        }
    }

    Write-Output 'Docker source snapshot filter tests passed.'
}
finally {
    $tempPathPrefix = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath())
    if (-not $tempPathPrefix.EndsWith([string][System.IO.Path]::DirectorySeparatorChar)) {
        $tempPathPrefix += [System.IO.Path]::DirectorySeparatorChar
    }
    $fullTestRoot = [System.IO.Path]::GetFullPath($testRoot)
    $testName = [System.IO.Path]::GetFileName($fullTestRoot)
    if (-not $fullTestRoot.StartsWith($tempPathPrefix, [System.StringComparison]::OrdinalIgnoreCase) -or
        $testName -notmatch '^obdium-source-snapshot-test-[0-9a-f]{32}$') {
        throw 'Refusing to remove a snapshot test path outside its generated Temp directory.'
    }
    if (Test-Path -LiteralPath $fullTestRoot) {
        Remove-Item -LiteralPath $fullTestRoot -Recurse -Force
    }
}
