Set-StrictMode -Version Latest

function Add-EmptyRegistryAncestors {
    param([Parameter(Mandatory)][string]$Path)

    $isUserHive = $Path.StartsWith('HKCU:\', [StringComparison]::OrdinalIgnoreCase)
    $isMachineHive = $Path.StartsWith('HKLM:\', [StringComparison]::OrdinalIgnoreCase)
    if (!$isUserHive -and !$isMachineHive) {
        throw 'Temporary WebView2 policy must stay in a Windows registry hive'
    }

    $created = [Collections.Generic.List[string]]::new()
    $current = if ($isMachineHive) { 'HKLM:\' } else { 'HKCU:\' }
    $segments = $Path.Substring(6).Split('\', [StringSplitOptions]::RemoveEmptyEntries)
    try {
        foreach ($segment in $segments) {
            $next = Join-Path $current $segment
            if (!(Test-Path -LiteralPath $next)) {
                New-Item -Path $next -ErrorAction Stop | Out-Null
                $created.Add($next)
            }
            $current = $next
        }
    } catch {
        Remove-EmptyRegistryAncestors -Paths ($created.ToArray())
        throw
    }
    return ,$created.ToArray()
}

function Remove-EmptyRegistryAncestors {
    param([Parameter(Mandatory)][AllowEmptyCollection()][string[]]$Paths)

    for ($index = $Paths.Length - 1; $index -ge 0; $index--) {
        $path = $Paths[$index]
        if (!(Test-Path -LiteralPath $path)) { continue }
        $key = Get-Item -LiteralPath $path -ErrorAction Stop
        try {
            if ($key.GetValueNames().Length -eq 0 -and $key.GetSubKeyNames().Length -eq 0) {
                Remove-Item -LiteralPath $path -ErrorAction Stop
            }
        } finally {
            $key.Dispose()
        }
    }
}

function New-WebView2DebugPolicyLease {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$RegistryPath,
        [Parameter(Mandatory)][string]$AppId,
        [Parameter(Mandatory)][ValidateRange(1024, 65535)][int]$Port
    )

    if ($AppId -notmatch '^[A-Za-z0-9._-]{1,128}$') {
        throw 'Unexpected WebView2 application identifier'
    }

    $createdPaths = Add-EmptyRegistryAncestors -Path $RegistryPath
    $key = $null
    try {
        $key = Get-Item -LiteralPath $RegistryPath -ErrorAction Stop
        if ($key.GetValueNames() -contains $AppId) {
            throw 'An existing WebView2 debug policy value will not be overwritten'
        }

        $arguments = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$Port"
        New-ItemProperty -LiteralPath $RegistryPath -Name $AppId -Value $arguments `
            -PropertyType String -ErrorAction Stop | Out-Null
        return [pscustomobject]@{
            RegistryPath = $RegistryPath
            AppId = $AppId
            Arguments = $arguments
            CreatedPaths = $createdPaths
        }
    } catch {
        Remove-EmptyRegistryAncestors -Paths $createdPaths
        throw
    } finally {
        if ($null -ne $key) { $key.Dispose() }
    }
}

function Remove-WebView2DebugPolicyLease {
    [CmdletBinding()]
    param([Parameter(Mandatory)][pscustomobject]$Lease)

    $key = Get-Item -LiteralPath $Lease.RegistryPath -ErrorAction Stop
    try {
        if ($key.GetValue($Lease.AppId, $null) -cne $Lease.Arguments) {
            throw 'Temporary WebView2 policy changed; preserving the current value'
        }
    } finally {
        $key.Dispose()
    }
    Remove-ItemProperty -LiteralPath $Lease.RegistryPath -Name $Lease.AppId -ErrorAction Stop
    Remove-EmptyRegistryAncestors -Paths $Lease.CreatedPaths
}

Export-ModuleMember -Function New-WebView2DebugPolicyLease, Remove-WebView2DebugPolicyLease
