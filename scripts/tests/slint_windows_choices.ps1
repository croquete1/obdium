# Verify the actual Windows accessibility provider without global input.
param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw 'The selection test requires Windows' }
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$extraExercises = @()
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
. (Join-Path $PSScriptRoot '../benchmarks/windows_process.ps1')
. (Join-Path $PSScriptRoot '../benchmarks/windows_settings.ps1')

function New-ChoiceProfile {
    $directory = Join-Path ([IO.Path]::GetTempPath()) ('obdium-uia-' + [Guid]::NewGuid().ToString('N'))
    return (New-Item -Path $directory -ItemType Directory -ErrorAction Stop).FullName
}

function Assert-PreviewProgram($File) {
    if ($File.PSIsContainer -or $File.Name -cne 'obdium-slint-preview.exe' -or
        ($File.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected a local Slint preview binary'
    }
}

function Get-TestWindow {
    $child.Refresh()
    if ($child.HasExited) { throw 'Window changed' }
    if ($child.MainWindowHandle -ne $handle) { return Get-OwnedPreview $child $handle }
    $window = [Windows.Automation.AutomationElement]::FromHandle($handle)
    if ($window.Current.ProcessId -ne $child.Id) { throw 'Window owner changed' }
    return $window
}

function Get-TestControl([string]$Label, [Windows.Automation.ControlType]$Role,
                         [Windows.Automation.AutomationPattern]$Pattern = $null) {
    $deadline = $clock.Elapsed.TotalSeconds + 5
    do {
        $node = Find-StartupControl (Get-TestWindow) $Label $Role
        if ($node) {
            Assert-ControlOwner $child $handle $node
            if (!$Pattern) { return $node }
            # Resolve the current node on each read. A name can precede
            # pattern availability. Never repeat an action or a value write.
            $action = $null
            if ($node.TryGetCurrentPattern($Pattern, [ref]$action)) { return $action }
        }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    if ($Pattern) { throw "Unavailable $($Pattern.ProgrammaticName) for $Label" }
    throw "Unavailable control: $Label"
}

function Get-ChoiceValue([string]$Label) {
    $node = Get-TestControl $Label ([Windows.Automation.ControlType]::ComboBox)
    $pattern = $null
    if (!$node.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
        $supported = ($node.GetSupportedPatterns() | ForEach-Object { $_.ProgrammaticName }) -join ', '
        throw "Missing value pattern for $Label (available $supported)"
    }
    return $pattern
}

function Assert-Selection([string]$Label, [string]$Expected) {
    $deadline = $clock.Elapsed.TotalSeconds + 5
    do {
        $value = Get-ChoiceValue $Label
        if ($value.Current.Value -ceq $Expected) { return }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    throw "Selection did not change: $Label"
}

function Select-ListItem([string]$Label, [string]$Choice) {
    $popup = Get-TestControl $Label ([Windows.Automation.ControlType]::ComboBox) `
        ([Windows.Automation.ExpandCollapsePattern]::Pattern)
    $popup.Expand()
    $item = Get-TestControl $Choice ([Windows.Automation.ControlType]::ListItem) `
        ([Windows.Automation.SelectionItemPattern]::Pattern)
    $item.Select()
}

function Select-Section([string]$Label) {
    $toggle = Get-TestControl $Label ([Windows.Automation.ControlType]::Button) `
        ([Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::Off) {
        throw 'Unexpected navigation state'
    }
    $toggle.Toggle()
}

function Assert-DisabledPort {
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::ComboBox)
    $nodes = (Get-TestWindow).FindAll([Windows.Automation.TreeScope]::Descendants, $condition)
    $ports = @($nodes | Where-Object { $_.Current.Name -ceq 'Serial port' })
    if ($ports.Count -ne 1 -or $ports[0].Current.IsEnabled) { throw 'Port should be disabled' }
    Assert-ControlOwner $child $handle $ports[0]
    $port = $ports[0].GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    try {
        $port.SetValue('synthetic unavailable port')
        throw 'Disabled selector accepted a value'
    } catch [Windows.Automation.ElementNotEnabledException] {
        if ($port.Current.Value -ne '') { throw 'Disabled selector changed' }
    }
}

function Set-Expansion {
    param(
        [string]$Label, [string]$Next, [Windows.Automation.ControlType]$Role,
        [string]$ChildLabel, [Windows.Automation.ControlType]$ChildRole, [bool]$Expanded,
        [switch]$HideChildOnExpansion
    )
    $before = Get-TestControl $Label $Role
    $pattern = [Windows.Automation.ExpandCollapsePattern]::Pattern
    $action = $before.GetCurrentPattern($pattern)
    $state = if ($Expanded) {
        [Windows.Automation.ExpandCollapseState]::Expanded
    } else {
        [Windows.Automation.ExpandCollapseState]::Collapsed
    }
    if ($action.Current.ExpandCollapseState -eq $state) { throw "Unexpected initial state: $Label" }
    $expectChild = if ($HideChildOnExpansion) { !$Expanded } else { $Expanded }
    if ($Expanded) { $action.Expand() } else { $action.Collapse() }

    # Only the postcondition is repeatable. Never resend the actual transition.
    $deadline = $clock.Elapsed.TotalSeconds + 5
    $redundancyChecked = $false
    do {
        $window = Get-TestWindow
        try {
            $after = Find-StartupControl $window $Next $Role
            $content = Find-StartupControl $window $ChildLabel $ChildRole
            if ($after -and [bool]$content -eq $expectChild) {
                Assert-ControlOwner $child $handle $after
                if ($content) { Assert-ControlOwner $child $handle $content }
                $updated = $null
                if ($after.TryGetCurrentPattern($pattern, [ref]$updated) -and
                    $updated.Current.ExpandCollapseState -eq $state) {
                    if ($redundancyChecked) { return }
                    # The provider rejects an already satisfied request. Check
                    # both state and visible content again on a fresh snapshot.
                    try {
                        if ($Expanded) { $updated.Expand() } else { $updated.Collapse() }
                    } catch [InvalidOperationException] {
                        if ($updated.Current.ExpandCollapseState -ne $state) { throw }
                    }
                    $redundancyChecked = $true
                }
            }
        } catch [Windows.Automation.ElementNotAvailableException] {
            # A live refresh can withdraw the selected node between lookups.
            # A stale node cannot establish the state or complete the probe.
            Write-Verbose "Discarding stale expansion snapshot for $Label"
        }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    throw "Expansion state, child visibility or redundant request not verified: $Label"
}

function Assert-ExpansionEffects {
    $choices = [Windows.Automation.ControlType]::ComboBox
    $item = [Windows.Automation.ControlType]::ListItem
    $button = [Windows.Automation.ControlType]::Button
    Assert-Selection 'Language' 'English'
    Set-Expansion 'Language' 'Language' $choices 'Português (Portugal)' $item $true
    Set-Expansion 'Language' 'Language' $choices 'Português (Portugal)' $item $false
    Assert-Selection 'Language' 'English'
    if (Test-Path -LiteralPath $languagePath) { throw 'Closing the menu saved a language' }
    Set-Expansion 'Hide navigation' 'Show navigation' $button 'Diagnostics' $button $false
    Set-Expansion 'Show navigation' 'Hide navigation' $button 'Diagnostics' $button $true
    Set-Expansion 'Hide connection panel' 'Show connection panel' $button 'List serial ports' $button $false
    Set-Expansion 'Show connection panel' 'Hide connection panel' $button 'List serial ports' $button $true
    Assert-DisabledPort
    Assert-Selection 'Language' 'English'
}

function Assert-ChoiceEffects {
    trap {
        [Console]::Error.WriteLine($_.ScriptStackTrace)
        break
    }
    $buttonRole = [Windows.Automation.ControlType]::Button
    $null = Get-TestControl 'Show connection panel' $buttonRole
    foreach ($label in @('List serial ports', 'Disconnect adapter', 'Cancel operation and close session')) {
        if (Find-StartupControl (Get-TestWindow) $label $buttonRole) {
            throw "Unexpected adapter action on the idle Settings page: $label"
        }
    }
    Set-Expansion 'Show connection panel' 'Hide connection panel' $buttonRole 'List serial ports' $buttonRole $true
    Assert-DisabledPort
    Assert-ExpansionEffects
    (Get-ChoiceValue 'Language').SetValue('Português')
    # Wait for the next action to take effect before checking the invalid one.
    (Get-ChoiceValue 'Appearance').SetValue('Light')
    Assert-Selection 'Appearance' 'Light'
    Assert-Selection 'Language' 'English'
    if (Test-Path -LiteralPath $languagePath) { throw 'Invalid value was persisted' }
    Select-ListItem 'Speed unit' 'mph'
    Assert-Selection 'Speed unit' 'mph'

    Select-Section 'Diagnostics'
    $entry = Get-TestControl 'DTC to look up' ([Windows.Automation.ControlType]::Edit) `
        ([Windows.Automation.ValuePattern]::Pattern)
    $entry.SetValue('P0310')
    Invoke-MonitorButton 'Look up DTC'
    $text = [Windows.Automation.ControlType]::Text
    $null = Get-TestControl 'Cylinder 10 Misfire Detected' $text
    Select-Section 'Settings'
    Select-ListItem 'Language' 'Português (Portugal)'
    Assert-Selection 'Idioma' 'Português (Portugal)'
    Assert-Selection 'Unidade de velocidade' 'mph'
    $saved = Get-Content -LiteralPath $languagePath -Raw | ConvertFrom-Json
    if ($saved.language -cne 'portuguese_portugal') { throw 'Incorrect saved language' }
    Select-Section 'Diagnóstico'
    $null = Get-TestControl 'Cylinder 10 Misfire Detected' $text
    $deadline = $clock.Elapsed.TotalSeconds + 5
    do {
        $nodes = (Get-TestWindow).FindAll([Windows.Automation.TreeScope]::Descendants,
            [Windows.Automation.Condition]::TrueCondition)
        $notes = @($nodes | Where-Object {
            $_.Current.ProcessId -eq $child.Id -and $_.Current.Name.StartsWith('Nota técnica · Falha de combustão no cilindro 10')
        })
        if ($notes.Count -eq 1) { break }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    if ($notes.Count -ne 1) { throw 'Missing or duplicate Portuguese technical note' }

    $entry = Get-TestControl 'DTC a pesquisar' ([Windows.Automation.ControlType]::Edit) `
        ([Windows.Automation.ValuePattern]::Pattern)
    $entry.SetValue('P0407')
    Invoke-MonitorButton 'Pesquisar DTC'
    $null = Get-TestControl 'Exhaust Gas Recirculation Sensor ''B'' Circuit Low' $text
    $deadline = $clock.Elapsed.TotalSeconds + 5
    do {
        $nodes = (Get-TestWindow).FindAll([Windows.Automation.TreeScope]::Descendants,
            [Windows.Automation.Condition]::TrueCondition)
        $notes = @($nodes | Where-Object {
            $_.Current.ProcessId -eq $child.Id -and
                $_.Current.Name.StartsWith('Nota técnica · Sinal baixo no circuito do sensor B de recirculação dos gases de escape')
        })
        if ($notes.Count -eq 1) { break }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    if ($notes.Count -ne 1) { throw 'Missing or duplicate Portuguese EGR technical note' }

    Select-Section 'Definições'
    (Get-ChoiceValue 'Idioma').SetValue('English')
    Assert-Selection 'Language' 'English'
    Assert-Selection 'Speed unit' 'mph'
    $saved = Get-Content -LiteralPath $languagePath -Raw | ConvertFrom-Json
    if ($saved.language -cne 'english') { throw 'English selection was not saved' }
    if (Test-Path -LiteralPath (Join-Path $homeDir 'obdium/preferences.json')) {
        throw 'An unsaved unit edit was committed'
    }
    Assert-OfflineMonitor
    Assert-OfflineTimeline
}

function Invoke-MonitorButton([string]$Label) {
    $action = Get-TestControl $Label ([Windows.Automation.ControlType]::Button) `
        ([Windows.Automation.InvokePattern]::Pattern)
    $action.Invoke()
}

function Set-ComparisonLanes([bool]$Enabled) {
    $label = 'Separate traces on the same time axis'
    $role = [Windows.Automation.ControlType]::Button
    $pattern = [Windows.Automation.TogglePattern]::Pattern
    $expected = if ($Enabled) {
        [Windows.Automation.ToggleState]::On
    } else {
        [Windows.Automation.ToggleState]::Off
    }
    $toggle = (Get-TestControl $label $role).GetCurrentPattern($pattern)
    if ($toggle.Current.ToggleState -eq $expected) { throw 'Unexpected initial lane state' }
    $toggle.Toggle()
    $deadline = $clock.Elapsed.TotalSeconds + 5
    do {
        $state = (Get-TestControl $label $role).GetCurrentPattern($pattern)
        if ($state.Current.ToggleState -eq $expected) { return }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    throw 'The comparison layout did not change'
}

function Wait-MonitorHistory([int]$SelectedCount) {
    # All selected parameters share the first timestamp. Wait for a later
    # observation before pausing, even if a slow UIA client missed a cycle.
    $role = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Text)
    $deadline = $clock.Elapsed.TotalSeconds + 5
    do {
        $labels = (Get-TestWindow).FindAll([Windows.Automation.TreeScope]::Descendants, $role)
        foreach ($label in $labels) {
            if ($label.Current.Name -cmatch '^Completed reads ([0-9]{1,9})$') {
                Assert-ControlOwner $child $handle $label
                if (!$label.Current.IsOffscreen -and [int]$Matches[1] -gt $SelectedCount) { return }
            }
        }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    throw 'The demo did not reach a second comparison time'
}

function Assert-OfflineMonitor {
    Select-Section 'Live data'
    Invoke-MonitorButton 'Live monitor'
    Invoke-MonitorButton 'Start synthetic demo'
    Assert-Selection 'Target interval for Engine speed' '2 s'
    $buttonRole = [Windows.Automation.ControlType]::Button
    $textRole = [Windows.Automation.ControlType]::Text
    $null = Get-TestControl 'End synthetic demo' $buttonRole
    # Find-StartupControl intentionally filters disabled controls. Inspect the
    # actual UIA tree before selecting the fifth and sixth demo parameters.
    $role = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::ComboBox)
    $choices = (Get-TestWindow).FindAll([Windows.Automation.TreeScope]::Descendants, $role)
    if (@($choices | Where-Object { $_.Current.Name -ceq 'Serial port' }).Count -ne 0) {
        throw 'Offline parameter selection exposed the connection panel'
    }
    $intervals = @($choices | Where-Object { $_.Current.Name -clike 'Target interval for *' })
    $enabled = @($intervals | Where-Object { $_.Current.IsEnabled })
    if ($intervals.Count -ne 6 -or $enabled.Count -ne 4) {
        throw "Expected six intervals, four enabled. Found $($intervals.Count) with $($enabled.Count) enabled."
    }
    foreach ($interval in $intervals) {
        Assert-ControlOwner $child $handle $interval
        if ($interval.Current.IsOffscreen) { throw "Off-screen interval for $($interval.Current.Name)" }
    }
    (Get-ChoiceValue 'Target interval for Engine speed').SetValue('5 s')
    Assert-Selection 'Target interval for Engine speed' '5 s'
    Invoke-MonitorButton 'Select all'
    Assert-Selection 'Target interval for Intake air temperature' '2 s'
    Assert-Selection 'Target interval for Throttle position' '2 s'
    $null = Get-TestControl 'Clear selection' ([Windows.Automation.ControlType]::Button)
    Invoke-MonitorButton 'Start simulated monitoring'
    Assert-Selection 'Chart layout' 'Panels'
    Assert-MonitorCards
    $null = Get-TestControl 'Readings on this page' $textRole
    Set-Expansion 'Hide readings' 'Show readings' $buttonRole 'Readings on this page' $textRole $false
    Set-Expansion 'Show readings' 'Hide readings' $buttonRole 'Readings on this page' $textRole $true
    $null = Get-TestControl 'CAN 7E8 · 010C' $textRole
    Assert-Selection 'Filter displayed ECUs' 'All ECUs'
    (Get-ChoiceValue 'Chart layout').SetValue('Compare')
    Assert-Selection 'Chart layout' 'Compare'
    # Collapsing the pane must leave the chart controls and selection intact.
    Set-Expansion 'Hide readings' 'Show readings' $buttonRole 'Latest readings' $textRole $false
    Assert-Selection 'Show a single trace' 'All traces'
    Wait-MonitorHistory $intervals.Count
    Invoke-MonitorButton 'Pause and inspect'
    Set-ComparisonLanes $true
    $null = Get-TestControl 'Resume monitoring' $buttonRole
    $null = Get-TestControl 'Earlier comparison time' $buttonRole
    Assert-DisabledButton 'Later comparison time'
    Invoke-MonitorButton 'Earlier comparison time'
    Invoke-MonitorButton 'Later comparison time'
    $null = Get-TestControl 'Show readings' $buttonRole
    Set-ComparisonLanes $false
    Assert-DisabledButton 'Later comparison time'
    Invoke-MonitorButton 'Close cursor'
    $null = Get-TestControl 'Inspect readings' $buttonRole
    # Keep both the cursor and the paused session when borrowing the same
    # plot area for the difference between the two vehicle-speed sources.
    Select-ListItem 'Chart layout' '010D by ECU'
    Invoke-MonitorButton 'Inspect readings'
    Invoke-MonitorButton 'Show differences over time'
    $null = Get-TestControl 'Difference at cursor' $textRole
    $null = Get-TestControl 'Resume monitoring' $buttonRole
    Assert-DisabledButton 'Later comparison time'
    Invoke-MonitorButton 'Earlier comparison time'
    Invoke-MonitorButton 'Show both traces'
    $null = Get-TestControl 'Later comparison time' $buttonRole
    $null = Get-TestControl 'Show differences over time' $buttonRole
    Invoke-MonitorButton 'Close cursor'
    Select-ListItem 'Chart layout' 'Compare'
    Assert-Selection 'Show a single trace' 'All traces'
    Set-Expansion 'Show readings' 'Hide readings' $buttonRole 'Latest readings' $textRole $true
    Assert-Selection 'Chart layout' 'Compare'
    Invoke-MonitorButton 'Resume monitoring'
    $null = Get-TestControl 'Pause and inspect' $buttonRole
    (Get-ChoiceValue 'Show a single trace').SetValue('3 · Vehicle speed · CAN 7E9')
    Assert-Selection 'Show a single trace' '3 · Vehicle speed · CAN 7E9'
    (Get-ChoiceValue 'Filter displayed ECUs').SetValue('CAN 7E8')
    Assert-Selection 'Filter displayed ECUs' 'CAN 7E8'
    Assert-Selection 'Show a single trace' 'All traces'
    (Get-ChoiceValue 'Chart layout').SetValue('Histograms')
    Assert-Selection 'Chart layout' 'Histograms'
    (Get-ChoiceValue 'Maximum samples per trace').SetValue('15 samples')
    Assert-Selection 'Maximum samples per trace' '15 samples'
    Invoke-MonitorButton 'Pause monitoring'
    # The pause replaces the live grid. Resolve the chart link only
    # after the paused controls have been published by the provider.
    $null = Get-TestControl 'Resume monitoring' $buttonRole
    Invoke-MonitorButton 'Open chart for Engine speed from CAN 7E8'
    $null = Get-TestControl 'Interval in RPM' $textRole
    Invoke-MonitorButton 'Return to the chart grid'
    Invoke-MonitorButton 'Expand Engine speed from CAN 7E8'
    $null = Get-TestControl 'Interval in RPM' $textRole
    $null = Get-TestControl 'Share' $textRole
    (Get-ChoiceValue 'Monitor export format').SetValue('JSON')
    Assert-Selection 'Monitor export format' 'JSON'
    Set-Expansion 'Enlarge the chart area' 'Restore chart controls' $buttonRole `
        'Chart layout' ([Windows.Automation.ControlType]::ComboBox) $true -HideChildOnExpansion
    $null = Get-TestControl 'Resume monitoring' $buttonRole
    $null = Get-TestControl 'Stop monitoring' $buttonRole
    $null = Get-TestControl 'Interval in RPM' $textRole
    foreach ($name in @('Chart layout', 'Maximum samples per trace', 'Monitor export format')) {
        $node = Find-StartupControl (Get-TestWindow) $name ([Windows.Automation.ControlType]::ComboBox)
        if ($node -and $node.Current.IsEnabled) { throw "A hidden chart selector is still active: $name" }
    }
    Set-Expansion 'Restore chart controls' 'Enlarge the chart area' $buttonRole `
        'Chart layout' ([Windows.Automation.ControlType]::ComboBox) $false -HideChildOnExpansion
    Assert-Selection 'Monitor export format' 'JSON'
    (Get-ChoiceValue 'Monitor export format').SetValue('CSV')
    Assert-Selection 'Filter displayed ECUs' 'CAN 7E8'
    Assert-Selection 'Chart layout' 'Histograms'
    Assert-Selection 'Maximum samples per trace' '15 samples'
    $null = Get-TestControl 'Return to the chart grid' $buttonRole
    (Get-ChoiceValue 'Chart layout').SetValue('Panels')
    Assert-Selection 'Chart layout' 'Panels'
    $null = Get-TestControl 'Minimum' $textRole
    $null = Get-TestControl 'Mean' $textRole
    $null = Get-TestControl 'Maximum' $textRole
    $null = Get-TestControl 'Return to the chart grid' $buttonRole
    (Get-ChoiceValue 'Chart layout').SetValue('Histograms')
    Assert-Selection 'Chart layout' 'Histograms'
    $null = Get-TestControl 'Interval in RPM' $textRole
    $null = Get-TestControl 'Return to the chart grid' $buttonRole
    Assert-Selection 'Monitor export format' 'CSV'
    $null = Get-TestControl 'Current chart only' ([Windows.Automation.ControlType]::CheckBox)
    foreach ($format in @('JSON', 'TXT', 'PNG', 'CSV')) {
        (Get-ChoiceValue 'Monitor export format').SetValue($format)
        Assert-Selection 'Monitor export format' $format
        $label = if ($format -eq 'PNG') { 'Save chart' } else { 'Save readings' }
        $button = Get-TestControl $label ([Windows.Automation.ControlType]::Button)
        if (!$button.Current.IsEnabled) { throw "Unavailable monitor export action for $format" }
    }
    Invoke-MonitorButton 'Return to the chart grid'
    $null = Get-TestControl 'Expand Engine speed from CAN 7E8' $buttonRole
    Invoke-MonitorButton 'Resume monitoring'
    Invoke-MonitorButton 'Single read'
    Invoke-MonitorButton 'Live monitor'
    # Closing the monitor pauses it, and returning must not resume it.
    $null = Get-TestControl 'Resume monitoring' ([Windows.Automation.ControlType]::Button)
    Invoke-MonitorButton 'Stop monitoring'
    Invoke-MonitorButton 'New selection'
    Invoke-MonitorButton 'End synthetic demo'
    $null = Get-TestControl 'Start synthetic demo' ([Windows.Automation.ControlType]::Button)
    $null = Get-TestControl 'List serial ports' $buttonRole
    Invoke-MonitorButton 'Single read'
}

function Assert-DisabledButton([string]$Label) {
    $name = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::NameProperty, $Label)
    $role = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button)
    $condition = [Windows.Automation.AndCondition]::new($name, $role)
    # UIA may publish the new cursor text before the associated button
    # state. Require the complete state within the same bound as Get-TestControl.
    $deadline = $clock.Elapsed.TotalSeconds + 5
    do {
        $buttons = (Get-TestWindow).FindAll([Windows.Automation.TreeScope]::Descendants, $condition)
        if ($buttons.Count -eq 1) {
            Assert-ControlOwner $child $handle $buttons[0]
            $state = $buttons[0].Current
            if (!$state.IsEnabled -and !$state.IsOffscreen) { return }
        }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    throw "Expected one visible disabled button for $Label (found $($buttons.Count))"
}

function Set-CardFilter([string]$Query, [string]$Count) {
    $label = 'Search all cards by parameter, PID or ECU'
    $inputBox = Get-TestControl $label ([Windows.Automation.ControlType]::Edit)
    $inputBox.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($Query)
    $null = Get-TestControl $Count ([Windows.Automation.ControlType]::Text)
}

function Assert-CardChanges {
    $label = 'Changes in read order'
    $button = [Windows.Automation.ControlType]::Button
    $toggle = [Windows.Automation.TogglePattern]::Pattern
    $control = (Get-TestControl $label $button).GetCurrentPattern($toggle)
    if ($control.Current.ToggleState -ne [Windows.Automation.ToggleState]::Off) {
        throw 'Card changes should be opt-in'
    }
    $control.Toggle()
    $guide = 'Adjacent readings · ↑ Rise · ↓ Fall · Shading = missing pair · Diamond = largest change · ↕ Shared scale for matching PID and unit'
    $null = Get-TestControl $guide ([Windows.Automation.ControlType]::Text)
    $control = (Get-TestControl $label $button).GetCurrentPattern($toggle)
    if ($control.Current.ToggleState -ne [Windows.Automation.ToggleState]::On) {
        throw 'Change chart did not expose its selected state'
    }
    $control.Toggle()
}

function Assert-MonitorCards {
    $button = [Windows.Automation.ControlType]::Button
    Select-ListItem 'Chart layout' 'Cards'
    $null = Get-TestControl '7 of 7 cards' ([Windows.Automation.ControlType]::Text)
    Assert-CardChanges
    Invoke-MonitorButton 'Next cards'
    $last = 'Intake air temperature · CAN 7E8 · 010F'
    $toggle = [Windows.Automation.TogglePattern]::Pattern
    (Get-TestControl "Priority · $last" $button).GetCurrentPattern($toggle).Toggle()
    $null = Get-TestControl 'Page 1 of 2' ([Windows.Automation.ControlType]::Text)
    (Get-TestControl 'Show only priority cards' $button).GetCurrentPattern($toggle).Toggle()
    $null = Get-TestControl '1 of 7 cards' ([Windows.Automation.ControlType]::Text)
    $state = (Get-TestControl "Priority · $last" $button).GetCurrentPattern($toggle)
    if ($state.Current.ToggleState -ne [Windows.Automation.ToggleState]::On) {
        throw 'Priority did not follow the original parameter'
    }
    $state.Toggle()
    $null = Get-TestControl '0 of 7 cards' ([Windows.Automation.ControlType]::Text)
    (Get-TestControl 'Show only priority cards' $button).GetCurrentPattern($toggle).Toggle()
    $null = Get-TestControl '7 of 7 cards' ([Windows.Automation.ControlType]::Text)
    Invoke-MonitorButton 'Back to charts'
    Assert-Selection 'Chart layout' 'Panels'
}

function Assert-RecordingCards {
    $button = [Windows.Automation.ControlType]::Button
    $textRole = [Windows.Automation.ControlType]::Text
    $speed = 'Vehicle speed · CAN 7E9 · 010D'
    $toggle = [Windows.Automation.TogglePattern]::Pattern
    (Get-ChoiceValue 'Chart layout').SetValue('Cards')
    Set-CardFilter '7e9' '1 of 6 cards'
    Assert-CardChanges
    $hold = (Get-TestControl "Hold · $speed" $button).GetCurrentPattern($toggle)
    $hold.Toggle()
    $null = Get-TestControl "Release · $speed" $button
    Invoke-MonitorButton 'Next instant'
    $null = Get-TestControl 'Instant 3 of 29' $textRole
    $state = (Get-TestControl "Release · $speed" $button).GetCurrentPattern($toggle)
    if ($state.Current.ToggleState -ne [Windows.Automation.ToggleState]::On) {
        throw 'Advancing the player unexpectedly released a different ECU'
    }
    Invoke-MonitorButton 'Open current chart · Vehicle speed · CAN 7E9 · 010D'
    $null = Get-TestControl 'Return to the chart grid' $button
    $null = Get-TestControl 'Instant 3 of 29' $textRole
    Invoke-MonitorButton 'Return to the chart grid'
    # Re-open after the recorded gap. Inspecting its bar must not seek the file.
    foreach ($instant in 4..8) {
        Invoke-MonitorButton 'Next instant'
        $null = Get-TestControl "Instant $instant of 29" $textRole
    }
    Select-ListItem 'Chart layout' 'Cards'
    (Get-TestControl "Release · $speed" $button).GetCurrentPattern($toggle).Toggle()
    (Get-TestControl "Hold · $speed" $button).GetCurrentPattern($toggle).Toggle()
    (Get-TestControl 'Changes in read order' $button).GetCurrentPattern($toggle).Toggle()
    $inspector = Get-TestControl "Inspect changes · $speed" ([Windows.Automation.ControlType]::Slider)
    $range = $inspector.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    if ($range.Current.IsReadOnly -or $range.Current.Minimum -ne 1 -or $range.Current.Maximum -ne 7) {
        throw 'Expected all seven adjacent slots including the missing response'
    }
    if ($range.Current.Value -ne 5) { throw 'Expected the greatest change at pair five' }
    $null = Get-TestControl '#5   26 → 39 km/h · Δ 13 · 2 s' $textRole
    $null = Get-TestControl 'File time 8–10 s' $textRole
    $range.SetValue(1)
    $null = Get-TestControl '#1   0 → 0 km/h · Δ 0 · 2 s' $textRole
    $null = Get-TestControl 'File time 0–2 s' $textRole
    $range.SetValue(6)
    $null = Get-TestControl '#6   No adjacent pair' $textRole
    $range.SetValue(7)
    $null = Get-TestControl '#7   No adjacent pair' $textRole
    $null = Get-TestControl 'Instant 8 of 29' $textRole
    Invoke-MonitorButton 'Back to charts'
    Invoke-MonitorButton 'Start'
    Select-ListItem 'Chart layout' 'Cards'
    $null = Get-TestControl "Hold · $speed" $button
    Assert-DisabledButton 'Release all held cards'
    Invoke-MonitorButton 'Clear card search'
    $null = Get-TestControl '6 of 6 cards' $textRole
    Invoke-MonitorButton 'Back to charts'
    Invoke-MonitorButton 'Next instant'
    $null = Get-TestControl 'Instant 2 of 29' $textRole
}

function Assert-RecordingMap {
    $textRole = [Windows.Automation.ControlType]::Text
    $buttonRole = [Windows.Automation.ControlType]::Button
    $slider = [Windows.Automation.ControlType]::Slider
    Invoke-MonitorButton 'File map'
    $null = Get-TestControl 'Paused · 00:00.000' $textRole
    $name = 'Inspect the entire recording · Instant 1 of 29 · 0 s'
    $marker = Get-TestControl $name $slider
    $range = $marker.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    if ($range.Current.IsReadOnly -or $range.Current.Minimum -ne 1 -or $range.Current.Maximum -ne 29) {
        throw 'Expected an interactive marker over all 29 recorded instants'
    }
    $range.SetValue(7)
    Invoke-MonitorButton 'Expand Vehicle speed from CAN 7E9 · 010D · No reply'
    $null = Get-TestControl 'Inspect the entire recording · Instant 7 of 29 · 12 s · CAN 7E9 · 010D' $slider
    Invoke-MonitorButton 'Go to maximum · 46 s'
    $null = Get-TestControl 'Cursor · 46 s' $textRole
    Assert-DisabledButton 'Go to maximum · 46 s'
    $null = Get-TestControl 'Paused · 00:00.000' $textRole
    Invoke-MonitorButton 'Go to minimum · 34 s'
    $null = Get-TestControl 'Cursor · 34 s' $textRole
    Invoke-MonitorButton 'Back to plot'
    $null = Get-TestControl 'Instant 1 of 29' $textRole
    Invoke-MonitorButton 'File map'
    Invoke-MonitorButton 'Before next gap'
    $null = Get-TestControl 'Go to instant · 10 s' $buttonRole
    Invoke-MonitorButton 'Go to instant · 10 s'
    $null = Get-TestControl 'Instant 6 of 29' $textRole
    $null = Get-TestControl 'Play' $buttonRole
    Invoke-MonitorButton 'Start'
    $null = Get-TestControl 'Instant 1 of 29' $textRole
}

function Assert-OfflineTimeline {
    $buttonRole = [Windows.Automation.ControlType]::Button
    $textRole = [Windows.Automation.ControlType]::Text
    Select-Section 'Offline recordings'
    Invoke-MonitorButton 'Monitor timeline…'
    $null = Get-TestControl 'Open monitor JSON…' $buttonRole
    Invoke-MonitorButton 'Try an example'
    $null = Get-TestControl 'SIMULATED · Offline example' $textRole
    $null = Get-TestControl 'Instant 1 of 29' $textRole
    Assert-DisabledButton 'Previous instant'
    Assert-RecordingMap
    Invoke-MonitorButton 'Next instant'
    $null = Get-TestControl 'Instant 2 of 29' $textRole
    Assert-RecordingCards
    Invoke-MonitorButton 'Previous instant'
    $null = Get-TestControl 'Instant 1 of 29' $textRole
    $slider = Get-TestControl 'Playback position' ([Windows.Automation.ControlType]::Slider)
    $range = $slider.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    if ($range.Current.IsReadOnly) { throw 'Playback slider is read-only' }
    $range.SetValue(5000)
    $null = Get-TestControl 'Instant 15 of 29' $textRole
    # On a 28 s playhead, one sample back is at 26 s in the recording.
    Invoke-MonitorButton 'Move cursor back one position'
    $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
    $null = Get-TestControl 'Engine speed · CAN 7E8 · Selected reading · 1430.25 RPM' $textRole
    $null = Get-TestControl 'Engine speed · CAN 7E8 · Latest · 1120.25 RPM · Read at 28 s' $textRole
    $null = Get-TestControl 'Engine speed · CAN 7E8 · Cursor · #14 of 15' $textRole
    Invoke-MonitorButton 'Expand Engine speed from CAN 7E8'
    $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
    $null = Get-TestControl '#1 · 0 s · 810.25 RPM' $textRole
    Set-Expansion 'Enlarge the chart area' 'Restore chart controls' $buttonRole `
        'Chart layout' ([Windows.Automation.ControlType]::ComboBox) $true -HideChildOnExpansion
    $null = Get-TestControl 'Play' $buttonRole
    $null = Get-TestControl 'Instant 15 of 29' $textRole
    $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
    Set-Expansion 'Restore chart controls' 'Enlarge the chart area' $buttonRole `
        'Chart layout' ([Windows.Automation.ControlType]::ComboBox) $false -HideChildOnExpansion
    $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
    foreach ($shape in @('Histograms', 'Panels')) {
        Select-ListItem 'Chart layout' $shape
        Assert-Selection 'Chart layout' $shape
        $null = Get-TestControl 'Return to the chart grid' $buttonRole
        $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
        $null = Get-TestControl 'Instant 15 of 29' $textRole
        if ($shape -eq 'Histograms') {
            # The first interval contains samples at 0, 2 and 28 s. Changing
            # bars must never advance the recording to a later instant.
            Invoke-MonitorButton 'Engine speed · CAN 7E8 · Show cumulative percentages'
            $null = Get-TestControl 'Engine speed · CAN 7E8 · Show interval counts' ([Windows.Automation.ControlType]::Button)
            $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
            Invoke-MonitorButton 'Engine speed · CAN 7E8 · Accumulate from maximum'
            $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
            Invoke-MonitorButton 'Engine speed · CAN 7E8 · Accumulate from minimum'
            Invoke-MonitorButton 'Engine speed · CAN 7E8 · Show interval counts'
            Invoke-MonitorButton 'Engine speed · CAN 7E8 · Reading order'
            $null = Get-TestControl 'Engine speed · CAN 7E8 · Reading order · 1430.25 RPM' ([Windows.Automation.ControlType]::Slider)
            $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
            Invoke-MonitorButton 'Engine speed · CAN 7E8 · Histogram'
            $null = Get-TestControl 'Instant 15 of 29' $textRole
            $bins = Get-TestControl 'Histogram for Engine speed from CAN 7E8' ([Windows.Automation.ControlType]::Slider)
            $intervals = $bins.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
            if ($intervals.Current.IsReadOnly -or $intervals.Current.Value -ne 2 -or
                $intervals.Current.Minimum -ne 0 -or $intervals.Current.Maximum -ne 6) {
                throw 'Unexpected RPM interval selection or bounds'
            }
            $table = Get-TestControl 'Interval table for Engine speed from CAN 7E8' ([Windows.Automation.ControlType]::Slider)
            $rows = $table.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
            if ($rows.Current.IsReadOnly -or $rows.Current.Value -ne 2 -or
                $rows.Current.Minimum -ne 0 -or $rows.Current.Maximum -ne 6) {
                throw 'Unexpected RPM table selection or bounds'
            }
            $intervals.SetValue(1)
            $null = Get-TestControl 'Cursor at 28 s · 1120.25 RPM' $textRole
            if ($rows.Current.Value -ne 1) { throw 'Bar selection did not reach the interval table' }
            $null = Get-TestControl 'Engine speed · CAN 7E8 · Selected reading · 1120.25 RPM' $textRole
            $intervals.SetValue(1)
            $null = Get-TestControl 'Cursor at 2 s · 920.25 RPM' $textRole
            $null = Get-TestControl 'Engine speed · CAN 7E8 · Selected reading · 920.25 RPM' $textRole
            $null = Get-TestControl 'Engine speed · CAN 7E8 · Latest · 1120.25 RPM · Read at 28 s' $textRole
            $intervals.SetValue(1)
            $null = Get-TestControl 'Cursor at 0 s · 810.25 RPM' $textRole
            $intervals.SetValue(2)
            $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
            $null = Get-TestControl 'Instant 15 of 29' $textRole
            $rows.SetValue(1)
            $null = Get-TestControl 'Cursor at 28 s · 1120.25 RPM' $textRole
            $rows.SetValue(1)
            $null = Get-TestControl 'Cursor at 2 s · 920.25 RPM' $textRole
            $null = Get-TestControl 'Engine speed · CAN 7E8 · Selected reading · 920.25 RPM' $textRole
            $null = Get-TestControl 'Engine speed · CAN 7E8 · Latest · 1120.25 RPM · Read at 28 s' $textRole
            $medianLabel = 'Engine speed · CAN 7E8 · Go to observed percentile P50 · 1840.25 RPM'
            $medianButton = Get-TestControl $medianLabel $buttonRole
            $medianId = $medianButton.GetRuntimeId()
            $intervals.SetValue(1)
            $null = Get-TestControl 'Cursor at 0 s · 810.25 RPM' $textRole
            # The histogram and table share one cursor. Check both projections
            # before invoking the percentile on the newly rendered histogram.
            $null = Get-TestControl 'Engine speed · CAN 7E8 · Selected reading · 810.25 RPM' $textRole
            if ($intervals.Current.Value -ne 1 -or $rows.Current.Value -ne 1) {
                throw 'Histogram and table disagree before percentile selection'
            }
            $currentMedian = Get-TestControl $medianLabel $buttonRole
            if (![Windows.Automation.Automation]::Compare($medianId, $currentMedian.GetRuntimeId())) {
                throw 'Changing histogram intervals replaced the percentile button'
            }
            $medianButton.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
            try {
                $null = Get-TestControl 'Cursor at 18 s · 1840.25 RPM' $textRole
                $null = Get-TestControl 'Engine speed · CAN 7E8 · Selected reading · 1840.25 RPM' $textRole
                $null = Get-TestControl 'Instant 15 of 29' $textRole
            } catch {
                $nodes = (Get-TestWindow).FindAll([Windows.Automation.TreeScope]::Descendants,
                    [Windows.Automation.Condition]::TrueCondition)
                foreach ($node in $nodes) {
                    if ($node.Current.Name -cmatch '^Cursor at [0-9.]+ s · [0-9.]+ RPM$') {
                        Assert-ControlOwner $child $handle $node
                        [Console]::Error.WriteLine("Synthetic P50: $($node.Current.Name), offscreen=$($node.Current.IsOffscreen)")
                    }
                }
                [Console]::Error.WriteLine("Synthetic interval: bar=$($intervals.Current.Value) row=$($rows.Current.Value)")
                throw
            }
            $rows.SetValue(2)
            $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
            if ($intervals.Current.Value -ne 2) { throw 'Interval selection did not reach the bars' }
            $null = Get-TestControl 'Instant 15 of 29' $textRole
        }
    }
    Invoke-MonitorButton 'Return to the chart grid'
    $null = Get-TestControl 'Cursor at 26 s · 1430.25 RPM' $textRole
    $null = Get-TestControl 'Instant 15 of 29' $textRole
    Invoke-MonitorButton 'Move cursor towards the latest reading'
    Select-ListItem 'Chart layout' '010D by ECU'
    Assert-Selection 'Chart layout' '010D by ECU'
    Assert-Selection 'Filter displayed ECUs' 'All ECUs'
    Invoke-MonitorButton 'Inspect readings'
    $null = Get-TestControl 'Cursor · 28 s' $textRole
    $null = Get-TestControl 'Difference at cursor' $textRole
    $null = Get-TestControl 'Difference at cursor · CAN 7E8 minus CAN 7E9' $textRole
    $null = Get-TestControl '2 km/h' $textRole
    $null = Get-TestControl 'Instant 15 of 29' $textRole
    Assert-DisabledButton 'Later instant without a unique pair'
    Invoke-MonitorButton 'Earlier instant without a unique pair'
    $null = Get-TestControl 'Cursor · 12 s' $textRole
    $null = Get-TestControl 'No unique pair at this instant' $textRole
    Invoke-MonitorButton 'Show reading coverage by ECU'
    $null = Get-TestControl '12 s · CAN 7E8 · One reading / CAN 7E9 · No sample' $textRole
    $null = Get-TestControl 'Instant 15 of 29' $textRole
    Invoke-MonitorButton 'Show differences'
    $null = Get-TestControl 'Cursor · 12 s' $textRole
    $null = Get-TestControl 'Instant 15 of 29' $textRole
    Assert-DisabledButton 'Earlier instant without a unique pair'
    Assert-DisabledButton 'Later instant without a unique pair'
    Invoke-MonitorButton 'Later comparison time'
    $null = Get-TestControl 'Cursor · 14 s' $textRole
    $null = Get-TestControl 'Instant 15 of 29' $textRole
    Invoke-MonitorButton 'Largest absolute difference · 2 km/h'
    $null = Get-TestControl 'Cursor · 4 s' $textRole
    $null = Get-TestControl 'Instant 15 of 29' $textRole
    $null = Get-TestControl '2 km/h' $textRole
    Invoke-MonitorButton 'Close cursor'
    Select-ListItem 'Chart layout' 'Panels'
    Assert-Selection 'Chart layout' 'Panels'
    Assert-Selection 'Playback speed' '1×'
    Select-ListItem 'Playback speed' '0.5×'
    Assert-Selection 'Playback speed' '0.5×'
    Invoke-MonitorButton 'Play'
    Invoke-MonitorButton 'Pause'
    Select-ListItem 'Chart layout' 'Compare'
    Assert-Selection 'Show a single trace' 'All traces'
    # Seek the recording to a known time after the playback exercise.
    # Moving the comparison cursor must not seek the recording itself.
    (Get-TestControl 'Playback position' ([Windows.Automation.ControlType]::Slider)).GetCurrentPattern(
        [Windows.Automation.RangeValuePattern]::Pattern).SetValue(2500)
    $null = Get-TestControl 'Instant 8 of 29' $textRole
    Set-ComparisonLanes $true
    Invoke-MonitorButton 'Inspect readings'
    $null = Get-TestControl 'Cursor · 14 s' $textRole
    Assert-DisabledButton 'Later comparison time'
    $start = Get-TestControl 'Start' $buttonRole
    $end = Get-TestControl 'End' $buttonRole
    if ([Math]::Min($start.Current.BoundingRectangle.Width, $end.Current.BoundingRectangle.Width) -lt 60) {
        throw 'Full timeline edge labels lack space'
    }
    $pinLabel = 'Pin cursor time as reference A'
    $reference = 'Clear time reference · A 14 s · Δt '
    $toggle = [Windows.Automation.TogglePattern]::Pattern
    $button = Get-TestControl $pinLabel $buttonRole
    if ($button.GetCurrentPattern($toggle).Current.ToggleState -ne [Windows.Automation.ToggleState]::Off) {
        throw 'The playback cursor unexpectedly started with a reference'
    }
    $button.GetCurrentPattern($toggle).Toggle()
    $null = Get-TestControl ($reference + '0 s') $buttonRole
    Invoke-MonitorButton 'Earlier comparison time'
    $null = Get-TestControl 'Cursor · 12 s' $textRole
    $clear = Get-TestControl ($reference + '2 s') $buttonRole
    if ($clear.GetCurrentPattern($toggle).Current.ToggleState -ne [Windows.Automation.ToggleState]::On) {
        throw 'Stepping lost the playback reference'
    }
    $interval = 'Show interval statistics · A 14 s · Δt 2 s'
    $open = (Get-TestControl $interval $buttonRole).GetCurrentPattern($toggle)
    if ($open.Current.ToggleState -ne [Windows.Automation.ToggleState]::Off) {
        throw 'A pinned comparison must start with the traces visible'
    }
    $open.Toggle()
    $back = 'Show lanes · A 14 s · Δt 2 s'
    $null = Get-TestControl $back $buttonRole
    # The second source has no observation at 12 s. Both sources keep
    # their own count, arithmetic mean and gap evidence, in reverse order.
    $null = Get-TestControl 'Vehicle speed · CAN 7E8 · 010D · Min 54 · Mean 57 · Max 60 km/h · Samples 2 · Marked gaps 0' $textRole
    $null = Get-TestControl 'Vehicle speed · CAN 7E9 · 010D · Min 58 · Mean 58 · Max 58 km/h · Samples 1 · Marked gaps 1' $textRole
    $null = Get-TestControl 'Instant 8 of 29' $textRole
    Invoke-MonitorButton 'Inspect interval for Vehicle speed from CAN 7E9'
    $null = Get-TestControl 'Min 58 · Last occurrence at 14 s' $textRole
    $null = Get-TestControl 'Max 58 · Last occurrence at 14 s' $textRole
    $null = Get-TestControl 'Sample mean 58' $textRole
    $null = Get-TestControl 'Cursor · No sample' $textRole
    $null = Get-TestControl 'No pair' $textRole
    $probeLabel = 'Inspect interval samples · 3 · CAN 7E9 · 010D · km/h · '
    $sliderRole = [Windows.Automation.ControlType]::Slider
    $first = $probeLabel + '1/2 · Gap between 10 s and 14 s'
    $last = $probeLabel + '2/2 · 14 s · 58 km/h'
    $probe = (Get-TestControl $last $sliderRole).GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    if ($probe.Current.IsReadOnly -or $probe.Current.Minimum -ne 1 -or $probe.Current.Maximum -ne 2) {
        throw 'Expected one bounded interruption and one observation'
    }
    $probe.SetValue(1)
    $probe = (Get-TestControl $first $sliderRole).GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    if ($probe.Current.Value -ne 1) { throw 'The marked gap was skipped' }
    $probe.SetValue(2)
    $null = Get-TestControl $last $sliderRole
    $null = Get-TestControl 'Instant 8 of 29' $textRole
    $null = Get-TestControl $back $buttonRole
    Invoke-MonitorButton 'Previous series'
    $null = Get-TestControl 'Min 54 · Last occurrence at 12 s' $textRole
    $null = Get-TestControl 'Max 60 · Last occurrence at 14 s' $textRole
    $null = Get-TestControl 'Sample mean 57' $textRole
    $null = Get-TestControl 'Δ -6 km/h' $textRole
    Invoke-MonitorButton 'Next series'
    $null = Get-TestControl 'Sample mean 58' $textRole
    $null = Get-TestControl 'Instant 8 of 29' $textRole
    Invoke-MonitorButton 'Back to interval table'
    $null = Get-TestControl 'Vehicle speed · CAN 7E9 · 010D · Min 58 · Mean 58 · Max 58 km/h · Samples 1 · Marked gaps 1' $textRole
    $close = (Get-TestControl $back $buttonRole).GetCurrentPattern($toggle)
    if ($close.Current.ToggleState -ne [Windows.Automation.ToggleState]::On) {
        throw 'The interval table was not reported as active'
    }
    $close.Toggle()
    $null = Get-TestControl $interval $buttonRole
    $null = Get-TestControl 'Cursor · 12 s' $textRole
    (Get-TestControl ($reference + '2 s') $buttonRole).GetCurrentPattern($toggle).Toggle()
    $null = Get-TestControl $pinLabel $buttonRole
    $null = Get-TestControl 'Instant 8 of 29' $textRole
    Set-ComparisonLanes $false
    $null = Get-TestControl 'Cursor · 12 s' $textRole
    $null = Get-TestControl 'Instant 8 of 29' $textRole
    Invoke-MonitorButton 'Later comparison time'
    $null = Get-TestControl 'Cursor · 14 s' $textRole
    Invoke-MonitorButton 'Close cursor'
    $null = Get-TestControl 'Inspect readings' $buttonRole
    Select-ListItem 'Filter displayed ECUs' 'CAN 7E9'
    Assert-Selection 'Filter displayed ECUs' 'CAN 7E9'
    Invoke-MonitorButton 'End'
    $null = Get-TestControl 'Instant 29 of 29' $textRole
    Assert-DisabledButton 'Next instant'
    Invoke-MonitorButton 'Replay'
    $null = Get-TestControl 'Pause' $buttonRole
    Invoke-MonitorButton 'Prepare copy…'
    $null = Get-TestControl 'Save copy…' $buttonRole
    Invoke-MonitorButton 'Cancel'
    $null = Get-TestControl 'Play' $buttonRole
    Invoke-MonitorButton 'Recordings'
    $null = Get-TestControl 'Import request recording…' $buttonRole
    Invoke-MonitorButton 'Return to timeline'
    Assert-Selection 'Filter displayed ECUs' 'CAN 7E9'
    Invoke-MonitorButton 'Close example'
    $null = Get-TestControl 'Try an example' $buttonRole
    Invoke-MonitorButton 'Recordings'
    $null = Get-TestControl 'Monitor timeline…' $buttonRole
    if (Find-StartupControl (Get-TestWindow) 'List serial ports' $buttonRole) {
        throw 'Adapter controls remained in the disconnected recording view'
    }
    Select-Section 'Live data'
    $null = Get-TestControl 'List serial ports' $buttonRole
}

$program = Get-Item -LiteralPath $Executable
Assert-PreviewProgram $program
$start = [Diagnostics.ProcessStartInfo]::new($program.FullName)
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$start.Environment.Clear()
foreach ($key in 'PATH','SystemDrive','SystemRoot','windir','ComSpec','PATHEXT','PROCESSOR_ARCHITECTURE','NUMBER_OF_PROCESSORS') {
    $start.Environment[$key] = [Environment]::GetEnvironmentVariable($key)
}
$packaged = $env:OBDIUM_TEST_PACKAGED -ceq '1'
if (!$packaged) {
    $start.Environment['OBDIUM_RESOURCE_DATA_DIR'] = (Resolve-Path (Join-Path $PSScriptRoot '../../backend/data')).Path
}

function Assert-NoUnitFiles([string]$HomeDir) {
    foreach ($name in 'display-units.json', 'preferences.json', 'preferences.json.bak') {
        if (Test-Path -LiteralPath (Join-Path $HomeDir "obdium/$name")) {
            throw "An unsaved unit edit touched $name"
        }
    }
}

function Invoke-ChoiceWindow([scriptblock]$Exercise, [scriptblock]$Seed, [string]$ReuseProfile, [switch]$Transfer) {
    $homeDir = if ($ReuseProfile) { $ReuseProfile } else {
        New-ChoiceProfile
    }
    $languagePath = Join-Path $homeDir 'obdium/ui-language.json'
    $child = $null
    try {
        $start.WorkingDirectory = $homeDir
        foreach ($key in 'USERPROFILE','APPDATA','LOCALAPPDATA','TEMP','TMP','HOME') {
            $start.Environment[$key] = $homeDir
        }
        $fixture = if ($Seed) { & $Seed $homeDir }
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $child = [Diagnostics.Process]::Start($start)
        $child.BeginOutputReadLine()
        $child.BeginErrorReadLine()
        $handle = [IntPtr]::Zero
        $startup = Measure-Settings $child $clock $false 12 ([ref]$handle)
        if ($packaged -and !$Seed -and !$ReuseProfile) {
            # The compact and full layouts name the inherited selection differently.
            $initialSpeed = (Get-ChoiceValue 'Speed unit').Current.Value
            if ($initialSpeed -cnotin @('Auto', 'Use imported setting or default')) {
                throw 'Expected an inherited speed unit in the clean profile'
            }
        }
        & $Exercise
        if (!$Seed -and !$Transfer) { Assert-NoUnitFiles $homeDir }
        $owned = Get-TestWindow
        if ($child.MainWindowHandle -eq $handle) {
            if (!$child.CloseMainWindow()) { throw 'Slint refused close' }
        } else {
            $owned.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close()
        }
        if (!$child.WaitForExit(6000) -or $child.ExitCode -ne 0) {
            throw 'Slint did not exit cleanly'
        }
        if ($packaged -and !$Transfer) {
            $kind = if ($ReuseProfile) { 'Packaged restart ' } else { 'Packaged startup ' }
            Write-Output ($kind + ($startup | ConvertTo-Json -Compress))
        }
    } finally {
        if ($child) {
            if (!$child.HasExited) {
                $null = $child.CloseMainWindow()
                if (!$child.WaitForExit(6000)) {
                    $child.Kill()
                    if (!$child.WaitForExit(3000)) { throw 'Unable to stop the test process' }
                }
            }
            $child.Dispose()
        }
        Write-Verbose ('Isolated test data: ' + $homeDir)
    }
    if ($packaged -and !$Seed -and !$ReuseProfile) {
        Assert-NoUnitFiles $homeDir
        $savedHash = (Get-FileHash -LiteralPath $languagePath).Hash
        Invoke-ChoiceWindow -ReuseProfile $homeDir -Exercise {
            Assert-Selection 'Language' 'English'
            Assert-Selection 'Speed unit' $initialSpeed
        }
        Assert-NoUnitFiles $homeDir
        if ((Get-FileHash -LiteralPath $languagePath).Hash -cne $savedHash) {
            throw 'Restart changed the saved language'
        }
    }
}

# The transfer harness imports these UIA helpers and supplies its own profile.
if ($MyInvocation.InvocationName -eq '.') { return }

foreach ($exercise in $extraExercises) {
    Invoke-ChoiceWindow -Exercise $exercise.Test -Seed $exercise.Seed
}
Invoke-ChoiceWindow -Exercise { Assert-ChoiceEffects }
'Windows UI Automation verified control states, navigation and the requested application scenarios.'
