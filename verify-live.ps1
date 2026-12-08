$ErrorActionPreference = 'Stop'
$harness = $PSScriptRoot
$env:CARGO_TARGET_DIR = Join-Path $harness 'target'
$python = (Get-Command python.exe).Source

function Check-Exit($operation) {
    if ($LASTEXITCODE -ne 0) { throw "$operation exited $LASTEXITCODE" }
}
function Collect-Archive($root, $stage, $variant) {
    $exe = Join-Path $root 'bin\larp.exe'
    & $exe zip-logs
    Check-Exit 'zip-logs'
    $archive = @(Get-ChildItem (Join-Path $root 'logs\larp-logs-*.zip'))
    if ($archive.Count -ne 1) { throw "Expected one archive for $stage" }
    & $python (Join-Path $harness 'live-log.py') verify $archive[0].FullName $stage $variant
    Check-Exit 'archive verification'
    Move-Item -LiteralPath $archive[0].FullName -Destination (Join-Path $root "$stage.zip")
}
foreach ($pair in @('base=dfb857461bb539e645abc4ef4e2f17bf2c0bb257', 'pr=59ca28dba6439f025376ca015a0a21ab1094eee2')) {
    $variant, $sha = $pair.Split('=')
    $source = Join-Path $env:RUNNER_TEMP "source-$variant"
    & git worktree add --detach $source $sha
    Check-Exit 'worktree add'
    Push-Location $source
    try {
        if ((& git rev-parse HEAD) -ne $sha) { throw 'Wrong source' }
        & cargo build --locked -p larp
        Check-Exit 'cargo build'
    } finally { Pop-Location }
    $root = Join-Path $env:RUNNER_TEMP "package-$variant"
    $env:LARP_DATA_DIR = Join-Path $root 'data'
    $env:LARP_LOG_FIXTURE = $root
    $bin = New-Item -ItemType Directory (Join-Path $root 'bin') -Force
    $logs = New-Item -ItemType Directory (Join-Path $root 'logs')
    Copy-Item (Join-Path $env:CARGO_TARGET_DIR 'debug\larp.exe') $bin.FullName
    $log = Join-Path $logs.FullName 'play.log'
    Set-Content -LiteralPath (Join-Path $logs.FullName 'unrelated.err') -Value 'omit me'
    $writer = Join-Path $harness 'live-log.py'
    $child = Start-Process -FilePath $python -ArgumentList @('-u', ('"' + $writer + '"'), 'write') -NoNewWindow -PassThru -RedirectStandardOutput $log -RedirectStandardError "$log.err"
    $null = $child.Handle
    try {
        $ready = Join-Path $root 'ready'
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        while (!(Test-Path $ready) -and !$child.HasExited -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 50 }
        if (!(Test-Path $ready) -or $child.HasExited) { throw 'Live writer did not become ready' }
        Collect-Archive $root live $variant
        $binLogs = New-Item -ItemType Directory (Join-Path $bin.FullName 'logs')
        Set-Content -LiteralPath (Join-Path $binLogs.FullName 'play.log.err') -Value 'secondary-stderr' -Encoding ascii
        Collect-Archive $root both $variant
        if ($child.HasExited) { throw 'The writer exited during the live capture' }
        Remove-Item -LiteralPath (Join-Path $binLogs.FullName 'play.log.err')
    } finally {
        Set-Content -LiteralPath (Join-Path $root 'finish') -Value done
        if (!$child.WaitForExit(10000)) { $child.Kill(); throw 'Writer did not exit' }
    }
    if ($child.ExitCode -ne 0) { throw "Writer failed: $($child.ExitCode)" }
    Get-Content "$log.err" | Add-Content $log
    Remove-Item -LiteralPath "$log.err"
    Collect-Archive $root merged $variant
}
