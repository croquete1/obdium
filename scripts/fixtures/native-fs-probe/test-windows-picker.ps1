# Disposable hosted Windows runner only. Never attach to a user's desktop.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_OS -cne 'Windows' -or
    [string]::IsNullOrWhiteSpace($env:OBDIUM_PROBE_ROOT)) {
    throw 'An isolated Windows CI fixture is required'
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$exe = (Resolve-Path 'backend/target/release/obdium.exe').Path
$root = [System.Windows.Automation.AutomationElement]::RootElement
$tree = [System.Windows.Automation.TreeScope]::Descendants
$trueCondition = [System.Windows.Automation.Condition]::TrueCondition

function Find-Picker($process) {
    $pidCondition = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $process.Id)
    $titleCondition = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::NameProperty, 'Save as JSON')
    $condition = New-Object System.Windows.Automation.AndCondition($pidCondition, $titleCondition)
    for ($i = 0; $i -lt 60; $i++) {
        if ($process.HasExited) { throw 'Fixture exited before showing its native picker' }
        $windows = $root.FindAll($tree, $condition)
        $visible = @($windows | Where-Object {
            -not $_.Current.IsOffscreen -and
            $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Window
        })
        if ($visible.Count -eq 1) { return $visible[0] }
        if ($visible.Count -gt 1) { throw 'Ambiguous native picker window' }
        Start-Sleep -Milliseconds 500
    }
    throw 'Native save window not found in fixture process'
}

function Invoke-PickerButton($window, [string]$id) {
    $idCondition = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::AutomationIdProperty, $id)
    $typeCondition = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
        [System.Windows.Automation.ControlType]::Button)
    $condition = New-Object System.Windows.Automation.AndCondition($idCondition, $typeCondition)
    $buttons = $window.FindAll($tree, $condition)
    if ($buttons.Count -ne 1 -or -not $buttons[0].Current.IsEnabled) {
        throw "Expected one enabled native button: $id"
    }
    $pattern = $buttons[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
    $pattern.Invoke()
}

foreach ($phase in @('dialog', 'cancel', 'stale', 'dialog-restart')) {
    $marker = Join-Path $env:OBDIUM_PROBE_ROOT "result-$phase"
    if (Test-Path -LiteralPath $marker) { throw "Unexpected existing marker: $phase" }
    $env:OBDIUM_PROBE_PHASE = $phase
    $process = Start-Process -FilePath $exe -PassThru -NoNewWindow
    try {
        if ($phase -ne 'dialog-restart') {
            $window = Find-Picker $process
            if ($phase -eq 'cancel') {
                Invoke-PickerButton $window '2'
            } else {
                # IFileSaveDialog receives the exact default path from the real
                # production helper. Independently assert disk content in Rust.
                # Only invoke the identified native dialog's Save button.
                Invoke-PickerButton $window '1'
            }
        }
        if (-not $process.WaitForExit(90000)) { throw "Picker phase timed out: $phase" }
        if ($process.ExitCode -ne 0) { throw "Picker phase failed: $phase" }
        if ((Get-Content -LiteralPath $marker -Raw) -cne 'PASS') {
            throw "Native picker success marker missing: $phase"
        }
        Write-Output "Actual native picker phase passed: $phase"
    } finally {
        if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}
