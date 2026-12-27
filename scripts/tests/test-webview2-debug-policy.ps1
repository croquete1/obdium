$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

Import-Module (Join-Path $PSScriptRoot '../benchmarks/webview2-debug-policy.psm1') -Force

function Assert-True([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}

$wrapper = Get-Content (Join-Path $PSScriptRoot '../benchmarks/with-webview2-debug-policy.ps1') -Raw
$expectedPolicyAssignment = "`$policyPath = 'HKLM:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'"
Assert-True ($wrapper.Contains($expectedPolicyAssignment)) `
    'The elevated hosted benchmark must use the machine-scoped WebView2 policy'

$testRoot = "HKCU:\Software\OBDium\SlintPolicyTests\$([Guid]::NewGuid().ToString('N'))"
$machineTestRoot = "HKLM:\Software\OBDium\SlintPolicyTests\$([Guid]::NewGuid().ToString('N'))"
$obdiumRoot = 'HKCU:\Software\OBDium'
$testNamespace = 'HKCU:\Software\OBDium\SlintPolicyTests'
$testAppId = 'obdium-policy-test'
$obdiumRootExisted = $false
$testNamespaceExisted = $false
$lease = $null

try {
    $lease = New-WebView2DebugPolicyLease -RegistryPath $testRoot -AppId $testAppId -Port 55554
    $key = Get-Item -LiteralPath $testRoot -ErrorAction Stop
    try {
        Assert-True (
            $key.GetValue($testAppId) -ceq '--remote-debugging-address=127.0.0.1 --remote-debugging-port=55554'
        ) 'The temporary loopback policy was not written exactly'
    } finally {
        $key.Dispose()
    }
    Remove-WebView2DebugPolicyLease -Lease $lease
    $lease = $null
    Assert-True (!(Test-Path -LiteralPath $testRoot)) 'New temporary registry ancestors were not removed'

    $obdiumRootExisted = Test-Path -LiteralPath $obdiumRoot
    $testNamespaceExisted = Test-Path -LiteralPath $testNamespace
    New-Item -Path $testRoot -Force -ErrorAction Stop | Out-Null
    New-ItemProperty -LiteralPath $testRoot -Name 'preserve-me' -Value 'existing' `
        -PropertyType String -ErrorAction Stop | Out-Null

    $lease = New-WebView2DebugPolicyLease -RegistryPath $testRoot -AppId $testAppId -Port 55555
    Remove-WebView2DebugPolicyLease -Lease $lease
    $lease = $null
    $key = Get-Item -LiteralPath $testRoot -ErrorAction Stop
    try {
        Assert-True ($key.GetValue('preserve-me') -ceq 'existing') 'Unrelated registry data was removed'
        Assert-True (!($key.GetValueNames() -contains $testAppId)) 'The owned temporary policy remains'
    } finally {
        $key.Dispose()
    }

    New-ItemProperty -LiteralPath $testRoot -Name $testAppId -Value 'pre-existing' `
        -PropertyType String -ErrorAction Stop | Out-Null
    try {
        $null = New-WebView2DebugPolicyLease -RegistryPath $testRoot -AppId $testAppId -Port 55556
        throw 'A pre-existing policy value was overwritten'
    } catch {
        if ($_.Exception.Message -ceq 'A pre-existing policy value was overwritten') { throw }
        if ($_.Exception.Message -cne 'An existing WebView2 debug policy value will not be overwritten') { throw }
    }
    $key = Get-Item -LiteralPath $testRoot -ErrorAction Stop
    try {
        Assert-True ($key.GetValue($testAppId) -ceq 'pre-existing') 'The pre-existing policy value changed'
    } finally {
        $key.Dispose()
    }

    Remove-ItemProperty -LiteralPath $testRoot -Name $testAppId -ErrorAction Stop
    $lease = New-WebView2DebugPolicyLease -RegistryPath $testRoot -AppId $testAppId -Port 55557
    Set-ItemProperty -LiteralPath $testRoot -Name $testAppId -Value 'changed-by-another-owner' -ErrorAction Stop
    try {
        Remove-WebView2DebugPolicyLease -Lease $lease
        throw 'A policy value changed by another owner was removed'
    } catch {
        if ($_.Exception.Message -ceq 'A policy value changed by another owner was removed') { throw }
        if ($_.Exception.Message -cne 'Temporary WebView2 policy changed; preserving the current value') { throw }
    }
    $lease = $null
    $key = Get-Item -LiteralPath $testRoot -ErrorAction Stop
    try {
        Assert-True (
            $key.GetValue($testAppId) -ceq 'changed-by-another-owner'
        ) 'A policy value changed by another owner was overwritten'
    } finally {
        $key.Dispose()
    }

    $isAdministrator = [Security.Principal.WindowsPrincipal]::new(
        [Security.Principal.WindowsIdentity]::GetCurrent()
    ).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($isAdministrator) {
        $machineAppId = 'obdium-machine-policy-test'
        $lease = New-WebView2DebugPolicyLease -RegistryPath $machineTestRoot -AppId $machineAppId -Port 55558
        $key = Get-Item -LiteralPath $machineTestRoot -ErrorAction Stop
        try {
            Assert-True (
                $key.GetValue($machineAppId) -ceq '--remote-debugging-address=127.0.0.1 --remote-debugging-port=55558'
            ) 'The machine-scoped loopback policy was not written exactly'
        } finally {
            $key.Dispose()
        }
        Remove-WebView2DebugPolicyLease -Lease $lease
        $lease = $null
        Assert-True (!(Test-Path -LiteralPath $machineTestRoot)) 'New machine registry ancestors were not removed'
    } else {
        Write-Output 'Machine-hive lease test skipped because this process is not elevated'
    }

    Remove-Item -LiteralPath $testRoot -Recurse -Force -ErrorAction Stop
    Write-Output 'Temporary WebView2 debug policy ownership and cleanup passed'
} finally {
    if ($null -ne $lease) {
        Remove-WebView2DebugPolicyLease -Lease $lease
    }
    if (Test-Path -LiteralPath $testRoot) {
        Remove-Item -LiteralPath $testRoot -Recurse -Force -ErrorAction Stop
    }
    if (Test-Path -LiteralPath $machineTestRoot) {
        Remove-Item -LiteralPath $machineTestRoot -Recurse -Force -ErrorAction Stop
    }
    foreach ($path in @($testNamespace, $obdiumRoot)) {
        $wasPresent = if ($path -eq $testNamespace) { $testNamespaceExisted } else { $obdiumRootExisted }
        if (!$wasPresent -and (Test-Path -LiteralPath $path)) {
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
}
