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
