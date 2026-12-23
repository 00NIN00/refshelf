[CmdletBinding()]
param([switch]$InstallDependencies)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or $PSVersionTable.PSVersion.Major -lt 7) { throw 'Use PowerShell 7 on Windows x64.' }
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$utf8 = [Text.UTF8Encoding]::new($false)
$version = '0.1.0-alpha.3'
$baseName = "RefShelf-$version-windows-x64"
$ordinal = [StringComparison]::OrdinalIgnoreCase

function Assert-Child([string]$Parent, [string]$Item) {
    $abs = [IO.Path]::GetFullPath($Item)
    if (!$abs.StartsWith($Parent + '\', $ordinal)) { throw "Path escaped allowed directory: $Item" }
    for ($q = $abs; $q -ne $Parent; $q = Split-Path -Path $q -Parent) {
        if ((Test-Path -LiteralPath $q) -and ((Get-Item -LiteralPath $q -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Reparse point encountered: $q"
        }
    }
    return $abs
}
function Repo([string]$Path) { Assert-Child $root (Join-Path $root $Path) }
function Run-Git([string[]]$Arguments) {
    $value = @(& git.exe -C $root @Arguments)
    if ($LASTEXITCODE -ne 0) { throw "Git check failed: $Arguments" }
    return $value
}
function Digest([string]$File) { (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant() }
function Inventory([string]$Package) {
    $files = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
    foreach ($entry in Get-ChildItem -LiteralPath $Package -Force -Recurse) {
        if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Reparse point in payload: $($entry.Name)" }
        if ($entry.PSIsContainer) { continue }
        $relative = [IO.Path]::GetRelativePath($Package,$entry.FullName).Replace('\','/')
        if ($relative -eq 'SHA256SUMS') { continue }
        if ($relative -notmatch '^[A-Za-z0-9._/-]+$' -or
            $relative -match '(^|/)(?:\.[^/]*|node_modules|target|work|media|cache|backups)(?:/|$)' -or
            $relative -match '(?i)(?:^|/)(?:ffmpeg\.exe|heif\.dll|libde265\.dll|catalog\.sqlite(?:[^/]*)|[^/]+\.test\.[^/]+|[^/]+\.(?:pdb|map))$') {
            throw "Unexpected payload path: $relative"
        }
        if ($entry.Length -eq 0) { throw "Empty package file: $relative" }
        $files.Add($relative, (Digest $entry.FullName))
    }
    return ,$files
}
function Verify-Manifest([string]$Package, $Files) {
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($line in [IO.File]::ReadAllLines((Join-Path $Package 'SHA256SUMS'),$utf8)) {
        if ($line -cnotmatch '^([0-9a-f]{64})  ([A-Za-z0-9._/-]+)$') { throw 'Malformed inner checksum' }
        $expected = $Matches[1]; $name = $Matches[2]
        if (!$seen.Add($name) -or !$Files.ContainsKey($name) -or $Files[$name] -cne $expected) {
            throw "Inner checksum mismatch: $name"
        }
    }
    if ($seen.Count -ne $Files.Count) { throw 'Unlisted or missing payload files' }
}
function Invoke-CLI([string]$Exe,[string[]]$Arguments) {
    $raw = & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Extracted CLI failed: $($Arguments[0])" }
    return ($raw -join [Environment]::NewLine)
}

if (@(Run-Git @('status','--porcelain','--untracked-files=normal')).Count) { throw 'Alpha packaging requires a clean commit.' }
$revision = ((Run-Git @('rev-parse','HEAD')) -join '').Trim()
if ($revision -cnotmatch '^[0-9a-f]{40}$') { throw 'Invalid source commit.' }
$null = Run-Git @('check-ignore','--','.local/p10-windows/package-probe')
$nonce = [guid]::NewGuid().ToString('N')
$session = Repo ".local/p10-windows/$($revision.Substring(0,7))-$($nonce.Substring(0,8))"
if (Test-Path -LiteralPath $session) { throw 'Refusing to overwrite an existing output.' }
$null = [IO.Directory]::CreateDirectory($session)

$desktopManifest = Get-Content -LiteralPath (Repo 'apps/desktop/package.json') -Raw | ConvertFrom-Json
if ($desktopManifest.version -cne $version) { throw 'Desktop alpha version and artifact name disagree.' }
$cargoCommand = Get-Command cargo.exe -ErrorAction SilentlyContinue
$cargoPath = if ($cargoCommand) { $cargoCommand.Source } else { Join-Path $HOME '.cargo/bin/cargo.exe' }
if (!(Test-Path -LiteralPath $cargoPath -PathType Leaf)) { throw 'Pinned local cargo not found.' }

# The private packager performs the pinned Electron/Vite/Cargo build in a fresh directory.
$stageName = "RefShelf-P10-stage-$nonce"
& (Repo 'tools/package-windows-portable.ps1') -Name $stageName -InstallDependencies:$InstallDependencies
$stage = Repo ".local/p07-windows/$stageName"
$buildPath = Join-Path $stage 'BUILD-INFO.json'
$build = Get-Content -LiteralPath $buildPath -Raw | ConvertFrom-Json -AsHashtable
if ($build.source_commit -cne $revision -or $build.source_dirty -or $build.signed -or $build.bundled_optional_codecs.Count) {
    throw 'Unexpected portable build metadata.'
}
Verify-Manifest $stage (Inventory $stage)
foreach ($exe in @((Join-Path $stage 'RefShelf.exe'),(Join-Path $stage 'resources/refshelf.exe'))) {
    if ((Get-AuthenticodeSignature -LiteralPath $exe).Status -ne 'NotSigned') { throw 'Signature status changed; review release documentation.' }
}
$build.kind = 'Windows alpha portable'
$build.release_version = $version
[IO.File]::WriteAllText($buildPath, (($build | ConvertTo-Json -Depth 6) + [Environment]::NewLine), $utf8)
[IO.File]::Copy((Repo 'docs/P10-QUICKSTART.md'), (Join-Path $stage 'START-HERE.md'), $true)
& node.exe (Repo 'tools/windows-alpha-licenses.cjs') $stage $cargoPath
if ($LASTEXITCODE -ne 0) { throw 'Runtime license inventory failed; alpha archive not created.' }
$files = Inventory $stage
[string[]]$names = $files.Keys
[Array]::Sort($names,[StringComparer]::Ordinal)
$manifest = Join-Path $stage 'SHA256SUMS'
[IO.File]::WriteAllLines($manifest, [string[]]@($names.ForEach({ "$($files[$_])  $_" })), $utf8)
Verify-Manifest $stage $files
$files.Add('SHA256SUMS',(Digest $manifest))

# The ZIP is flat at extraction root and contains only the validated package. A fixed ZIP timestamp
# stabilizes this step, not the upstream toolchain's binary output across separate builds.
[string[]]$names = $files.Keys
[Array]::Sort($names,[StringComparer]::Ordinal)
$zipPath = Join-Path $session "$baseName.zip"
$stream = [IO.File]::Open($zipPath,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
try {
    $zip = [IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create,$true)
    try {
        foreach ($name in $names) {
            $entry = $zip.CreateEntry($name,[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime = [DateTimeOffset]::new(1980,1,1,0,0,0,[TimeSpan]::Zero)
            $source = [IO.File]::OpenRead((Join-Path $stage $name))
            try { $dest = $entry.Open(); try { $source.CopyTo($dest) } finally { $dest.Dispose() } }
            finally { $source.Dispose() }
        }
    } finally { $zip.Dispose() }
} finally { $stream.Dispose() }

# Re-open independently and extract with an exact name allowlist into a new owned directory.
# No entry may overwrite another, write via a junction, or escape the owned directory.
$extractName = 'extracted ' + [char]0x0410
$extract = Assert-Child $session (Join-Path $session $extractName)
if (Test-Path -LiteralPath $extract) { throw 'Extraction destination already exists.' }
$null = [IO.Directory]::CreateDirectory($extract)
$zip = [IO.Compression.ZipFile]::OpenRead($zipPath)
try {
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($entry in $zip.Entries) {
        $name = $entry.FullName
        if (!$files.ContainsKey($name) -or !$seen.Add($name) -or $name -match '(^|/)\.\.?(/|$)|[\\:]|^/' -or
            $entry.Length -ne (Get-Item -LiteralPath (Join-Path $stage $name)).Length) {
            throw "Unexpected ZIP entry: $name"
        }
        $target = Assert-Child $extract (Join-Path $extract $name)
        $null = [IO.Directory]::CreateDirectory((Split-Path -Parent $target))
        $dest = [IO.File]::Open($target,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try { $source = $entry.Open(); try { $source.CopyTo($dest) } finally { $source.Dispose() } }
        finally { $dest.Dispose() }
        if ((Digest $target) -cne $files[$name]) { throw "Extracted ZIP content mismatch: $name" }
    }
    if ($seen.Count -ne $files.Count) { throw 'ZIP omitted payload files.' }
} finally { $zip.Dispose() }
Verify-Manifest $extract (Inventory $extract)

$identity = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $extract 'RefShelf.exe'))
if ($identity.ProductName -cne 'RefShelf' -or $identity.FileDescription -cne 'RefShelf' -or $identity.InternalName -cne 'RefShelf' -or $identity.OriginalFilename -cne 'RefShelf.exe' -or $identity.ProductVersion -cne $version) { throw 'Incorrect extracted Windows app identity.' }
if ((Digest (Join-Path $extract 'resources/app/assets/refshelf.png')) -ne (Digest (Repo 'apps/desktop/assets/refshelf.png'))) { throw 'Incorrect extracted window icon.' }
$cli = Join-Path $extract 'resources/refshelf.exe'
$help = Invoke-CLI $cli @('--help')
$reported = Invoke-CLI $cli @('--version','--json') | ConvertFrom-Json
if (!$help.Contains('refshelf') -or $reported.name -cne 'refshelf' -or $reported.version -cne $version -or
    $reported.api_version -ne 1 -or $reported.catalog_schema_version -lt 1) {
    throw 'Extracted CLI usage/version contract failed.'
}
$caps = Invoke-CLI $cli @('capabilities','--json') | ConvertFrom-Json
if ($caps.codecs.probe -cne 'file_presence_only' -or $caps.codecs.ffmpeg.exe_present -ne $false -or
    $caps.codecs.heif_import.decoder_files_present -ne $false -or $caps.codecs.heif_import.desktop_preview_supported -ne $false) {
    throw 'Unexpected optional codec contract in the extracted ZIP.'
}
$library = Assert-Child $session (Join-Path $session ('smoke ' + [char]0x0410))
$null = [IO.Directory]::CreateDirectory($library)
$null = (Invoke-CLI $cli @('library','init',$library,'--json')) | ConvertFrom-Json
$null = (Invoke-CLI $cli @('library','check',$library,'--json')) | ConvertFrom-Json
# Verify source bytes and excluded siblings through the actual extracted CLI.
& node.exe (Repo 'tools/test-windows-source-integrity.cjs') $cli $session
if ($LASTEXITCODE -ne 0) { throw 'Extracted CLI source-integrity regression failed.' }

if (((Run-Git @('rev-parse','HEAD')) -join '').Trim() -cne $revision -or @(Run-Git @('status','--porcelain','--untracked-files=normal')).Count) {
    throw 'Source changed during packaging; do not use this artifact.'
}
$outer = Digest $zipPath
$shaPath = "$zipPath.sha256"
[IO.File]::WriteAllText($shaPath, ($outer + '  ' + [IO.Path]::GetFileName($zipPath) + [Environment]::NewLine), $utf8)
Write-Output ("ALPHA_ZIP=" + $zipPath)
Write-Output ("ALPHA_SHA256=" + $outer)
Write-Output ("ALPHA_EXTRACTED=" + $extract)
Write-Output ("ALPHA_PAYLOADS=" + ($files.Count - 1))
Write-Output 'Extracted CLI help/version/capabilities/init/check and source preservation passed. GUI and clean Windows validation are separate.'
