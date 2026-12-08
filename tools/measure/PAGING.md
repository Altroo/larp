# Analyzing Windows paging pressure

Capture system counters with Windows Performance Monitor's typeperf utility:

    typeperf "\Memory\Available MBytes" "\Memory\Committed Bytes" "\Memory\Commit Limit" "\Memory\Pages Input/sec" "\Memory\Page Reads/sec" "\Memory\Pages Output/sec" "\Memory\Page Writes/sec" "\Paging File(_Total)\% Usage" -si 1 -sc 900 -f CSV -o memory.csv

Analyze the capture:

    python tools/measure/analyze_paging.py memory.csv
    python tools/measure/analyze_paging.py memory.csv --json --output memory-report.json

The analyzer streams the CSV and keeps only online min/average/max/last statistics. It accepts UTF-8
and UTF-16 PerfMon exports and the one-line typeperf PDH banner.

Interpret the counters carefully:

- Paging File(_Total) percent usage is allocated pagefile space, not active disk I/O.
- Memory Pages Input/sec and Page Reads/sec count hard-fault page-ins from mapped files or the
  pagefile. They do not identify the source or the process.
- Memory Pages Output/sec and Page Writes/sec are system page-write counters, not proof that the
  pagefile was written.
- Correlate with per-process Private Bytes/Working Set and disk activity before attributing paging
  to LARP. The report is diagnostic and does not infer a root cause.
- Counter matching currently expects English Windows PerfMon counter names.