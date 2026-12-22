[CmdletBinding()]
param([Parameter(Mandatory)][string]$StagingDirectory,[Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$stage = (Resolve-Path -LiteralPath $StagingDirectory).Path
$stageParent = (Resolve-Path -LiteralPath (Join-Path $root '.local/p07-windows')).Path
if ((Split-Path $stage -Parent) -ne $stageParent -or (Split-Path $stage -Leaf) -notmatch '^\.build-[a-f0-9]{32}$') { throw 'Identity edits require a fresh portable staging directory.' }
$exe = Join-Path $stage 'RefShelf.exe'
foreach ($p in @($stageParent,$stage,$exe)) { if ((Get-Item -LiteralPath $p -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Refusing staged reparse point.' } }
if ($Version -notmatch '^([0-9]+)\.([0-9]+)\.([0-9]+)(?:-alpha\.([0-9]+))?$') { throw 'Unsupported numeric app version.' }
$tuple = @(1..4 | ForEach-Object { if ($Matches[$_]) { [uint16]$Matches[$_] } else { 0 } }) -join ','
if ((Get-AuthenticodeSignature -LiteralPath $exe).Status -ne 'NotSigned') { throw 'Refusing to edit a signed or unverified executable.' }
if ([Diagnostics.FileVersionInfo]::GetVersionInfo($exe).ProductName -ne 'Electron') { throw 'Expected an unbranded pinned Electron staging copy.' }
# Hosted runners and local machines need only the installed Windows SDK, not a VS developer shell.
$kits = Get-ItemPropertyValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots' -Name KitsRoot10
$rc = Get-ChildItem -LiteralPath (Join-Path $kits 'bin') -Directory | Where-Object Name -match '^10\.0\.\d+\.\d+$' |
    Sort-Object { [version]$_.Name } -Descending | ForEach-Object { Join-Path $_.FullName 'x64/rc.exe' } |
    Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (!$rc) { throw 'Install Windows 10/11 SDK with the x64 resource compiler (rc.exe).' }
$tmp=Join-Path $stageParent ('.resources-'+[guid]::NewGuid().ToString('N'))
$null=New-Item -ItemType Directory -Path $tmp
$icon=Join-Path $tmp 'refshelf.ico'; $source=Join-Path $tmp 'app.rc'; $res=Join-Path $tmp 'app.res'
try {
    Copy-Item -LiteralPath (Join-Path $root 'apps/desktop/assets/refshelf.ico') -Destination $icon
    $lines=@(
        'LANGUAGE 9, 1','1 ICON "refshelf.ico"','1 VERSIONINFO',"FILEVERSION $tuple","PRODUCTVERSION $tuple",
        'FILEFLAGSMASK 0x3fL','FILEFLAGS 0','FILEOS 0x40004L','FILETYPE 1','FILESUBTYPE 0','BEGIN',
        'BLOCK "StringFileInfo"','BEGIN','BLOCK "040904B0"','BEGIN',
        'VALUE "ProductName", "RefShelf\0"','VALUE "FileDescription", "RefShelf\0"',
        'VALUE "InternalName", "RefShelf\0"','VALUE "OriginalFilename", "RefShelf.exe\0"',
        'VALUE "CompanyName", "RefShelf contributors\0"',
        ('VALUE "FileVersion", "'+$Version+'\0"'),('VALUE "ProductVersion", "'+$Version+'\0"'),
        'END','END','BLOCK "VarFileInfo"','BEGIN','VALUE "Translation", 0x409, 1200','END','END'
    )
    [IO.File]::WriteAllLines($source,$lines,[Text.Encoding]::ASCII)
    Push-Location -LiteralPath $tmp
    try { & $rc /nologo /fo app.res app.rc; if ($LASTEXITCODE) {throw 'Windows SDK resource compilation failed.'} } finally { Pop-Location }
    if (!('RefShelfAppResources' -as [type])) { Add-Type -Path (Join-Path $PSScriptRoot 'windows-app-resources.cs') }
    [RefShelfAppResources]::Apply($exe,$res)
    $info=[Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
    if ($info.ProductName -cne 'RefShelf' -or $info.FileDescription -cne 'RefShelf' -or $info.InternalName -cne 'RefShelf' -or $info.OriginalFilename -cne 'RefShelf.exe' -or $info.ProductVersion -cne $Version) { throw 'RefShelf version resource verification failed.' }
} finally {
    foreach ($p in @($res,$source,$icon)) { if (Test-Path -LiteralPath $p -PathType Leaf) { Remove-Item -LiteralPath $p } }
    [IO.Directory]::Delete($tmp)
}
