# Windows process identity and counter checks for the external F22.08 probe.
function Select-StartupTree {
    param([object[]]$Rows, [int]$Leader, [datetime]$Created, [hashtable]$BeforeLaunch)
    $children = @{}
    $index = @{}
    foreach ($row in $Rows) {
        $key = [int]$row.ProcessId
        $parent = [int]$row.ParentProcessId
        if ($index.ContainsKey($key)) { throw 'Duplicate process identity' }
        $index[$key] = $row
        if (!$children.ContainsKey($parent)) { $children[$parent] = [Collections.Generic.List[int]]::new() }
        $children[$parent].Add($key)
    }
    if (!$index.ContainsKey($Leader) -or
        [math]::Abs(($index[$Leader].CreationDate - $Created).TotalMilliseconds) -ge 1) {
        throw 'Missing or replaced leader'
    }
    $queue = [Collections.Generic.Queue[int]]::new()
    $queue.Enqueue($Leader)
    $tree = @{}
    while ($queue.Count) {
        $key = $queue.Dequeue()
        if ($tree.ContainsKey($key) -or $tree.Count -ge 64) { throw 'Invalid process tree' }
        $tree[$key] = $index[$key]
        foreach ($child in $children[$key]) {
            if ($index[$child].CreationDate -lt $index[$key].CreationDate) {
                # Win32_Process retains the original parent PID after exit.
                # A recycled PID is harmless only for an exact, pre-launch
                # identity. Keep rejecting inconsistent in-run observations.
                if ($BeforeLaunch -and $BeforeLaunch.ContainsKey($child) -and
                    $index[$child].CreationDate -lt $index[$Leader].CreationDate -and
                    $BeforeLaunch[$child].ProcessId -eq $child -and
                    $BeforeLaunch[$child].ParentProcessId -eq $key -and
                    $BeforeLaunch[$child].CreationDate -eq $index[$child].CreationDate) {
                    continue
                }
                throw 'Child predates its parent'
            }
            $queue.Enqueue($child)
        }
    }
    return $tree
}

function Get-StartupRows([int]$SessionId) {
    Get-CimInstance -ClassName Win32_Process -Filter "SessionId = $SessionId" -Property ProcessId,ParentProcessId,CreationDate,Name -OperationTimeoutSec 5
}

function Get-StartupBaseline([int]$SessionId) {
    $before = @{}
    foreach ($row in Get-StartupRows $SessionId) {
        $before.Add([int]$row.ProcessId, $row)
    }
    return $before
}

function Get-StartupTree {
    param([Diagnostics.Process]$Leader)
    if ($Leader.HasExited) { throw 'Application exited early' }
    $rows = Get-StartupRows $Leader.SessionId
    $baseline = $Leader.PSObject.Properties['StartupBaseline']
    $before = if ($baseline) { $baseline.Value }
    return Select-StartupTree $rows $Leader.Id $Leader.StartTime $before
}

function Get-StartupCounters {
    param([Diagnostics.Process]$Leader, [Diagnostics.Stopwatch]$Clock, [int]$AtSeconds)
    # Querying CIM can take longer than the sampling tolerance. Bracket the
    # timed .NET counter reads with membership checks outside that interval.
    while ($Clock.Elapsed.TotalSeconds -lt ($AtSeconds - 1.5)) {
        if ($Leader.WaitForExit(20)) { throw 'Application exited before enumeration' }
    }
    $tree = Get-StartupTree $Leader
    while ($Clock.Elapsed.TotalSeconds -lt $AtSeconds) {
        if ($Leader.WaitForExit(20)) { throw 'Application exited before sampling' }
    }
    $members = @{}
    [long]$working = 0
    [long]$privateBytes = 0
    [int]$webviews = 0
    foreach ($id in $tree.Keys) {
        $process = [Diagnostics.Process]::GetProcessById($id)
        try {
            $birth = $process.StartTime
            if ([math]::Abs(($tree[$id].CreationDate - $birth).TotalMilliseconds) -ge 1) {
                throw 'Replaced process'
            }
            if ($tree[$id].Name -eq 'msedgewebview2.exe') { $webviews++ }
            $members[$id] = [pscustomobject]@{ Started = $birth; Cpu = $process.TotalProcessorTime.Ticks }
            $working += $process.WorkingSet64
            $privateBytes += $process.PrivateMemorySize64
            if ($process.HasExited) { throw 'Unstable process counters' }
        } finally {
            $process.Dispose()
        }
    }
    $sampled = $Clock.Elapsed.TotalSeconds
    $after = Get-StartupTree $Leader
    if ($tree.Count -ne $after.Count) { throw 'Process count changed during sampling' }
    foreach ($id in $tree.Keys) {
        if (!$after.ContainsKey($id) -or $tree[$id].CreationDate -ne $after[$id].CreationDate) {
            throw 'Process replaced during sampling'
        }
    }
    return [pscustomobject]@{
        Members = $members
        WebViews = $webviews
        Working = $working
        PrivateBytes = $privateBytes
        At = $sampled
    }
}

function Measure-StartupCounters {
    param($First, $Last, [int]$Target, [bool]$Legacy)
    if ($First.At -lt $Target -or $First.At -gt ($Target + 0.25) -or
        $Last.At -lt ($Target + 5) -or $Last.At -gt ($Target + 5.25)) {
        throw 'Sampling outside the observation window'
    }
    if (!$First.Members.Count -or $First.Members.Count -ne $Last.Members.Count) {
        throw 'Different process counts'
    }
    if ($First.WebViews -ne $Last.WebViews -or ($Legacy -and $First.WebViews -lt 2) -or
        (!$Legacy -and $First.WebViews -ne 0)) { throw 'Unexpected WebView2 process count' }
    [long]$start = 0
    [long]$delta = 0
    foreach ($id in $First.Members.Keys) {
        $a = $First.Members[$id]
        $b = $Last.Members[$id]
        if (!$b -or $a.Started -ne $b.Started) { throw 'Process identity changed during idle' }
        if ($a.Cpu -lt 0 -or $b.Cpu -lt $a.Cpu) { throw 'Invalid CPU counters' }
        $start += $a.Cpu
        $delta += $b.Cpu - $a.Cpu
    }
    if ($Last.Working -le 0 -or $Last.PrivateBytes -le 0) { throw 'Missing memory counters' }
    $duration = $Last.At - $First.At
    return [ordered]@{
        processes = $Last.Members.Count
        webview2 = $Last.WebViews
        startup_interval_s = [math]::Round($First.At, 4)
        startup_cpu_s = [math]::Round($start / [TimeSpan]::TicksPerSecond, 4)
        idle_interval_s = [math]::Round($duration, 4)
        idle_one_core_pct = [math]::Round(100 * $delta / ([TimeSpan]::TicksPerSecond * $duration), 3)
        idle_working_set_bytes = $Last.Working
        idle_private_bytes = $Last.PrivateBytes
    }
}
