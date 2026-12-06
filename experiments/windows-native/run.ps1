param([string]$HeifDll, [switch]$Recycle)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$fixtures = Join-Path $repo '.local\p01\fixtures'
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
& $cargo '+1.100.1' build --locked --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'Native probe build failed' }
$probe = Join-Path $PSScriptRoot 'target\debug\refshelf-windows-probe.exe'
$reports = New-Object System.Collections.Generic.List[object]
function Invoke-Probe([string[]]$ProbeArguments) {
    $json = & $probe @ProbeArguments
    $record = $json | ConvertFrom-Json
    $reports.Add($record)
    Write-Host ($record.capability+': '+$record.status+' ('+$record.source+')')
    return $record
}
foreach ($name in 'sample.jpg','sample.png','sample.webp','sample.gif','example.heic') {
    $path = Join-Path $fixtures $name
    if (Test-Path -LiteralPath $path) { $null = Invoke-Probe -ProbeArguments @('decode',$path) }
}
$null = Invoke-Probe -ProbeArguments @('clipboard',$fixtures)
if ($HeifDll) { $null = Invoke-Probe -ProbeArguments @('heic-dll',(Join-Path $fixtures 'example.heic'),(Resolve-Path -LiteralPath $HeifDll).Path) }
if ($Recycle) {
    $record = Invoke-Probe -ProbeArguments @('recycle',$fixtures)
    if ($record.status -eq 'passed') {
        $shell = New-Object -ComObject Shell.Application
        $stem = [IO.Path]::GetFileNameWithoutExtension($record.detail.file_name)
        $items = @($shell.Namespace(10).Items() | Where-Object { $_.Name -eq $record.detail.file_name -or $_.Name -eq $stem })
        if ($items.Count -eq 1 -and [IO.File]::ReadAllText($items[0].Path) -eq "Disposable RefShelf P01 recycle test`n") {
            $record.detail | Add-Member NoteProperty confirmed_in_system_recycle_bin $true
            $record.capability = 'recycle-confirmed'
        } else {
            $record.status = 'failed'; $record.limitation = 'Exact sentinel not confirmed in system Recycle Bin'
        }
    }
}
$reports | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $repo '.local\p01\results.json') -Encoding utf8
if (@($reports | Where-Object status -eq 'failed').Count) { throw 'One or more native probes failed; inspect .local/p01/results.json' }
