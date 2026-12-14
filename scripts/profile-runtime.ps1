param(
    [int]$DurationSeconds = 1800,
    [Alias("IntervalSeconds")]
    [int]$SampleIntervalSeconds = 10,
    [Alias("CsvPath")]
    [string]$OutCsv = "GlassShell-profile-report.csv"
)

$ErrorActionPreference = "Stop"
Write-Host "Monitoring all live glass_shell processes for $DurationSeconds s (every $SampleIntervalSeconds s)..."

$cores = [math]::Max(1, [Environment]::ProcessorCount)
$rows = @()
$elapsed = 0

while ($elapsed -le $DurationSeconds) {
    $cimProcs = Get-CimInstance Win32_Process -Filter "Name='glass_shell.exe'" -ErrorAction SilentlyContinue
    if (-not $cimProcs) {
        Write-Warning "glass_shell.exe is not currently running."
        break
    }

    $privWsMap = @{}
    $privBytesMap = @{}
    $cpuMap = @{}
    try {
        $idSamples = (Get-Counter "\Process(glass_shell*)\ID Process" -ErrorAction Stop).CounterSamples
        $pwsSamples = (Get-Counter "\Process(glass_shell*)\Working Set - Private" -ErrorAction Stop).CounterSamples
        $pbSamples = (Get-Counter "\Process(glass_shell*)\Private Bytes" -ErrorAction Stop).CounterSamples
        $cpuSamples = (Get-Counter "\Process(glass_shell*)\% Processor Time" -ErrorAction SilentlyContinue).CounterSamples
        for ($i = 0; $i -lt $idSamples.Count; $i++) {
            $pidVal = [int]$idSamples[$i].CookedValue
            if ($i -lt $pwsSamples.Count) {
                $privWsMap[$pidVal] = [math]::Round($pwsSamples[$i].CookedValue / 1MB, 2)
            }
            if ($i -lt $pbSamples.Count) {
                $privBytesMap[$pidVal] = [math]::Round($pbSamples[$i].CookedValue / 1MB, 2)
            }
            if ($cpuSamples -and $i -lt $cpuSamples.Count) {
                $cpuMap[$pidVal] = [math]::Round($cpuSamples[$i].CookedValue / $cores, 2)
            }
        }
    } catch {}

    $gpuDedMap = @{}
    $gpuShrMap = @{}
    try {
        foreach ($s in (Get-Counter "\GPU Process Memory(*)\Dedicated Usage" -ErrorAction Stop).CounterSamples) {
            if ($s.InstanceName -match 'pid_(\d+)_') {
                $k = [int]$Matches[1]
                $gpuDedMap[$k] = [math]::Round(($gpuDedMap[$k] + ($s.CookedValue / 1MB)), 2)
            }
        }
        foreach ($s in (Get-Counter "\GPU Process Memory(*)\Shared Usage" -ErrorAction Stop).CounterSamples) {
            if ($s.InstanceName -match 'pid_(\d+)_') {
                $k = [int]$Matches[1]
                $gpuShrMap[$k] = [math]::Round(($gpuShrMap[$k] + ($s.CookedValue / 1MB)), 2)
            }
        }
    } catch {}

    $totPws = 0.0
    $totWs = 0.0
    $totPb = 0.0
    $totGpuDed = 0.0
    $totGpuShr = 0.0
    $totHandles = 0
    $totThreads = 0
    $totCpu = 0.0
    $parts = @()

    foreach ($cp in $cimProcs) {
        $id = [int]$cp.ProcessId
        $gp = Get-Process -Id $id -ErrorAction SilentlyContinue
        if (-not $gp) { continue }

        $role = if ($cp.CommandLine -match '--watchdog') { "Watchdog" } else { "Main" }
        $wsMb = [math]::Round($gp.WorkingSet64 / 1MB, 2)
        $pmMb = [math]::Round($gp.PrivateMemorySize64 / 1MB, 2)
        $pwsMb = if ($privWsMap.ContainsKey($id)) { $privWsMap[$id] } else { $wsMb }
        $pbMb = if ($privBytesMap.ContainsKey($id)) { $privBytesMap[$id] } else { $pmMb }
        $gpuDed = if ($gpuDedMap.ContainsKey($id)) { $gpuDedMap[$id] } else { 0.0 }
        $gpuShr = if ($gpuShrMap.ContainsKey($id)) { $gpuShrMap[$id] } else { 0.0 }
        $cpuPct = if ($cpuMap.ContainsKey($id)) { $cpuMap[$id] } else { 0.0 }

        $totPws += $pwsMb
        $totWs += $wsMb
        $totPb += $pbMb
        $totGpuDed += $gpuDed
        $totGpuShr += $gpuShr
        $totHandles += $gp.HandleCount
        $totThreads += $gp.Threads.Count
        $totCpu += $cpuPct

        $row = [PSCustomObject]@{
            Timestamp = (Get-Date).ToString("yyyy-MM-dd HH:mm:ss")
            ElapsedSec = $elapsed
            Role = $role
            PID = $id
            CpuPercent = $cpuPct
            PrivateWorkingSetMB = $pwsMb
            WorkingSetMB = $wsMb
            PrivateBytesMB = $pbMb
            GPUDedicatedMB = $gpuDed
            GPUSharedMB = $gpuShr
            Handles = $gp.HandleCount
            Threads = $gp.Threads.Count
        }
        $rows += $row
        $parts += ("{0}({1}): PrivWS={2}MB WS={3}MB Commit={4}MB GPU={5}/{6}MB H={7} T={8}" -f $role, $id, $pwsMb, $wsMb, $pbMb, $gpuDed, $gpuShr, $gp.HandleCount, $gp.Threads.Count)
    }

    $totRow = [PSCustomObject]@{
        Timestamp = (Get-Date).ToString("yyyy-MM-dd HH:mm:ss")
        ElapsedSec = $elapsed
        Role = "TOTAL"
        PID = 0
        CpuPercent = [math]::Round($totCpu, 2)
        PrivateWorkingSetMB = [math]::Round($totPws, 2)
        WorkingSetMB = [math]::Round($totWs, 2)
        PrivateBytesMB = [math]::Round($totPb, 2)
        GPUDedicatedMB = [math]::Round($totGpuDed, 2)
        GPUSharedMB = [math]::Round($totGpuShr, 2)
        Handles = $totHandles
        Threads = $totThreads
    }
    $rows += $totRow
    Write-Host ("[{0,4}s] TOTAL PrivWS={1} MB | WS={2} MB | Commit={3} MB | GPU={4}+{5} MB | H={6} T={7} || {8}" -f $elapsed, $totRow.PrivateWorkingSetMB, $totRow.WorkingSetMB, $totRow.PrivateBytesMB, $totRow.GPUDedicatedMB, $totRow.GPUSharedMB, $totHandles, $totThreads, ($parts -join " ; "))

    if ($elapsed -ge $DurationSeconds) { break }
    Start-Sleep -Seconds $SampleIntervalSeconds
    $elapsed += $SampleIntervalSeconds
}

if ($rows.Count -gt 0) {
    $rows | Export-Csv -Path $OutCsv -NoTypeInformation -Encoding UTF8
    Write-Host ""
    Write-Host "=== Summary by Role ==="
    foreach ($grp in ($rows | Group-Object Role)) {
        $pwsStats = $grp.Group | Measure-Object PrivateWorkingSetMB -Minimum -Average -Maximum
        $wsStats = $grp.Group | Measure-Object WorkingSetMB -Minimum -Average -Maximum
        $pbStats = $grp.Group | Measure-Object PrivateBytesMB -Minimum -Average -Maximum
        $gdStats = $grp.Group | Measure-Object GPUDedicatedMB -Minimum -Average -Maximum
        Write-Host ("{0,-9} | PrivWS min/avg/max = {1}/{2}/{3} MB | WS avg/max = {4}/{5} MB | Commit avg/max = {6}/{7} MB | GPUDed avg/max = {8}/{9} MB" -f `
            $grp.Name,
            [math]::Round($pwsStats.Minimum, 2), [math]::Round($pwsStats.Average, 2), [math]::Round($pwsStats.Maximum, 2),
            [math]::Round($wsStats.Average, 2), [math]::Round($wsStats.Maximum, 2),
            [math]::Round($pbStats.Average, 2), [math]::Round($pbStats.Maximum, 2),
            [math]::Round($gdStats.Average, 2), [math]::Round($gdStats.Maximum, 2))
    }
    Write-Host "Saved profiling report to $OutCsv"
}
