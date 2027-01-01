$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'catalogue_wait.ps1')

function Assert-Observation([array]$Sequence, [string]$Expected) {
    $queue = [Collections.Queue]::new($Sequence)
    try {
        $duration = Wait-CatalogueResult -Pause {} -Observe {
            $s = $queue.Dequeue()
            [pscustomobject]@{
                Seconds = $s[0]
                Searching = $s[1] -eq 'reading'
                Complete = $s[1] -eq 'ready'
                Bytes = $s[2]
            }
        }
        $actual = "ready $duration"
    } catch {
        $actual = $_.Exception.Message
    }
    if ($actual -cne $Expected) { throw "Expected $Expected, got $actual" }
}

Assert-Observation @(@(0,'starting',0),@(1,'ready',0)) 'ready 1'
Assert-Observation @(@(1,'reading',0),@(4,'reading',2MB),@(7,'reading',4MB),@(9,'ready',0)) 'ready 9'
$stalled = 'Catalogue lookup stopped making progress'
Assert-Observation @(@(1,'reading',1),@(4,'reading',2),@(6,'ready',0)) $stalled
Assert-Observation @(@(1,'reading',0),@(4,'missing',2MB),@(6,'ready',0)) $stalled
Assert-Observation @(@(1,'reading',9),@(2,'reading',1)) 'Invalid catalogue process read counter'
Assert-Observation @(@(1,'reading',0),@(91,'reading',5MB)) 'Catalogue verification exceeded its bounded observation window'
Write-Output 'Six bounded catalogue observations passed.'
