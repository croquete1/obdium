$excludedSnapshotNames = @(
    '.git',
    'target',
    'node_modules',
    '.codex',
    '.ssh',
    '.aws',
    '.azure',
    '.kube',
    'credentials',
    'credentials.toml',
    'credentials.json',
    'secrets',
    '.netrc',
    '.npmrc',
    '.pypirc',
    '.git-credentials',
    'id_rsa',
    'id_ed25519'
)
$excludedSnapshotExtensions = @('.pem', '.key', '.p12', '.pfx', '.asc', '.gpg', '.jks', '.keystore', '.ppk', '.crt', '.cer')

function Test-ExcludedSnapshotPath {
    param([Parameter(Mandatory)][string]$RelativePath)

    $normalizedPath = $RelativePath.Replace('\', '/').TrimStart('/')
    $segments = $normalizedPath.Split('/')
    foreach ($segment in $segments) {
        if ($excludedSnapshotNames -contains $segment) {
            return $true
        }
    }

    if ($normalizedPath -match '(^|/)\.config/(gh|gcloud)(/|$)') {
        return $true
    }

    $fileName = $segments[-1]
    if ($fileName -eq '.env' -or $fileName.StartsWith('.env.', [System.StringComparison]::OrdinalIgnoreCase)) {
        return $true
    }

    return $excludedSnapshotExtensions -contains [System.IO.Path]::GetExtension($fileName).ToLowerInvariant()
}

function Get-CheckedGitStatus {
    param(
        [Parameter(Mandatory)][string]$Root,
        [ValidateNotNullOrEmpty()][string]$GitExecutable = 'git'
    )

    $result = @(& $GitExecutable -C $Root status --porcelain=v1 --untracked-files=all)
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) {
        throw 'Unable to verify selected worktree Git status.'
    }

    return ($result -join [System.Environment]::NewLine)
}

function Get-SanitizedWorkspaceFingerprint {
    param([Parameter(Mandatory)][string]$Root)

    $Root = [System.IO.Path]::GetFullPath($Root).TrimEnd('\', '/')
    $pendingDirectories = [System.Collections.Generic.Stack[string]]::new()
    $pendingDirectories.Push($Root)
    $filesByRelativePath = [System.Collections.Generic.Dictionary[string, string]]::new([System.StringComparer]::Ordinal)

    while ($pendingDirectories.Count -gt 0) {
        $currentSource = $pendingDirectories.Pop()
        foreach ($sourceEntry in [System.IO.Directory]::EnumerateFileSystemEntries($currentSource)) {
            $relativePath = $sourceEntry.Substring($Root.Length).TrimStart([char[]]@('\', '/'))
            if (Test-ExcludedSnapshotPath -RelativePath $relativePath) {
                continue
            }

            $attributes = [System.IO.File]::GetAttributes($sourceEntry)
            if (($attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                throw "Workspace contains a reparse point at '$relativePath'; refusing to fingerprint it."
            }
            if (($attributes -band [System.IO.FileAttributes]::Directory) -ne 0) {
                $pendingDirectories.Push($sourceEntry)
                continue
            }

            $filesByRelativePath.Add($relativePath, $sourceEntry)
        }
    }

    $relativePaths = [string[]]$filesByRelativePath.Keys
    [System.Array]::Sort($relativePaths, [System.StringComparer]::Ordinal)
    $manifestEntries = [System.Collections.Generic.List[string]]::new()
    foreach ($relativePath in $relativePaths) {
        $sourceEntry = $filesByRelativePath[$relativePath]
        $stream = $null
        $hasher = $null
        try {
            $stream = [System.IO.File]::OpenRead($sourceEntry)
            $hasher = [System.Security.Cryptography.SHA256]::Create()
            $length = $stream.Length
            $fileHash = [System.BitConverter]::ToString($hasher.ComputeHash($stream)).Replace('-', '').ToLowerInvariant()
        }
        finally {
            if ($null -ne $stream) {
                $stream.Dispose()
            }
            if ($null -ne $hasher) {
                $hasher.Dispose()
            }
        }

        $encodedPath = [System.Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($relativePath))
        $manifestEntries.Add($encodedPath + ':' + $length + ':' + $fileHash)
    }

    $manifestBytes = [System.Text.Encoding]::UTF8.GetBytes([string]::Join([string][char]10, $manifestEntries.ToArray()))
    $manifestHasher = [System.Security.Cryptography.SHA256]::Create()
    try {
        return [System.BitConverter]::ToString($manifestHasher.ComputeHash($manifestBytes)).Replace('-', '').ToLowerInvariant()
    }
    finally {
        $manifestHasher.Dispose()
    }
}

function Copy-SanitizedWorkspace {
    param(
        [Parameter(Mandatory)][string]$SourceRoot,
        [Parameter(Mandatory)][string]$DestinationRoot
    )

    $SourceRoot = [System.IO.Path]::GetFullPath($SourceRoot).TrimEnd('\', '/')
    $DestinationRoot = [System.IO.Path]::GetFullPath($DestinationRoot)
    $pendingDirectories = [System.Collections.Generic.Stack[string]]::new()
    $pendingDirectories.Push($SourceRoot)
    $copiedFiles = 0
    $excludedEntries = 0

    while ($pendingDirectories.Count -gt 0) {
        $currentSource = $pendingDirectories.Pop()
        foreach ($sourceEntry in [System.IO.Directory]::EnumerateFileSystemEntries($currentSource)) {
            $relativePath = $sourceEntry.Substring($SourceRoot.Length).TrimStart([char[]]@('\', '/'))
            if (Test-ExcludedSnapshotPath -RelativePath $relativePath) {
                $excludedEntries += 1
                continue
            }

            $attributes = [System.IO.File]::GetAttributes($sourceEntry)
            if (($attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                throw "Workspace contains a reparse point at '$relativePath'; refusing to follow it into validation."
            }

            $destinationEntry = Join-Path $DestinationRoot $relativePath
            if (($attributes -band [System.IO.FileAttributes]::Directory) -ne 0) {
                [void][System.IO.Directory]::CreateDirectory($destinationEntry)
                $pendingDirectories.Push($sourceEntry)
                continue
            }

            [void][System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($destinationEntry))
            [System.IO.File]::Copy($sourceEntry, $destinationEntry)
            $copiedFiles += 1
        }
    }

    return [pscustomobject]@{
        CopiedFiles = $copiedFiles
        ExcludedEntries = $excludedEntries
    }
}

# Docker writes the identity of this build to a private per-run file. Never
# resolve a shared tag again after building, even if another run retags it.
function Read-ValidationImageId {
    param([Parameter(Mandatory)][string]$Path)

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw 'Docker did not produce a validation image ID.'
    }

    $imageId = [System.IO.File]::ReadAllText($Path).Trim()
    if ($imageId -cnotmatch '^sha256:[0-9a-f]{64}$') {
        throw 'Docker produced an invalid validation image ID.'
    }

    return $imageId
}
