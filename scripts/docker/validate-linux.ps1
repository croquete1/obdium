[CmdletBinding()]
param(
    [string]$WorkspacePath = (Join-Path $PSScriptRoot '..\..')
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'source-snapshot.ps1')
$snapshotTestPath = Join-Path $PSScriptRoot '..\tests\test-docker-source-snapshot.ps1'
& $snapshotTestPath
$repositoryRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$workspaceRoot = (Resolve-Path -LiteralPath $WorkspacePath).Path
$expectedRoot = [System.IO.Path]::GetFullPath($workspaceRoot).TrimEnd('\', '/')

$reportedRoot = & git -C $workspaceRoot rev-parse --show-toplevel
if ($LASTEXITCODE -ne 0) {
    throw 'WorkspacePath is not a Git worktree.'
}
$actualRoot = [System.IO.Path]::GetFullPath($reportedRoot.Trim()).TrimEnd('\', '/')
if (-not [string]::Equals($actualRoot, $expectedRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "WorkspacePath must be the repository root. Resolved Git root: $actualRoot"
}

$engineOs = & docker info --format '{{.OSType}}'
if ($LASTEXITCODE -ne 0) {
    throw 'Docker is unavailable. Start a Linux container engine and retry.'
}
if ($engineOs.Trim() -ne 'linux') {
    throw "Expected a Linux Docker engine; found '$($engineOs.Trim())'."
}

$statusBefore = (& git -C $workspaceRoot status --porcelain=v1 --untracked-files=all) -join [System.Environment]::NewLine
& git -C $workspaceRoot diff --check
if ($LASTEXITCODE -ne 0) {
    throw 'git diff --check failed in the selected workspace.'
}
& git -C $workspaceRoot diff --cached --check
if ($LASTEXITCODE -ne 0) {
    throw 'git diff --cached --check failed in the selected workspace.'
}

$manifestLocks = @(
    @{ Manifest = 'backend/Cargo.toml'; Lock = 'backend/Cargo.lock' },
    @{ Manifest = 'experiments/core-probe/Cargo.toml'; Lock = 'experiments/core-probe/Cargo.lock' },
    @{ Manifest = 'experiments/slint-preview/Cargo.toml'; Lock = 'experiments/slint-preview/Cargo.lock' }
)
$manifestCount = 0
foreach ($entry in $manifestLocks) {
    $manifestPath = Join-Path $workspaceRoot $entry.Manifest
    $lockPath = Join-Path $workspaceRoot $entry.Lock
    if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) {
        Write-Host "SKIP: $($entry.Manifest) is absent from this checkout."
        continue
    }
    if (-not (Test-Path -LiteralPath $lockPath -PathType Leaf)) {
        throw "$($entry.Manifest) exists without $($entry.Lock)."
    }
    & git -C $workspaceRoot ls-files --error-unmatch -- $entry.Lock *> $null
    if ($LASTEXITCODE -ne 0) {
        throw "$($entry.Lock) is not tracked by Git."
    }
    $manifestCount += 1
}
if ($manifestCount -eq 0) {
    throw 'No supported OBDium Cargo manifests were found.'
}

$imageTag = 'obdium-linux-validation:ubuntu24.04-rust1.100.0-v1'
$cargoVolume = 'obdium-cargo-registry-ubuntu2404-rust1100-v1'
$gitVolume = 'obdium-cargo-git-ubuntu2404-rust1100-v1'
$targetVolume = 'obdium-cargo-target-ubuntu2404-rust1100-v1'

$validationTempRoot = Join-Path ([System.IO.Path]::GetTempPath()) "obdium-linux-validation-$([guid]::NewGuid().ToString('N'))"
$sourceSnapshot = Join-Path $validationTempRoot 'source'
$buildContext = Join-Path $validationTempRoot 'build'
if (Test-Path -LiteralPath $validationTempRoot) {
    throw 'Generated validation staging directory unexpectedly already exists.'
}
[void][System.IO.Directory]::CreateDirectory($validationTempRoot)

try {
    $copySummary = Copy-SanitizedWorkspace -SourceRoot $workspaceRoot -DestinationRoot $sourceSnapshot
    Write-Host "Prepared filtered source snapshot ($($copySummary.CopiedFiles) files; $($copySummary.ExcludedEntries) excluded entries)."

    [void][System.IO.Directory]::CreateDirectory($buildContext)
    foreach ($relativeBuildFile in @('Dockerfile', 'scripts/docker/validate-linux.sh')) {
        $sourceBuildFile = Join-Path $repositoryRoot $relativeBuildFile
        $sourceAttributes = [System.IO.File]::GetAttributes($sourceBuildFile)
        if (($sourceAttributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Docker build input '$relativeBuildFile' is a reparse point."
        }
        $destinationBuildFile = Join-Path $buildContext $relativeBuildFile
        [void][System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($destinationBuildFile))
        [System.IO.File]::Copy($sourceBuildFile, $destinationBuildFile)
    }

    & docker build --file (Join-Path $buildContext 'Dockerfile') --tag $imageTag $buildContext
    if ($LASTEXITCODE -ne 0) {
        throw 'Docker image build failed.'
    }
    foreach ($volume in @($cargoVolume, $gitVolume, $targetVolume)) {
        & docker volume create $volume | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "Could not create or inspect Docker cache volume '$volume'."
        }
    }

    $runBase = @(
        '--rm',
        '--init',
        '--cap-drop=ALL',
        '--security-opt=no-new-privileges',
        '--mount', "type=bind,source=$sourceSnapshot,target=/source,readonly",
        '--mount', "type=volume,source=$cargoVolume,target=/opt/cargo/registry",
        '--mount', "type=volume,source=$gitVolume,target=/opt/cargo/git",
        '--mount', "type=volume,source=$targetVolume,target=/opt/obdium-target"
    )

    Write-Host 'Fetching only locked Cargo dependencies with network access.'
    $fetchArgs = $runBase + @('--network', 'bridge', $imageTag, 'fetch')
    & docker run @fetchArgs
    if ($LASTEXITCODE -ne 0) {
        throw 'Locked dependency fetch failed.'
    }

    Write-Host 'Running Linux checks offline in an isolated container.'
    $validateArgs = $runBase + @('--network', 'none', $imageTag, 'validate')
    & docker run @validateArgs
    if ($LASTEXITCODE -ne 0) {
        throw 'Offline Linux validation failed.'
    }

    $statusAfter = (& git -C $workspaceRoot status --porcelain=v1 --untracked-files=all) -join [System.Environment]::NewLine
    if ($statusAfter -ne $statusBefore) {
        throw 'The selected host worktree changed during Docker validation.'
    }

    Write-Host 'Linux validation passed. Host worktree status is unchanged.'
}
finally {
    $tempPathPrefix = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath())
    if (-not $tempPathPrefix.EndsWith([string][System.IO.Path]::DirectorySeparatorChar)) {
        $tempPathPrefix += [System.IO.Path]::DirectorySeparatorChar
    }
    $fullValidationTempRoot = [System.IO.Path]::GetFullPath($validationTempRoot)
    $validationTempName = [System.IO.Path]::GetFileName($fullValidationTempRoot)
    if (-not $fullValidationTempRoot.StartsWith($tempPathPrefix, [System.StringComparison]::OrdinalIgnoreCase) -or
        $validationTempName -notmatch '^obdium-linux-validation-[0-9a-f]{32}$') {
        throw 'Refusing to remove a validation staging path outside its generated Temp directory.'
    }
    if (Test-Path -LiteralPath $fullValidationTempRoot) {
        Remove-Item -LiteralPath $fullValidationTempRoot -Recurse -Force
    }
}
