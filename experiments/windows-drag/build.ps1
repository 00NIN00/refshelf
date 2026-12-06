param([string]$OutputDirectory = (Join-Path $PSScriptRoot '..\..\.local\p01\fixtures'))
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
$OutputDirectory = (Resolve-Path -LiteralPath $OutputDirectory).Path
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$source = Join-Path $PSScriptRoot 'Program.cs'
& $compiler '/nologo' '/target:winexe' ("/out:"+(Join-Path $OutputDirectory 'drag-probe.exe')) '/reference:System.Windows.Forms.dll' '/reference:System.Drawing.dll' '/reference:System.Web.Extensions.dll' $source
if ($LASTEXITCODE -ne 0) { throw 'Drag probe compilation failed' }
Write-Output 'Built disposable native drag probe; no library or desktop application created.'
