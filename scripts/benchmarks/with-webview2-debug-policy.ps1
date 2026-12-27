$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (!$IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or
    $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or
    $env:GITHUB_REPOSITORY -cne 'croquete1/obdium' -or
    $env:GITHUB_SHA -cnotmatch '^[0-9a-f]{40}$') {
    throw 'Requires a disposable hosted Windows benchmark run'
}

Import-Module (Join-Path $PSScriptRoot 'webview2-debug-policy.psm1') -Force
$policyPath = 'HKLM:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'
# Hosted Windows runs elevated. WebView2 ignores HKCU overrides for elevated hosts.
# This unpackaged Win32 host has no registered AUMID; WebView2 falls back to its process executable name.
$appId = 'obdium.exe'
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$lease = $null

try {
    $listener.Start()
    $port = ([Net.IPEndPoint]$listener.LocalEndpoint).Port
    $listener.Stop()

    $lease = New-WebView2DebugPolicyLease -RegistryPath $policyPath -AppId $appId -Port $port
    $env:OBDIUM_WEBVIEW2_DEBUG_PORT = $port.ToString([Globalization.CultureInfo]::InvariantCulture)
    & node (Join-Path $PSScriptRoot 'tauri-live-chart.mjs')
    if ($LASTEXITCODE -ne 0) {
        throw "Hosted Tauri/Slint chart probe failed with exit code $LASTEXITCODE"
    }
} finally {
    Remove-Item Env:OBDIUM_WEBVIEW2_DEBUG_PORT -ErrorAction SilentlyContinue
    if ($null -ne $lease) {
        Remove-WebView2DebugPolicyLease -Lease $lease
    }
    if ($listener.Server.IsBound) { $listener.Stop() }
}
