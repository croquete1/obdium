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

# Some IFileSaveDialog controls are native child HWNDs not exposed as
# UIA Button descendants. Restrict the fallback to the exact fixture dialog.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class FixtureDialogControls {
    private delegate bool EnumProc(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr hwnd, EnumProc callback, IntPtr data);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll")] private static extern int GetDlgCtrlID(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll", SetLastError=true)] private static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
    public static IntPtr[] Find(IntPtr dialog, uint expectedPid, int id, string label) {
        uint pid;
        GetWindowThreadProcessId(dialog, out pid);
        if (dialog == IntPtr.Zero || pid != expectedPid) throw new InvalidOperationException("Fixture dialog ownership mismatch");
        var result = new List<IntPtr>();
        EnumChildWindows(dialog, delegate(IntPtr hwnd, IntPtr data) {
            uint childPid;
            GetWindowThreadProcessId(hwnd, out childPid);
            var cls = new StringBuilder(128);
            var text = new StringBuilder(256);
            GetClassName(hwnd, cls, cls.Capacity);
            GetWindowText(hwnd, text, text.Capacity);
            if (childPid == expectedPid && cls.ToString() == "Button" &&
                GetDlgCtrlID(hwnd) == id && IsWindowVisible(hwnd) && IsWindowEnabled(hwnd) &&
                String.Equals(text.ToString().Replace("&", "").Trim(), label, StringComparison.OrdinalIgnoreCase))
                result.Add(hwnd);
            return true;
        }, IntPtr.Zero);
        return result.ToArray();
    }
    public static void Click(IntPtr hwnd) {
        if (!PostMessage(hwnd, 0x00F5, IntPtr.Zero, IntPtr.Zero))
            throw new InvalidOperationException("Native BM_CLICK dispatch failed");
    }
}
'@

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
        # UIA exposes the dialog but may omit its standard Win32 controls.
        $native = [FixtureDialogControls]::Find(
            [IntPtr]$window.Current.NativeWindowHandle,
            [uint32]$window.Current.ProcessId, [int]$id, $name)
        if ($native.Length -gt 1) { throw "Ambiguous native child button: $name" }
        if ($native.Length -eq 1) {
            Write-Output "Invoking exact Win32 child control: $name"
            [FixtureDialogControls]::Click($native[0])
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
        # Windows PowerShell/.NET Framework may lose exit status if the
        # Process object opens its handle only after the GUI process exits.
        # Acquire and retain the handle before interacting with the picker.
        $handle = $process.Handle
        if ($handle -eq [IntPtr]::Zero) { throw 'Missing native process handle' }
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
        $process.WaitForExit()
        $exitCode = $process.ExitCode
        if ($null -eq $exitCode) { throw "Missing process exit status: $phase" }
        Write-Output "Native picker process exit: $phase ($exitCode)"
        if ($exitCode -ne 0) { throw "Picker phase failed: $phase ($exitCode)" }
        if ((Get-Content -LiteralPath $marker -Raw) -cne 'PASS') {
            throw "Native picker success marker missing: $phase"
        }
        Write-Output "Actual native picker phase passed: $phase"
    } finally {
        if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}
