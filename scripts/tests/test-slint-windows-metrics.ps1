$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot '../benchmarks/windows_process.ps1')
foreach ($scriptName in @('windows_settings', 'slint_startup_windows')) {
    $file = (Resolve-Path (Join-Path $PSScriptRoot "../benchmarks/$scriptName.ps1")).Path
    $errors = $null
    $null = [Management.Automation.Language.Parser]::ParseFile($file, [ref]$null, [ref]$errors)
    if ($errors.Count) { throw 'Invalid Windows probe syntax' }
}

. (Join-Path $PSScriptRoot '../benchmarks/windows_settings.ps1')
$window = [IntPtr]::new(1)
if ((Test-StartupWindow $window '' $false) -or
    (Test-StartupWindow $window 'OBDium' $false) -or
    (Test-StartupWindow $window 'OBDium | Slint preview' $true) -or
    (Test-StartupWindow ([IntPtr]::Zero) 'OBDium' $true) -or
    !(Test-StartupWindow $window 'OBDium | Slint preview' $false) -or
    !(Test-StartupWindow $window 'OBDium' $true)) {
    throw 'The event target or wrong window was accepted, or a supported title was rejected'
}

function Assert-Rejection([scriptblock]$Operation, [string]$Reason) {
    try { & $Operation | Out-Null } catch {
        if ($_.Exception.Message -ne $Reason) { throw }
        return
    }
    throw "Expected rejection for $Reason"
}

# Exercise both callers without inspecting other processes or sending input.
# A zero deadline must reach the observation guard, never a binding error.
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$leader = [Diagnostics.Process]::GetCurrentProcess()
try {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    foreach ($legacy in @($true, $false)) {
        $reason = "Settings observation timed out (legacy=$legacy, window=False, invoked=False, discovery=no-handle, interactive=$([Environment]::UserInteractive), session=$($leader.SessionId))"
        Assert-Rejection { Measure-Settings $leader $clock $legacy 0 } $reason
        if (!$legacy) {
            $observed = [IntPtr]::Zero
            Assert-Rejection { Measure-Settings $leader $clock $false 0 ([ref]$observed) } $reason
            if ($observed -ne [IntPtr]::Zero) { throw 'Timeout published a handle' }
        }
    }
} finally {
    $leader.Dispose()
}

function New-StartupCandidate([int]$Owner, [int]$Number, [string]$Caption, [bool]$Hidden = $false) {
    [pscustomobject]@{ Current = [pscustomobject]@{
        ProcessId = $Owner; NativeWindowHandle = $Number; Name = $Caption; IsOffscreen = $Hidden
    } }
}

$title = 'OBDium | Slint preview'
$target = New-StartupCandidate 42 21 $title
$other = @(
    New-StartupCandidate 42 11 ''
    New-StartupCandidate 13 12 $title
    New-StartupCandidate 42 13 $title $true
    New-StartupCandidate 42 0 $title
    New-StartupCandidate 42 15 'OBDium'
)
if ((Select-StartupHandle $other 42) -ne [IntPtr]::Zero -or
    (Select-StartupHandle ($other + $target) 42) -ne [IntPtr]::new(21)) {
    throw 'Window selection did not bind to the visible preview of the launched process'
}
Assert-Rejection { Select-StartupHandle @($target, (New-StartupCandidate 42 22 $title)) 42 } 'Ambiguous preview window'

$origin = [datetime]::new(2026, 12, 1)
function New-FixtureProcess([int]$Id, [int]$Parent, [int]$Seconds) {
    [pscustomobject]@{ ProcessId = $Id; ParentProcessId = $Parent; CreationDate = $origin.AddSeconds($Seconds) }
}

$rows = @(
    New-FixtureProcess 4 2 3
    New-FixtureProcess 3 1 4
    New-FixtureProcess 2 1 2
    New-FixtureProcess 8 7 0
    New-FixtureProcess 1 7 0
)
$tree = Select-StartupTree $rows 1 $origin
if ($tree.Count -ne 4 -or !$tree.ContainsKey(4) -or $tree.ContainsKey(8)) { throw 'Incorrect process membership' }
Assert-Rejection { Select-StartupTree $rows 9 $origin } 'Missing or replaced leader'
Assert-Rejection { Select-StartupTree $rows 1 ($origin.AddMilliseconds(5)) } 'Missing or replaced leader'
Assert-Rejection { Select-StartupTree ($rows + $rows[1]) 1 $origin } 'Duplicate process identity'
Assert-Rejection { Select-StartupTree ($rows + (New-FixtureProcess 7 4 3)) 1 $origin } 'Child predates its parent'
Assert-Rejection { Select-StartupTree @((New-FixtureProcess 1 1 0)) 1 $origin } 'Invalid process tree'

# A living process can keep an exited parent's PID. Only an identity
# recorded before launch can prove that this branch is unrelated.
$orphan = New-FixtureProcess 12 4 -8
$before = @{ 12 = $orphan }
$augmented = $rows + $orphan + (New-FixtureProcess 13 12 8)
$selected = Select-StartupTree $augmented 1 $origin $before
if ($selected.Count -ne 4 -or !$selected.ContainsKey(4) -or $selected.ContainsKey(13)) {
    throw 'An unrelated subtree entered startup counters'
}
foreach ($invalid in @(
    @{}
    @{ 12 = (New-FixtureProcess 12 4 -9) }
    @{ 12 = (New-FixtureProcess 12 8 -8) }
)) {
    Assert-Rejection { Select-StartupTree $augmented 1 $origin $invalid } 'Child predates its parent'
}
Assert-Rejection {
    $later = New-FixtureProcess 12 4 1
    Select-StartupTree ($rows + $later) 1 $origin @{ 12 = $later }
} 'Child predates its parent'
$replacement = New-FixtureProcess 12 4 6
$selected = Select-StartupTree ($rows + $replacement) 1 $origin $before
if (!$selected.ContainsKey(12)) { throw 'New process with reused PID was lost' }

function New-Snapshot([double]$At, [long]$Ticks) {
    [pscustomobject]@{
        At = $At
        WebViews = 2
        Working = 512MB
        PrivateBytes = 360MB
        Members = @{
            1 = @{ Started = $origin; Cpu = 15000000L }
            2 = @{ Started = $origin.AddSeconds(1); Cpu = $Ticks }
            3 = @{ Started = $origin.AddSeconds(2); Cpu = 1000000L }
        }
    }
}

$first = New-Snapshot 15.05 10000000
$last = New-Snapshot 20.05 12500000
$usage = Measure-StartupCounters $first $last 15 $true
if ($usage.processes -ne 3 -or $usage.startup_cpu_s -ne 2.6 -or $usage.idle_one_core_pct -ne 5 -or
    $usage.idle_working_set_bytes -ne 512MB -or $usage.idle_private_bytes -ne 360MB) { throw 'Wrong counters' }
Assert-Rejection { Measure-StartupCounters $first $last 15 $false } 'Unexpected WebView2 process count'
Assert-Rejection { Measure-StartupCounters $first (New-Snapshot 20.26 12500000) 15 $true } 'Sampling outside the observation window'
Assert-Rejection { Measure-StartupCounters $first (New-Snapshot 19.99 12500000) 15 $true } 'Sampling outside the observation window'
Assert-Rejection { Measure-StartupCounters $first (New-Snapshot 20.05 1) 15 $true } 'Invalid CPU counters'
$last.Members[2].Started = $origin.AddSeconds(5)
Assert-Rejection { Measure-StartupCounters $first $last 15 $true } 'Process identity changed during idle'
$last.Members.Remove(2)
Assert-Rejection { Measure-StartupCounters $first $last 15 $true } 'Different process counts'
$last.Members[7] = $first.Members[2]
Assert-Rejection { Measure-StartupCounters $first $last 15 $true } 'Process identity changed during idle'
$first.WebViews = $last.WebViews = 0
$last.Members = $first.Members = @{ 1 = $first.Members[1] }
$native = Measure-StartupCounters $first $last 15 $false
if ($native.processes -ne 1 -or $native.idle_one_core_pct -ne 0) { throw 'Unexpected idle CPU' }
Assert-Rejection { Measure-StartupCounters $first $last 15 $true } 'Unexpected WebView2 process count'
$last.Working = 0
Assert-Rejection { Measure-StartupCounters $first $last 15 $false } 'Missing memory counters'
# A real owned secondary window has no independent MainWindowHandle.
# Qualify the thread lookup with a hidden decoy and two visible matches.
Add-Type -AssemblyName System.Windows.Forms
$leader = [Diagnostics.Process]::GetCurrentProcess()
$ownerForm = [Windows.Forms.Form]::new()
$forms = @([Windows.Forms.Form]::new(), [Windows.Forms.Form]::new())
try {
    foreach ($form in $forms) {
        $form.Text = $title
        $form.ShowInTaskbar = $false
        $form.Owner = $ownerForm
        $null = $form.Handle
    }
    $diagnostic = ''
    if ((Find-ThreadPreview $leader ([ref]$diagnostic)) -ne [IntPtr]::Zero) {
        throw 'Accepted a hidden preview'
    }
    $forms[0].Show()
    [Windows.Forms.Application]::DoEvents()
    if ((Find-ThreadPreview $leader ([ref]$diagnostic)) -ne $forms[0].Handle) {
        throw "Failed to discover owned preview ($diagnostic)"
    }
    $forms[1].Show()
    [Windows.Forms.Application]::DoEvents()
    Assert-Rejection { Find-ThreadPreview $leader ([ref]$diagnostic) } 'Ambiguous preview window'
} finally {
    foreach ($form in $forms) { $form.Dispose() }
    $ownerForm.Dispose()
    $leader.Dispose()
}


Write-Output 'Windows startup counter tests passed'
