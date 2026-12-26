# Observe one action within the launched window. Never send global input.
function Find-StartupControl {
    param($Window, [string]$Label, [Windows.Automation.ControlType]$Type)
    $name = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::NameProperty, $Label,
        [Windows.Automation.PropertyConditionFlags]::IgnoreCase)
    $role = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, $Type)
    $nodes = $Window.FindAll([Windows.Automation.TreeScope]::Descendants,
        [Windows.Automation.AndCondition]::new($name, $role))
    if ($nodes.Count -gt 1) { throw 'Ambiguous settings control' }
    if ($nodes.Count -eq 1 -and $nodes[0].Current.IsEnabled -and !$nodes[0].Current.IsOffscreen) {
        return $nodes[0]
    }
}

function Assert-ControlOwner {
    param([Diagnostics.Process]$Leader, [IntPtr]$Handle, $Control)
    $Leader.Refresh()
    if ($Leader.HasExited -or $Leader.MainWindowHandle -ne $Handle) { throw 'Application window changed' }
    $owner = $Control.Current.ProcessId
    if ($owner -ne $Leader.Id) {
        $tree = Get-StartupTree $Leader
        if (!$tree.ContainsKey($owner) -or $tree[$owner].Name -ne 'msedgewebview2.exe') {
            throw 'Settings control belongs to another process'
        }
    }
}

function Test-StartupWindow {
    param([IntPtr]$Handle, [string]$Title, [bool]$Legacy)
    # Winit can briefly expose its untitled thread event target as the main window.
    $expected = if ($Legacy) { 'OBDium' } else { 'OBDium | Slint preview' }
    return $Handle -ne [IntPtr]::Zero -and $Title -ceq $expected
}

function Measure-Settings {
    param([Diagnostics.Process]$Leader, [Diagnostics.Stopwatch]$Clock, [bool]$Legacy, [int]$Deadline)
    $button = [Windows.Automation.ControlType]::Button
    $label = if ($Legacy) { 'EXPORT PREFERENCES FOR SLINT' } else { 'Language' }
    $role = if ($Legacy) { $button } else { [Windows.Automation.ControlType]::ComboBox }
    $activated = $false
    $handle = [IntPtr]::Zero
    $visible = 0
    $rescans = 0
    while ($Clock.Elapsed.TotalSeconds -lt $Deadline) {
        $Leader.Refresh()
        if ($Leader.HasExited) { throw 'Application closed before settings' }
        if ($handle -eq [IntPtr]::Zero) {
            $candidate = $Leader.MainWindowHandle
            if (!(Test-StartupWindow $candidate $Leader.MainWindowTitle $Legacy)) {
                Start-Sleep -Milliseconds 25
                continue
            }
            $handle = $candidate
            $visible = $Clock.Elapsed.TotalMilliseconds
        } elseif ($Leader.MainWindowHandle -ne $handle) {
            throw 'Application window changed'
        }
        try {
            $window = [Windows.Automation.AutomationElement]::FromHandle($handle)
            if ($window.Current.ProcessId -ne $Leader.Id) { throw 'Unexpected window owner' }
            $control = if ($activated) {
                Find-StartupControl $window $label $role
            } else {
                Find-StartupControl $window 'Settings' $button
            }
            if ($null -ne $control) {
                Assert-ControlOwner $Leader $handle $control
                if (!$activated -and (Find-StartupControl $window $label $role)) {
                    throw 'Settings already visible'
                }
            }
        } catch [Windows.Automation.ElementNotAvailableException] {
            if (++$rescans -gt 3) { throw 'Unstable settings tree' }
            Start-Sleep -Milliseconds 25
            continue
        }
        if ($null -eq $control) {
            Start-Sleep -Milliseconds 25
            continue
        }
        if ($Clock.Elapsed.TotalSeconds -ge $Deadline) { throw 'Late settings control' }
        if ($activated) {
            return [ordered]@{
                visible_ms = [math]::Round($visible, 2)
                settings_ms = [math]::Round($Clock.Elapsed.TotalMilliseconds, 2)
                uia_rescans = $rescans
            }
        }
        # The Slint navigation button can expose Toggle instead of Invoke.
        # An action failure must never re-enter the discovery retry path.
        $pattern = $null
        if ($control.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
            $pattern.Invoke()
        } elseif (!$Legacy -and $control.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
            if ($pattern.Current.ToggleState -ne [Windows.Automation.ToggleState]::Off) {
                throw 'Settings toggle was already active'
            }
            $pattern.Toggle()
        } else {
            throw 'No supported settings action'
        }
        $activated = $true
    }
    throw "Settings observation timed out (legacy=$Legacy, window=$($visible -gt 0), invoked=$activated)"
}
