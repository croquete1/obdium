# A lookup verifies the entire 1.35 GiB catalogue before the SQLite query.
# Extend the ordinary control deadline only while the owned window reports
# verification AND the associated process is demonstrably reading data.
function Wait-CatalogueResult([scriptblock]$Observe, [scriptblock]$Pause) {
    $idle = 5
    $lastBytes = $null
    $lastTime = 0
    do {
        $state = & $Observe
        if ($state.Seconds -lt $lastTime -or $state.Seconds -gt 90) {
            throw 'Catalogue verification exceeded its bounded observation window'
        }
        if ($state.Seconds -gt $idle) { throw 'Catalogue lookup stopped making progress' }
        if ($state.Complete) { return $state.Seconds }
        if ($state.Searching) {
            if ($null -eq $state.Bytes -or ($null -ne $lastBytes -and $state.Bytes -lt $lastBytes)) {
                throw 'Invalid catalogue process read counter'
            }
            if ($null -eq $lastBytes) {
                $lastBytes = $state.Bytes
            } elseif ($state.Bytes - $lastBytes -ge 1MB) {
                $lastBytes = $state.Bytes
                $idle = $state.Seconds + 5
            }
        }
        $lastTime = $state.Seconds
        & $Pause
    } while ($true)
}
