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
