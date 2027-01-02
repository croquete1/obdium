# Verify the actual Windows accessibility provider without global input.
param(
    [Parameter(Mandatory)][string]$Executable,
    [switch]$IncludePreferenceMigration,
    [switch]$IncludeVehicleExport
)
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

function Get-TestControl([string]$Label, [Windows.Automation.ControlType]$Role) {
    $deadline = $clock.Elapsed.TotalSeconds + 5
    do {
        $node = Find-StartupControl (Get-TestWindow) $Label $Role
        if ($node) {
            Assert-ControlOwner $child $handle $node
            return $node
        }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    throw "Unavailable control: $Label"
}

function Get-ChoiceValue([string]$Label) {
    $node = Get-TestControl $Label ([Windows.Automation.ControlType]::ComboBox)
    return $node.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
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
    $node = Get-TestControl $Label ([Windows.Automation.ControlType]::ComboBox)
    $popup = $node.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern)
    $popup.Expand()
    $item = Get-TestControl $Choice ([Windows.Automation.ControlType]::ListItem)
    $item.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
}

function Select-Section([string]$Label) {
    $button = Get-TestControl $Label ([Windows.Automation.ControlType]::Button)
    $toggle = $button.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::Off) {
        throw 'Unexpected navigation state'
    }
    $toggle.Toggle()
}

function Get-DisabledControl([string]$Label, [Windows.Automation.ControlType]$Role) {
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, $Role)
    $nodes = (Get-TestWindow).FindAll([Windows.Automation.TreeScope]::Descendants, $condition)
    $matchesByName = @($nodes | Where-Object { $_.Current.Name -ceq $Label })
    if ($matchesByName.Count -ne 1 -or $matchesByName[0].Current.IsEnabled) {
        throw "Expected one disabled control: $Label"
    }
    Assert-ControlOwner $child $handle $matchesByName[0]
    return $matchesByName[0]
}

function Assert-DisabledPort {
    $element = Get-DisabledControl 'Serial port' ([Windows.Automation.ControlType]::ComboBox)
    $port = $element.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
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

$seedPreferences = { param($folder) New-MigrationFixture $folder }
if (($IncludeVehicleExport -or $IncludePreferenceMigration) -and $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'The optional preference and export probes require PowerShell 7'
}
if ($IncludeVehicleExport) {
    $extraExercises += @{ Test = { Assert-VehicleExport }; Seed = $seedPreferences }
}
if ($IncludePreferenceMigration) {
    $extraExercises += @{ Test = { Assert-Migration $fixture }; Seed = $seedPreferences }
}

function New-MigrationFixture([string]$Directory) {
    # The Windows shell needs these directories before it will enable the
    # picker. The test only opens and cancels it, never selects a real file.
    foreach ($subdir in 'Desktop','Documents','Downloads','Music','Pictures','Videos','Favorites','Links') {
        [void][IO.Directory]::CreateDirectory((Join-Path $Directory $subdir))
    }

    $folder = [IO.Directory]::CreateDirectory((Join-Path $Directory 'obdium')).FullName
    $path = Join-Path $folder 'preferences.json'
    $example = Join-Path $PSScriptRoot '../../frontend/tests/fixtures/legacy-preferences-v1.json'
    $current = Get-Content -LiteralPath $example -Raw -Encoding utf8 | ConvertFrom-Json
    $current.settings.connectionConfig.serialPort = 'hidden-fixture-port'
    $first = $current | ConvertTo-Json -Depth 5 -Compress
    $current.settings.autoConnect = $false
    $current.settings.unitPreferences = [ordered]@{
        speed = 'KilometersPerHour'
        distance = 'Kilometers'
        temperature = 'Celsius'
        torque = 'NewtonMeters'
        pressure = 'KiloPascal'
        flowRate = 'LitresPerHour'
    }
    $second = $current | ConvertTo-Json -Depth 5 -Compress
    [IO.File]::WriteAllText($path, $first)
    [IO.File]::WriteAllText("$path.bak", $second)
    return @{
        Saved = $path
        Backup = "$path.bak"
        First = $first
        Second = $second
        SavedHash = (Get-FileHash -LiteralPath $path).Hash
        BackupHash = (Get-FileHash -LiteralPath "$path.bak").Hash
    }
}

function Assert-ProfileContent([string]$Path, [string]$Expected) {
    # The Rust serializer may write the same fields in a different order.
    $actual = [System.Text.Json.Nodes.JsonNode]::Parse([IO.File]::ReadAllText($Path))
    if (![System.Text.Json.Nodes.JsonNode]::DeepEquals($actual, [System.Text.Json.Nodes.JsonNode]::Parse($Expected))) {
        throw 'Unexpected preference profile after confirmation'
    }
}

function Save-TestVehicleFile($Dialog, [string]$FileName) {
    if ($FileName -cnotin 'obdium-vehicle.json','vin_details.json') { throw 'Unexpected test file' }
    $folder = Get-Item -LiteralPath $homeDir
    if ($folder.Name -notlike 'obdium-uia-*' -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected an isolated profile'
    }
    $target = Join-Path $folder.FullName $FileName
    if (Test-Path -LiteralPath $target) { throw 'Expected a new file' }
    # Confine both UIA actions to the verified process-owned modal picker.
    $scope = [Windows.Automation.TreeScope]::Descendants
    # The toolbar and file list reuse the numeric IDs of the edit and OK.
    function Get-DialogControl($Parent, [string]$Id, [Windows.Automation.ControlType]$Type) {
        $idFilter = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::AutomationIdProperty, $Id)
        $role = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::ControlTypeProperty, $Type)
        $items = $Parent.FindAll($scope, [Windows.Automation.AndCondition]::new($idFilter, $role))
        if ($items.Count -ne 1 -or $items[0].Current.ProcessId -ne $child.Id -or
                !$items[0].Current.IsEnabled -or $items[0].Current.IsOffscreen) {
            throw "Unexpected native file control $Id"
        }
        return $items[0]
    }
    $field = Get-DialogControl $Dialog 'FileNameControlHost' ([Windows.Automation.ControlType]::ComboBox)
    $edit = Get-DialogControl $field '1001' ([Windows.Automation.ControlType]::Edit)
    $save = Get-DialogControl $Dialog '1' ([Windows.Automation.ControlType]::Button)
    $name = $edit.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    if ($name.Current.Value -cne $FileName) { throw 'Unexpected vehicle file suggestion' }
    $name.SetValue($target)
    if ($name.Current.Value -cne $target) { throw 'Unexpected isolated destination' }
    $save.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}

function Invoke-TestPicker([string]$Label, [string]$Title, [string]$FileName = '') {
    $button = Get-TestControl $Label ([Windows.Automation.ControlType]::Button)
    $pattern = $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
    $owner = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ProcessIdProperty, $child.Id)
    $name = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::NameProperty, $Title)
    $condition = [Windows.Automation.AndCondition]::new($owner, $name)
    $root = Get-TestWindow
    $scope = [Windows.Automation.TreeScope]::Children
    if ($root.FindAll($scope, $condition).Count -ne 0) { throw 'Unexpected picker before activation' }
    $pattern.Invoke()
    $deadline = $clock.Elapsed.TotalSeconds + 8
    do {
        $child.Refresh()
        if ($child.HasExited) { throw 'Slint closed while presenting the picker' }
        $dialogs = $root.FindAll($scope, $condition)
        if ($dialogs.Count -gt 1) { throw 'More than one matching file picker' }
        if ($dialogs.Count -eq 1) {
            $dialog = $dialogs[0]
            $win = $dialog.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern)
            if ($dialog.Current.ProcessId -ne $child.Id -or $dialog.Current.ClassName -cne '#32770' -or
                $dialog.Current.NativeWindowHandle -eq $handle -or !$win.Current.IsModal) {
                throw 'Expected the test application modal dialog'
            }
            if (!$dialog.Current.IsEnabled -or $win.Current.WindowInteractionState -ne [Windows.Automation.WindowInteractionState]::ReadyForUserInteraction) {
                Start-Sleep -Milliseconds 50
                continue
            }
            if ($FileName) {
                Save-TestVehicleFile $dialog $FileName
            } else {
                $win.Close()
            }
            do {
                if ((Get-TestWindow).FindAll($scope, $condition).Count -eq 0) {
                    if (!$FileName) { Write-Output 'Native picker cancellation verified' }
                    return
                }
                Start-Sleep -Milliseconds 25
            } while ($clock.Elapsed.TotalSeconds -lt $deadline)
            throw 'Test picker did not close'
        }
        Start-Sleep -Milliseconds 25
    } while ($clock.Elapsed.TotalSeconds -lt $deadline)
    throw 'The test file picker was not ready'
}

. (Join-Path $PSScriptRoot 'catalogue_wait.ps1')

function Assert-CatalogueLookup {
    $textRole = [Windows.Automation.ControlType]::Text
    $resultLabel = 'Partial catalogue results. Check the status of each field.'
    $started = $clock.Elapsed.TotalSeconds
    $elapsed = Wait-CatalogueResult -Pause { Start-Sleep -Milliseconds 150 } -Observe {
        $window = Get-TestWindow
        $search = Find-StartupControl $window 'Verifying the local catalogue and looking up the VIN…' $textRole
        $result = Find-StartupControl $window $resultLabel $textRole
        $bytes = $null
        if ($result) {
            Assert-ControlOwner $child $handle $result
        } elseif ($search) {
            Assert-ControlOwner $child $handle $search
            $process = Get-CimInstance Win32_Process -Filter "ProcessId=$($child.Id)" -Property ReadTransferCount -OperationTimeoutSec 3
            if ($child.HasExited -or !$process) { throw 'Catalogue process exited during verification' }
            $bytes = $process.ReadTransferCount
        }
        [pscustomobject]@{
            Seconds = $clock.Elapsed.TotalSeconds - $started
            Complete = [bool]$result
            Searching = [bool]$search
            Bytes = $bytes
        }
    }
    Write-Output ("Verified catalogue lookup in {0:N2} s" -f $elapsed)
}

function Assert-VehicleExport {
    # Register the bundled Win32 proxies after the Slint provider is live.
    # Otherwise some PowerShell builds expose Edit and Button as generic panes.
    Add-Type -AssemblyName UIAutomationClientSideProviders
    $providers = [UIAutomationClientsideProviders.UIAutomationClientSideProviders]::ClientSideProviderDescriptionTable
    [Windows.Automation.ClientSettings]::RegisterClientSideProviders($providers)
    $text = [Windows.Automation.ControlType]::Text
    $edit = [Windows.Automation.ControlType]::Edit
    Select-Section 'Vehicle and ECUs'
    Select-Section 'Go to Local VIN'
    $entry = Get-TestControl 'Manual VIN (17 characters)' $edit
    $sample = '1M8' + ('0' * 6) + 'K' + ('0' * 7)
    $entry.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($sample)
    $catalogue = Join-Path $homeDir 'com.obdium.app/vpic.sqlite'
    if ((Test-Path -LiteralPath $catalogue) -or $start.Environment['APPDATA'] -cne $homeDir) {
        throw 'Expected an empty private profile'
    }
    Invoke-WorkspaceButton 'Look up VIN'
    Invoke-WorkspaceButton 'Confirm installation'
    # The 1.35 GiB catalogue must be flushed and re-read for verification.
    # Limit stalled extraction separately from verification on removable media.
    $started = $clock.Elapsed.TotalSeconds
    $limit = $started + 180
    $idle = $started + 30
    $written = 0
    $size = 1453146112
    $staging = "$catalogue.installing"
    do {
        $installed = Find-StartupControl (Get-TestWindow) 'Local catalogue installed. Choose Look up VIN to search.' $text
        if ($installed) {
            Assert-ControlOwner $child $handle $installed
            break
        }
        $partial = Get-Item -LiteralPath $staging -ErrorAction SilentlyContinue
        if ($partial) {
            if ($partial.Length -gt $size -or $partial.Length -lt $written) {
                throw 'Unexpected catalogue staging size'
            }
            if ($partial.Length -gt $written) {
                $written = $partial.Length
                $idle = $clock.Elapsed.TotalSeconds + 30
            }
        }
        if ($clock.Elapsed.TotalSeconds -ge $idle -and $written -lt $size) {
            throw "Catalogue extraction stalled at $written bytes"
        }
        if ($clock.Elapsed.TotalSeconds -gt $started + 2 -and
            !(Find-StartupControl (Get-TestWindow) 'Installing and verifying the local catalogue…' $text)) {
            $installed = Get-TestControl 'Local catalogue installed. Choose Look up VIN to search.' $text
            break
        }
        Start-Sleep -Milliseconds 200
    } while ($clock.Elapsed.TotalSeconds -lt $limit)
    if (!$installed -or !(Test-Path -LiteralPath $catalogue -PathType Leaf) -or
        (Get-Item -LiteralPath $catalogue).Length -ne $size -or (Test-Path -LiteralPath $staging)) {
        throw 'Private catalogue did not reach verified publication'
    }
    Write-Output ("Verified private catalogue in {0:N1} s" -f ($clock.Elapsed.TotalSeconds - $started))
    Invoke-WorkspaceButton 'Look up VIN'
    Assert-CatalogueLookup
    Invoke-WorkspaceButton 'Save vehicle profile'
    Invoke-TestPicker 'Save without VIN' 'Save vehicle profile'
    $null = Get-TestControl "No file selected. If the dialog did not open, check your system’s file chooser." $text
    foreach ($identified in $false,$true) {
        Invoke-WorkspaceButton 'Save vehicle profile'
        $null = Get-TestControl 'Vehicle profile without VIN' $text
        if ($identified) {
            Invoke-WorkspaceButton 'Include VIN…'
            Invoke-WorkspaceButton 'Omit VIN'
            $null = Get-TestControl 'Vehicle profile without VIN' $text
            Invoke-WorkspaceButton 'Include VIN…'
            $null = Get-TestControl 'Tauri JSON with the full VIN' $text
            $file = 'vin_details.json'
            $label = 'Save with VIN'
        } else {
            $file = 'obdium-vehicle.json'
            $label = 'Save without VIN'
        }
        Invoke-TestPicker $label 'Save vehicle profile' $file
        $null = Get-TestControl 'Vehicle profile saved and verified.' $text
        $output = Get-Item -LiteralPath (Join-Path $homeDir $file)
        if ($output.Length -gt 262144 -or ($output.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Unexpected vehicle file'
        }
        $json = [IO.File]::ReadAllText($output.FullName)
        $data = $json | ConvertFrom-Json -AsHashtable
        if ($identified) {
            if ($data.vin -cne $sample -or $data.Count -lt 2 -or
                    @($data.Values | Where-Object { $_ -isnot [string] }).Count) {
                throw 'Expected the original flat Tauri format'
            }
        } elseif ($data.Contains('vin') -or $json.Contains($sample) -or
                $data.fields.Count -ne 41 -or !$data.partial) {
            throw 'The catalogue export did not preserve all fields or privacy'
        }
    }
    Invoke-WorkspaceButton 'Save vehicle profile'
    $null = Get-TestControl 'Vehicle profile without VIN' $text
    Invoke-WorkspaceButton 'Cancel export'
    Write-Output 'Verified offline installation, lookup, native picker cancellation, both vehicle files and VIN consent reset.'
}

function Assert-Migration($Fixture) {
    $saved = $Fixture.Saved
    $backup = $Fixture.Backup
    $text = [Windows.Automation.ControlType]::Text
    $button = [Windows.Automation.ControlType]::Button
    Select-Section 'Go to Migration'
    $null = Get-TestControl 'Preference snapshot loaded' $text
    $null = Get-TestControl 'Review backup' $button
    $null = Get-TestControl 'Units: speed mph, distance mi, temperature °F, torque ft·lbf, pressure PSI, flow rate US gal/h.' $text
    Invoke-TestPicker 'Import preferences…' 'Open preferences profile'
    $null = Get-TestControl "Warning · No file selected. If the dialog did not open, check your system’s file chooser." $text
    $null = Get-TestControl 'Preference snapshot loaded' $text
    $restore = 'Restore previous preference snapshot'
    $consent = 'Confirm restore. I understand that restoring replaces the current preference snapshot'
    Invoke-WorkspaceButton 'Review backup'
    $null = Get-TestControl 'Cancel preference review' $button
    $null = Get-DisabledControl $restore $button
    $check = Get-TestControl $consent ([Windows.Automation.ControlType]::CheckBox)
    $check.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    $null = Get-TestControl $restore $button
    Invoke-WorkspaceButton 'Cancel preference review'
    $null = Get-TestControl 'Preference snapshot loaded' $text
    if ((Get-FileHash -LiteralPath $saved).Hash -cne $Fixture.SavedHash -or
        (Get-FileHash -LiteralPath $backup).Hash -cne $Fixture.BackupHash) {
        throw 'Consent or cancel wrote a profile'
    }
    Invoke-WorkspaceButton 'Review backup'
    $null = Get-TestControl 'Cancel preference review' $button
    $null = Get-DisabledControl $restore $button
    $null = Get-TestControl 'Quantity · Current · Backup · After applying' $text
    $check = Get-TestControl $consent ([Windows.Automation.ControlType]::CheckBox)
    $toggle = $check.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::Off) { throw 'Old consent survived' }
    $toggle.Toggle()
    Invoke-WorkspaceButton $restore
    $null = Get-TestControl 'Previous preferences restored and verified.' $text
    $null = Get-TestControl 'Units: speed km/h, distance km, temperature °C, torque N·m, pressure kPa, flow rate L/h.' $text
    Assert-ProfileContent $saved $Fixture.Second
    Assert-ProfileContent $backup $Fixture.First
    Write-Output 'Settings, toggle, cancellation, retained profiles, renewed consent and six restored units verified'
}

function Invoke-WorkspaceButton([string]$Label) {
    $button = Get-TestControl $Label ([Windows.Automation.ControlType]::Button)
    $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}

function Assert-ActionGroup {
    param([string]$Heading, [string]$Label, [Windows.Automation.ControlType]$Role)
    $group = Get-TestControl $Heading ([Windows.Automation.ControlType]::Group)
    $action = Find-StartupControl $group $Label $Role
    if (!$action) { throw "Missing $Label under $Heading" }
    Assert-ControlOwner $child $handle $action
}

function Assert-WorkspaceEffects {
    $text = [Windows.Automation.ControlType]::Text
    $edit = [Windows.Automation.ControlType]::Edit
    Select-Section 'Go to Migration'
    $null = Get-TestControl 'Preference migration' $text
    $button = [Windows.Automation.ControlType]::Button
    foreach ($action in 'Discard unit changes', 'Save display units') {
        $element = Get-TestControl $action $button
        if (!$element.Current.IsEnabled -or $element.Current.IsOffscreen) {
            throw "Draft action is unavailable on Migration: $action"
        }
    }
    Select-Section 'Go to Overview'
    Assert-Selection 'Speed unit' 'mph'

    Select-Section 'Vehicle and ECUs'
    Select-Section 'Go to Local VIN'
    $null = Get-TestControl 'Manual VIN (17 characters)' $edit
    Select-Section 'Go to Identification'
    $null = Get-TestControl 'Identify the vehicle automatically after connecting' ([Windows.Automation.ControlType]::CheckBox)

    Select-Section 'Diagnostics'
    Select-Section 'Go to Readiness'
    $null = Get-TestControl 'Emissions readiness' $text
    Select-Section 'Go to Custom PID'
    $null = Get-TestControl 'Custom PID name' $edit
    Select-Section 'Go to Lookup'
    $null = Get-TestControl 'DTC to look up' $edit
    Assert-ActionGroup 'Offline DTC lookup' 'DTC to look up' $edit

    Select-Section 'Read-only console'
    Select-Section 'Go to Available codes'
    $search = Get-TestControl 'Find a code or description' $edit
    $search.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('0100')
    $null = Get-TestControl 'Find a code or description · 1 / 13' $text
    $field = Get-TestControl 'Read code' $edit
    if ($field.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -cne '') {
        throw 'Filtering available codes changed the read draft'
    }
    Invoke-WorkspaceButton 'Clear search'
    $null = Get-TestControl 'Find a code or description · 13 / 13' $text
    Assert-ActionGroup 'Read codes' 'Fill in 0100 · Protocol and supported parameters' $button
    Invoke-WorkspaceButton 'Fill in 0100 · Protocol and supported parameters'
    $null = Get-TestControl 'Warning · Connect an adapter before reading.' $text
    $field = Get-TestControl 'Read code' $edit
    if ($field.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -cne '0100') {
        throw 'The preset did not fill the console input'
    }
    $null = Get-TestControl 'No console response to display.' $text

    Select-Section 'Offline recordings'
    Assert-ActionGroup 'JSON and JSON Lines recordings' 'Import request recording…' $button
    $null = Get-TestControl 'VIN comparison (0902) requires a complete request recording.' $text
    Select-Section 'Live data'
    Assert-ActionGroup 'Work without an adapter' 'Explore demo' $button
    Invoke-WorkspaceButton 'Explore demo'
    Invoke-WorkspaceButton 'Start synthetic demo'
    Assert-Selection 'Recorded sensor' 'Select a recorded sensor'
    Assert-Selection 'Recorded DTC category' 'Select a DTC category'
    Invoke-WorkspaceButton 'End synthetic demo'
    $null = Get-TestControl 'Start synthetic demo' ([Windows.Automation.ControlType]::Button)
    Select-Section 'Read-only console'
    $field = Get-TestControl 'Read code' $edit
    if ($field.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -cne '') {
        throw 'The console retained a code across a page transition'
    }
    Select-Section 'Settings'
    Assert-Selection 'Speed unit' 'mph'
    Invoke-WorkspaceButton 'Discard unit changes'
    Assert-Selection 'Speed unit' 'Auto'
    $null = Get-TestControl 'All six units match the saved settings' $text
    if ((Get-DisabledControl 'Save display units' $button).Current.IsOffscreen) {
        throw 'The save action disappeared after discarding the draft'
    }
    Write-Output 'Workspace navigation, action groups, VIN and DTC sections, console prefill and synthetic demo choices verified.'
}

function Assert-ChoiceEffects {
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
    $entry = Get-TestControl 'DTC to look up' ([Windows.Automation.ControlType]::Edit)
    $entry.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('P0310')
    $button = Get-TestControl 'Look up DTC' ([Windows.Automation.ControlType]::Button)
    $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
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

    $entry.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('P0407')
    $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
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
    Assert-WorkspaceEffects
    if (Test-Path -LiteralPath (Join-Path $homeDir 'obdium/preferences.json')) {
        throw 'An unsaved unit edit was committed'
    }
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
