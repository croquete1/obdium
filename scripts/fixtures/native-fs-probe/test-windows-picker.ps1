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

function Invoke-PickerButton($window, [string]$id, [string]$name) {
    $buttonCondition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
        [System.Windows.Automation.ControlType]::Button)
    # Dialog creation can precede initialization of the native controls.
    # A provider may expose an AutomationId other than Win32 IDOK/IDCANCEL.
    # Match only a unique visible enabled button with the exact expected name
    # or numeric ID; a conflicting candidate is an error, never a global click.
    for ($i = 0; $i -lt 40; $i++) {
        $buttons = @($window.FindAll($tree, $buttonCondition))
        $matches = @($buttons | Where-Object {
            $current = $_.Current
            -not $current.IsOffscreen -and $current.IsEnabled -and
                ($current.AutomationId -ceq $id -or
                 (($current.Name -replace '&', '').Trim() -ieq $name))
        })
        if ($matches.Count -gt 1) {
            throw "Ambiguous enabled native button: $name"
        }
        if ($matches.Count -eq 1) {
            $button = $matches[0]
            $current = $button.Current
            # Even a matching numeric ID must not contradict an exposed label.
            if (-not [string]::IsNullOrWhiteSpace($current.Name) -and
                (($current.Name -replace '&', '').Trim() -ine $name)) {
                throw "Unexpected native button label for $name"
            }
            Write-Output "Invoking native button: $name (AutomationId=$($current.AutomationId))"
            $pattern = $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
            $pattern.Invoke()
            return
        }
        Start-Sleep -Milliseconds 500
    }
    # Only describe controls of the identified synthetic dialog. Do not dump
    # unrelated windows, user data, edit values or filesystem contents.
    foreach ($button in $window.FindAll($tree, $buttonCondition)) {
        $current = $button.Current
        Write-Output "Picker button: name='$($current.Name)' id='$($current.AutomationId)' enabled=$($current.IsEnabled) offscreen=$($current.IsOffscreen)"
    }
    throw "No unique enabled native button: $name"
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
                Invoke-PickerButton $window '2' 'Cancel'
            } else {
                # IFileSaveDialog receives the exact default path from the real
                # production helper. Independently assert disk content in Rust.
                # Only invoke the identified native dialog's Save button.
                Invoke-PickerButton $window '1' 'Save'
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
