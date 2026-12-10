$ErrorActionPreference = 'Stop'
$root = Join-Path $env:RUNNER_TEMP 'probe variants'
$pkg = Join-Path $root 'package [1]'
$decoy = Join-Path $root 'package 1'
foreach ($dir in $pkg, $decoy) { [IO.Directory]::CreateDirectory($dir) | Out-Null }
Set-Location -LiteralPath $pkg
foreach ($variant in 'raw','once','twice','thrice','class','short') {
    $out = Join-Path $pkg ("$variant.out")
    $err = Join-Path $pkg ("$variant.err")
    foreach ($f in $out, $err) { [IO.File]::WriteAllText($f, '') }
    $argsForStart = @{}
    foreach ($pair in @{'WorkingDirectory'=$pkg;'RedirectStandardOutput'=$out;'RedirectStandardError'=$err}.GetEnumerator()) {
        $p = $pair.Value
        $escape = [Management.Automation.WildcardPattern]
        if ($variant -in 'once','twice','thrice') { $p = $escape::Escape($p) }
        if ($variant -in 'twice','thrice') { $p = $escape::Escape($p) }
        if ($variant -eq 'thrice') { $p = $escape::Escape($p) }
        if ($variant -eq 'class') { $p = $p.Replace('[','[[]') }
        if ($variant -eq 'short') {
            $fso = New-Object -ComObject Scripting.FileSystemObject
            $p = if ($pair.Key -eq 'WorkingDirectory') { $fso.GetFolder($p).ShortPath } else { $fso.GetFile($p).ShortPath }
        }
        $argsForStart[$pair.Key] = $p
    }
    try {
        $child = Start-Process -FilePath $env:ComSpec -ArgumentList '/d /c cd' -NoNewWindow -PassThru @argsForStart
        $child.WaitForExit()
        Write-Host "$variant : out='$([IO.File]::ReadAllText($out).Trim())' cwd='$pkg'"
    } catch { Write-Host "$variant : $($_.Exception.Message)" }
}
