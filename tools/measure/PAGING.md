# Analyzing Windows paging pressure

Capture system counters with Windows Performance Monitor's typeperf utility:

    typeperf "\Memory\Available MBytes" "\Memory\Committed Bytes" "\Memory\Commit Limit" "\Memory\Pages Input/sec" "\Memory\Page Reads/sec" "\Memory\Pages Output/sec" "\Memory\Page Writes/sec" "\Paging File(_Total)\% Usage" -si 1 -sc 900 -f CSV -o memory.csv

Analyze the capture:

    python tools/measure/analyze_paging.py memory.csv
    python tools/measure/analyze_paging.py memory.csv --json --output memory-report.json

The analyzer streams the CSV and keeps only online min/average/max/last statistics. It accepts UTF-8
and UTF-16 PerfMon exports and the one-line typeperf PDH banner. The reported time range covers
timestamped rows with at least one numeric value for a supported counter. If a value has a comma but no period,
the comma is interpreted as the locale decimal separator; thousands-group separators are not supported.

Interpret the counters carefully:

- Paging File(_Total) percent usage is allocated pagefile space, not active disk I/O.
- Memory Pages Input/sec and Page Reads/sec count hard-fault page-ins from mapped files or the
  pagefile. They do not identify the source or the process.
- Memory Pages Output/sec and Page Writes/sec are system page-write counters, not proof that the
  pagefile was written.
- Correlate with per-process Private Bytes/Working Set and disk activity before attributing paging
  to LARP. The report is diagnostic and does not infer a root cause.
- Counter matching for typeperf exports expects English Windows PerfMon counter names.

## Localized Windows: capture through CIM

Windows performance-counter paths are localized. On non-English installations, use the locale-independent
CIM property names instead. Set the process name if the executable differs from larp:

    Get-Process -Name larp | Select-Object Id,Path | Format-Table -AutoSize
    $ProcessId = 12345 # replace with the PID of the game process
    $csv = Join-Path $env:TEMP 'larp-memory.csv'
    Remove-Item $csv -ErrorAction SilentlyContinue
    for ($i = 0; $i -lt 900; $i++) {
        $m = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
        $pf = Get-CimInstance Win32_PerfFormattedData_PerfOS_PagingFile | Where-Object Name -eq '_Total' | Select-Object -First 1
        $p = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object IDProcess -eq $ProcessId | Select-Object -First 1
        [pscustomobject]@{
            Timestamp = (Get-Date).ToString('o')
            AvailableMBytes = $m.AvailableMBytes
            CommittedBytes = $m.CommittedBytes
            CommitLimit = $m.CommitLimit
            PagesInputPersec = $m.PagesInputPersec
            PageReadsPersec = $m.PageReadsPersec
            PagesOutputPersec = $m.PagesOutputPersec
            PageWritesPersec = $m.PageWritesPersec
            PagefileUsagePct = $pf.PercentUsage
            ProcessPrivateBytes = $p.PrivateBytes
            ProcessWorkingSetPrivate = $p.WorkingSetPrivate
            ProcessPageFaultsPersec = $p.PageFaultsPersec
        } | Export-Csv -Path $csv -Append -NoTypeInformation -Encoding UTF8
        Start-Sleep -Seconds 1
    }
    python tools/measure/analyze_paging.py $csv

The CIM sample reports Private Bytes as commit and Working Set Private as resident private memory.
Generic process counters do not split private read/write from private write-combined GPU allocations;
use LARP's F9 memory breakdown for that detail. Process PageFaultsPersec includes soft and hard
faults; use system PagesInputPersec/PageReadsPersec for hard-fault I/O context. The process counters
are optional and do not identify which file faulted.