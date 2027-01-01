# A private, temporary profile follows the packaged binary across versions.
param([Parameter(Mandatory)][string]$Executable, [Parameter(Mandatory)][string]$PreviousExecutable)
. (Join-Path $PSScriptRoot 'slint_windows_choices.ps1') -Executable $Executable

function Test-UnitTransfer {
    if (!$packaged) { throw 'Profile transfer requires packaged resources' }
    $previous = Get-Item -LiteralPath $PreviousExecutable
    Assert-PreviewProgram $previous
    if ((Get-FileHash -LiteralPath $previous.FullName).Hash -eq
        (Get-FileHash -LiteralPath $program.FullName).Hash) {
        throw 'Expected distinct versions for the profile transfer'
    }
    $profileDir = [IO.Directory]::CreateTempSubdirectory('obdium-transfer-').FullName
    $units = Join-Path $profileDir 'obdium/display-units.json'
    Assert-NoUnitFiles $profileDir
    # The pinned 57447fe combo exposes a readable value but does not commit
    # UIA selection requests. Use the original two-unit document as input.
    $null = New-Item -ItemType Directory -Path (Split-Path -Parent $units)
    $legacy = '{"format":"obdium-display-units","version":1,"units":{"speed":"metric","temperature":"imperial"}}'
    [IO.File]::WriteAllText($units, $legacy)
    $start.FileName = $previous.FullName
    Invoke-ChoiceWindow -Transfer -ReuseProfile $profileDir -Exercise {
        Assert-Selection 'Speed unit' 'km/h'
        Assert-Selection 'Temperature unit' '°F'
    }
    if ([IO.File]::ReadAllText($units) -cne $legacy) { throw 'Reading changed the legacy document' }
    $start.FileName = $program.FullName
    Invoke-ChoiceWindow -Transfer -ReuseProfile $profileDir -Exercise {
        Assert-Selection 'Speed unit' 'km/h'
        Assert-Selection 'Temperature unit' '°F'
        Select-ListItem 'Speed unit' 'mph'
        Assert-Selection 'Speed unit' 'mph'
        $button = Get-TestControl 'Save display units' ([Windows.Automation.ControlType]::Button)
        $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        $null = Get-TestControl 'Units saved on this computer.' ([Windows.Automation.ControlType]::Text)
    }
    $document = Get-Content -LiteralPath $units -Raw | ConvertFrom-Json
    if ($document.format -cne 'obdium-display-units' -or $document.version -ne 2 -or
        $document.units.speed -cne 'MilesPerHour' -or $document.units.temperature -cne 'Fahrenheit') {
        throw 'Unexpected saved display unit'
    }
    $digest = (Get-FileHash -LiteralPath $units).Hash
    Invoke-ChoiceWindow -Transfer -ReuseProfile $profileDir -Exercise {
        Assert-Selection 'Speed unit' 'mph'
        Assert-Selection 'Temperature unit' '°F'
        Select-ListItem 'Speed unit' 'km/h'
        Assert-Selection 'Speed unit' 'km/h'
    }
    if ((Get-FileHash -LiteralPath $units).Hash -cne $digest) { throw 'Unsaved change crossed versions' }
    $start.FileName = $previous.FullName
    Invoke-ChoiceWindow -Transfer -ReuseProfile $profileDir -Exercise {
        Assert-Selection 'Speed unit' 'mph'
        Assert-Selection 'Temperature unit' '°F'
    }
    if ((Get-FileHash -LiteralPath $units).Hash -cne $digest) { throw 'Reopening changed saved units' }
    'Verified packaged unit transfer and return'
}

Test-UnitTransfer
