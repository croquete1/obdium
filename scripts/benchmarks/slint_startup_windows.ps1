# Windows-only, external observation. Never start the normal applications on a personal host.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or
    $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or $env:GITHUB_REPOSITORY -cne 'croquete1/obdium') {
    throw 'Requires a disposable hosted Windows benchmark run'
}

Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
. (Join-Path $PSScriptRoot 'windows_process.ps1')
. (Join-Path $PSScriptRoot 'windows_settings.ps1')

function Assert-PlainPath([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected linked input' }
}

function Assert-PrivateProfile {
    $roaming = [Environment]::GetFolderPath('ApplicationData')
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    if (!$roaming -or !$local -or $roaming -ne $env:APPDATA -or $local -ne $env:LOCALAPPDATA) {
        throw 'Unexpected application data root'
    }
    foreach ($directory in @($roaming, $local)) {
        Assert-PlainPath $directory
        foreach ($name in @('com.obdium.app', 'obdium')) {
            if (Test-Path -LiteralPath (Join-Path $directory $name)) { throw 'Existing application profile' }
        }
    }
    if (Get-ChildItem Env: | Where-Object Name -Match '^(OBDIUM_|WEBVIEW2_|SLINT_)') {
        throw 'Unexpected application overrides'
    }
    if (Get-Process -Name 'obdium','obdium-slint-preview' -ErrorAction SilentlyContinue) {
        throw 'Application already running'
    }
}

function Copy-CheckedFile([string]$Source, [string]$Target) {
    Assert-PlainPath $Source
    $digest = (Get-FileHash -LiteralPath $Source -Algorithm SHA256).Hash
    [IO.File]::Copy($Source, $Target, $false)
    if ((Get-FileHash -LiteralPath $Target -Algorithm SHA256).Hash -ne $digest) {
        throw 'Changed benchmark file'
    }
    return $digest
}

function New-StartupFixture {
    $root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
    $commit = git -C $root rev-parse --verify HEAD
    if ($LASTEXITCODE -or $commit -cnotmatch '^[0-9a-f]{40}$' -or $commit -cne $env:GITHUB_SHA) {
        throw 'Unexpected benchmark revision'
    }
    $release = Join-Path $env:RUNNER_TEMP 'f22-windows-release'
    $data = Join-Path $release 'data'
    New-Item -ItemType Directory -Path $release | Out-Null
    New-Item -ItemType Directory -Path $data | Out-Null
    $tauri = Join-Path $root 'backend/target/release'
    $slint = Join-Path $root 'experiments/slint-preview/target/release'
    foreach ($file in @('code-descriptions.sqlite', 'model-pids.sqlite', 'requests.json', 'vpic.sqlite.xz')) {
        $digest = Copy-CheckedFile (Join-Path $tauri "data/$file") (Join-Path $data $file)
        $source = Join-Path $root "backend/data/$file"
        if ($digest -ne (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash) {
            throw 'Unexpected bundled resource'
        }
    }
    $programs = @{}
    foreach ($app in @('slint', 'tauri')) {
        $file = if ($app -eq 'slint') { 'obdium-slint-preview.exe' } else { 'obdium.exe' }
        $folder = if ($app -eq 'slint') { $slint } else { $tauri }
        $program = Join-Path $release $file
        $digest = Copy-CheckedFile (Join-Path $folder $file) $program
        $programs[$app] = @{ Path = $program; Sha256 = $digest }
    }
    return $programs
}

function Assert-StartupCatalogue([bool]$Expected, [long]$OriginalTicks) {
    $folder = Join-Path $env:APPDATA 'com.obdium.app'
    Assert-PlainPath $folder
    $path = Join-Path $folder 'vpic.sqlite'
    if ((Test-Path -LiteralPath "$path.installing") -or
        (Test-Path -LiteralPath $path) -ne $Expected -or
        (Test-Path -LiteralPath "$path.lock") -ne $Expected) {
        throw 'Unexpected catalogue presence or installation state'
    }
    if (!$Expected) { return }
    Assert-PlainPath "$path.lock"
    Assert-PlainPath $path
    $lock = [IO.File]::Open("$path.lock", 'Open', 'Read', 'None')
    try {
        $item = Get-Item -LiteralPath $path
        if ($item.Length -ne 1453146112 -or
            ($OriginalTicks -ne 0 -and $OriginalTicks -ne $item.LastWriteTimeUtc.Ticks)) {
            throw 'Replaced or incomplete catalogue'
        }
    } finally {
        $lock.Dispose()
    }
}

function Wait-StartupExit([Diagnostics.Process]$Leader, $Snapshot) {
    if (!$Leader.CloseMainWindow() -or !$Leader.WaitForExit(6000) -or $Leader.ExitCode -ne 0) {
        throw 'Application did not close normally'
    }
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    foreach ($id in $Snapshot.Members.Keys) {
        if ($id -eq $Leader.Id) { continue }
        try {
            $process = [Diagnostics.Process]::GetProcessById($id)
        } catch [ArgumentException] {
            continue
        }
        try {
            if (!$process.HasExited -and $process.StartTime -eq $Snapshot.Members[$id].Started) {
                $remaining = [math]::Max(0L, 5000L - $deadline.ElapsedMilliseconds)
                if (!$process.WaitForExit([int]$remaining)) { throw 'Application helper still running' }
            }
        } finally {
            $process.Dispose()
        }
    }
}

function Measure-DesktopStartup {
    param([string]$App, $Program, [int]$Round, [long]$PreparedTicks)
    $legacy = $App -eq 'tauri'
    $expected = $legacy -or $Round -gt 0
    $target = if ($Round -eq 0) { 45 } else { 15 }
    if ((Get-FileHash -LiteralPath $Program.Path -Algorithm SHA256).Hash -ne $Program.Sha256) {
        throw 'Changed executable'
    }
    $start = [Diagnostics.ProcessStartInfo]::new($Program.Path)
    $start.WorkingDirectory = $env:RUNNER_TEMP
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($name in @($start.Environment.Keys)) {
        if ($name -match '^(ACTIONS_|GITHUB_|RUNNER_|CI$)|TOKEN|SECRET|PASSWORD') {
            $null = $start.Environment.Remove($name)
        }
    }
    # Snapshot before starting the timer. Bind this inventory to just
    # this launch for UIA ownership and both sides of each counter read.
    $before = Get-StartupBaseline ([Diagnostics.Process]::GetCurrentProcess().SessionId)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $leader = [Diagnostics.Process]::Start($start)
    try {
        $leader.PSObject.Properties.Add([psnoteproperty]::new('StartupBaseline', $before))
        $leader.BeginOutputReadLine()
        $leader.BeginErrorReadLine()
        $settings = Measure-Settings $leader $clock $legacy 12
        $first = Get-StartupCounters $leader $clock $target
        Assert-StartupCatalogue $expected $PreparedTicks
        $last = Get-StartupCounters $leader $clock ($target + 5)
        Assert-StartupCatalogue $expected $PreparedTicks
        $metrics = Measure-StartupCounters $first $last $target $legacy
        Wait-StartupExit $leader $last
    } finally {
        if (!$leader.HasExited) { $leader.Kill() }
        $leader.Dispose()
    }
    Assert-StartupCatalogue $expected $PreparedTicks
    if ($expected) {
        $path = Join-Path $env:APPDATA 'com.obdium.app/vpic.sqlite'
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne
            '8e9914897c888543426033276fd560038e71fa64db4623509dad5725907b4bae') {
            throw 'Unexpected catalogue hash'
        }
    }
    return [ordered]@{
        app = $App; round = $Round; sha256 = $Program.Sha256; verified_catalogue = $expected
    } + $settings + $metrics
}

Assert-PrivateProfile
$programs = New-StartupFixture
$null = Get-StartupTree ([Diagnostics.Process]::GetCurrentProcess())
$null = [Windows.Automation.AutomationElement]::RootElement
$prepared = 0L
$results = foreach ($round in 0..5) {
    $order = if ($round % 2 -eq 0) { 'slint', 'tauri' } else { 'tauri', 'slint' }
    foreach ($app in $order) {
        Write-Host "Measuring $app round $round"
        Measure-DesktopStartup $app $programs[$app] $round $prepared
    }
    if ($round -eq 0) {
        $prepared = (Get-Item -LiteralPath (Join-Path $env:APPDATA 'com.obdium.app/vpic.sqlite')).LastWriteTimeUtc.Ticks
    }
}
if ($results.Count -ne 12) { throw 'Incomplete Windows benchmark' }
foreach ($result in $results) {
    Write-Output ("OBDIUM_STARTUP " + ($result | ConvertTo-Json -Compress))
}
