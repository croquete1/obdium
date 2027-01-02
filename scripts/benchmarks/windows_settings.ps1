# .NET's MainWindowHandle and UIA's desktop tree can both omit an owned
# top-level window. Inspect only threads of the process we just launched.
function Find-ThreadPreview([Diagnostics.Process]$Leader, [ref]$Discovery) {
    if (!('ObdiumPreviewWindows' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
public static class ObdiumPreviewWindows {
    private delegate bool Visitor(IntPtr window, IntPtr context);
    [DllImport("user32.dll")]
    private static extern bool EnumThreadWindows(uint id, Visitor callback, IntPtr context);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint owner);
    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(IntPtr window, StringBuilder title, int size);

    public static IntPtr[] Find(Process process, out int total, out int visible) {
        int count = 0, shown = 0;
        var matches = new List<IntPtr>();
        var title = new StringBuilder(128);
        uint pid = (uint)process.Id;
        foreach (ProcessThread thread in process.Threads) {
            uint id = (uint)thread.Id;
            EnumThreadWindows(id, delegate(IntPtr window, IntPtr context) {
                uint owner;
                if (GetWindowThreadProcessId(window, out owner) != id || owner != pid) return true;
                count++;
                if (!IsWindowVisible(window)) return true;
                shown++;
                if (GetWindowText(window, title, title.Capacity) > 0 &&
                    title.ToString() == "OBDium | Slint preview") matches.Add(window);
                return matches.Count < 2;
            }, IntPtr.Zero);
            if (matches.Count > 1) break;
        }
        total = count;
        visible = shown;
        return matches.ToArray();
    }
}
'@
    }
    $Leader.Refresh()
    if ($Leader.HasExited) { throw 'Application closed before settings' }
    $total = $shown = 0
    $matchesFound = [ObdiumPreviewWindows]::Find($Leader, [ref]$total, [ref]$shown)
    $Discovery.Value = "thread-windows=$total visible=$shown titled=$($matchesFound.Length)"
    if ($matchesFound.Length -gt 1) { throw 'Ambiguous preview window' }
    if ($matchesFound.Length -eq 0) { return [IntPtr]::Zero }
    $window = Get-OwnedPreview $Leader $matchesFound[0]
    return Select-StartupHandle @($window) $Leader.Id
}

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
    if ($Leader.HasExited) { throw 'Application window changed' }
    if ($Leader.MainWindowHandle -ne $Handle) {
        if ($Control.Current.ProcessId -ne $Leader.Id) { throw 'Application window changed' }
        $null = Get-OwnedPreview $Leader $Handle
    }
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

# Winit may own more than one top-level handle. Never select by title
# across processes, and never walk other applications' descendants.
function Select-StartupHandle($Candidates, [int]$Owner) {
    $selected = [IntPtr]::Zero
    foreach ($candidate in $Candidates) {
        $info = $candidate.Current
        if ($info.ProcessId -ne $Owner -or $info.IsOffscreen) { continue }
        $number = [IntPtr]::new($info.NativeWindowHandle)
        if (!(Test-StartupWindow $number $info.Name $false)) { continue }
        if ($selected -ne [IntPtr]::Zero) { throw 'Ambiguous preview window' }
        $selected = $number
    }
    return $selected
}

function Find-PreviewHandle([int]$Owner) {
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ProcessIdProperty, $Owner)
    $windows = [Windows.Automation.AutomationElement]::RootElement.FindAll(
        [Windows.Automation.TreeScope]::Children, $condition)
    return Select-StartupHandle $windows $Owner
}

function Get-OwnedPreview($Leader, [IntPtr]$Handle) {
    $Leader.Refresh()
    if ($Leader.HasExited -or $Handle -eq [IntPtr]::Zero) { throw 'Application window changed' }
    if ($Leader.MainWindowHandle -ne $Handle -and $Leader.MainWindowTitle) {
        throw 'Application window changed'
    }
    $window = [Windows.Automation.AutomationElement]::FromHandle($Handle)
    if ($window.Current.ProcessId -ne $Leader.Id -or
        [IntPtr]::new($window.Current.NativeWindowHandle) -ne $Handle) { throw 'Unexpected window owner' }
    return $window
}

function Measure-Settings {
    param([Diagnostics.Process]$Leader, [Diagnostics.Stopwatch]$Clock, [bool]$Legacy, [int]$Deadline, [ref]$PreviewHandle)
    $button = [Windows.Automation.ControlType]::Button
    $label = if ($Legacy) { 'EXPORT PREFERENCES FOR SLINT' } else { 'Language' }
    $role = if ($Legacy) { $button } else { [Windows.Automation.ControlType]::ComboBox }
    $activated = $false
    $handle = [IntPtr]::Zero
    $visible = 0
    $alternate = $false
    $discovery = 'no-handle'
    $rescans = 0
    $nextThreadScan = 1000
    while ($Clock.Elapsed.TotalSeconds -lt $Deadline) {
        $Leader.Refresh()
        if ($Leader.HasExited) { throw 'Application closed before settings' }
        if ($handle -eq [IntPtr]::Zero -and !$Legacy -and $null -ne $PreviewHandle -and
            $Clock.Elapsed.TotalMilliseconds -ge $nextThreadScan -and !$Leader.MainWindowTitle) {
            try {
                $handle = Find-ThreadPreview $Leader ([ref]$discovery)
            } catch [Windows.Automation.ElementNotAvailableException] {
                if (++$rescans -gt 3) { throw 'Unstable settings tree' }
            }
            $nextThreadScan = $Clock.Elapsed.TotalMilliseconds + 250
            if ($handle -ne [IntPtr]::Zero) {
                $alternate = $true
                $visible = $Clock.Elapsed.TotalMilliseconds
            }
        }
        if ($handle -eq [IntPtr]::Zero) {
            $candidate = $Leader.MainWindowHandle
            if (!(Test-StartupWindow $candidate $Leader.MainWindowTitle $Legacy)) {
                if ($candidate -ne [IntPtr]::Zero) { $discovery = 'unexpected-title' }
                if (!$Legacy -and $null -ne $PreviewHandle -and !$Leader.MainWindowTitle) {
                    try {
                        $candidate = Find-PreviewHandle $Leader.Id
                    } catch [Windows.Automation.ElementNotAvailableException] {
                        if (++$rescans -gt 3) { throw 'Unstable settings tree' }
                        $candidate = [IntPtr]::Zero
                    }
                    $alternate = $candidate -ne [IntPtr]::Zero
                }
                if (!$alternate) {
                    Start-Sleep -Milliseconds 25
                    continue
                }
            }
            $handle = $candidate
            $visible = $Clock.Elapsed.TotalMilliseconds
        } elseif (!$alternate -and $Leader.MainWindowHandle -ne $handle) {
            throw 'Application window changed'
        }
        try {
            $window = if ($alternate) { Get-OwnedPreview $Leader $handle }
                else { [Windows.Automation.AutomationElement]::FromHandle($handle) }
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
            if ($null -ne $PreviewHandle) { $PreviewHandle.Value = $handle }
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
    throw "Settings observation timed out (legacy=$Legacy, window=$($visible -gt 0), invoked=$activated, discovery=$discovery, interactive=$([Environment]::UserInteractive), session=$($Leader.SessionId))"
}
