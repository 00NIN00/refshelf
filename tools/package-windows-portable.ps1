[CmdletBinding()]
param(
    [ValidatePattern('^[A-Za-z0-9][A-Za-z0-9._-]{0,62}$')][string]$Name,
    [switch]$InstallDependencies,
    [switch]$AllowDirty
)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Windows x64 is required.' }
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$utf8 = [Text.UTF8Encoding]::new($false)

function Scoped([string]$Path) {
    $abs = [IO.Path]::GetFullPath($Path)
    if (!$abs.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) { throw "Path outside the worktree: $abs" }
    for ($q = $abs; $q -ne $root; $q = Split-Path -Path $q -Parent) {
        if ((Test-Path -LiteralPath $q) -and ((Get-Item -LiteralPath $q -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Reparse points are not allowed: $q"
        }
    }
    return $abs
}
function Assert-Tree([string]$Path) {
    $null = Scoped $Path
    if (!(Test-Path -LiteralPath $Path -PathType Container)) { throw "Missing directory: $Path" }
    $link = Get-ChildItem -LiteralPath $Path -Force -Recurse | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint } | Select-Object -First 1
    if ($link) { throw "Reparse point in package input: $($link.FullName)" }
}
function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed ($LASTEXITCODE)." }
}
function Copy-CheckedFile([string]$Source, [string]$Destination) {
    $null = Scoped $Source
    $null = Scoped $Destination
    if (!(Test-Path -LiteralPath $Source -PathType Leaf)) { throw "Missing package input: $Source" }
    if (Test-Path -LiteralPath $Destination) { throw "Refusing to overwrite: $Destination" }
    Copy-Item -LiteralPath $Source -Destination $Destination
    if ((Get-FileHash -LiteralPath $Source).Hash -ne (Get-FileHash -LiteralPath $Destination).Hash) { throw "Copy digest mismatch: $Destination" }
}

$revision = (@(& git.exe -C $root rev-parse HEAD) -join '').Trim()
if ($LASTEXITCODE -ne 0 -or $revision -notmatch '^[0-9a-f]{40}$') { throw 'Cannot identify source commit.' }
$state = @(& git.exe -C $root status --porcelain --untracked-files=normal)
if ($LASTEXITCODE -ne 0) { throw 'Cannot inspect source state.' }
$dirty = $state.Count -ne 0
if ($dirty -and !$AllowDirty) { throw 'A G4 package requires a clean local commit. -AllowDirty is for engineering smoke only.' }

$packageRoot = Scoped (Join-Path $root '.local\p07-windows')
& git.exe -C $root check-ignore -q -- '.local/p07-windows/package-probe'
if ($LASTEXITCODE -ne 0) { throw 'Portable output must be ignored by Git.' }
if (!$Name) { $Name = 'RefShelf-Windows-x64-' + $revision.Substring(0, 7) + '-' + [Guid]::NewGuid().ToString('N').Substring(0, 8) }
if ($Name.EndsWith('.')) { throw 'Package name cannot end in a period.' }
$out = Scoped (Join-Path $packageRoot $Name)
if (Test-Path -LiteralPath $out) { throw "Refusing to overwrite existing output: $out" }

$desktop = Scoped (Join-Path $root 'apps\desktop')
$target = Scoped (Join-Path $root 'target')
$targetTriple = 'x86_64-pc-windows-msvc'
$rust = Get-Command cargo.exe -ErrorAction SilentlyContinue
$cargoPath = if ($rust) { $rust.Source } else { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
if (!(Test-Path -LiteralPath $cargoPath -PathType Leaf)) { throw 'Install the pinned Rustup toolchain first.' }
$nodeVersion = (& node.exe -p 'process.versions.node').Trim()
if ($LASTEXITCODE -ne 0 -or $nodeVersion -notmatch '^24\.') { throw 'Use Node.js 24.x.' }
$hostArch = (& node.exe -p 'process.arch').Trim()
if ($LASTEXITCODE -ne 0 -or $hostArch -ne 'x64') { throw 'Use an x64 build host and Node.' }

Push-Location -LiteralPath $desktop
try {
    if ($InstallDependencies) {
        $modules = Scoped (Join-Path $desktop 'node_modules')
        if (Test-Path -LiteralPath $modules) { throw '-InstallDependencies only provisions a missing node_modules; prepare a clean isolated checkout if already present.' }
        Invoke-Checked 'npm.cmd' @('ci', '--ignore-scripts')
        Invoke-Checked 'node.exe' @('node_modules/electron/install.js')
    }
    $pkg = Get-Content -Raw -Encoding utf8 -LiteralPath (Join-Path $desktop 'package.json') | ConvertFrom-Json
    $pinsJson = & node.exe -e "const f=JSON.parse(require('node:fs').readFileSync('package-lock.json','utf8'));const names=['electron','vite','react','react-dom'];const pins=Object.fromEntries(names.map(n=>[n,f.packages?.['node_modules/'+n]?.version]));if(names.some(n=>typeof pins[n]!=='string'))process.exit(1);process.stdout.write(JSON.stringify(pins));"
    if ($LASTEXITCODE -ne 0) { throw 'Unable to read four pinned desktop dependency versions.' }
    $pins = $pinsJson | ConvertFrom-Json
    $modules = Scoped (Join-Path $desktop 'node_modules')
    $electron = Scoped (Join-Path $modules 'electron\dist')
    if (!(Test-Path -LiteralPath (Join-Path $electron 'electron.exe') -PathType Leaf)) { throw 'Pinned Electron runtime not present. Prepare locked dependencies or use -InstallDependencies in a clean checkout.' }
    foreach ($dep in @('electron','vite','react','react-dom')) {
        $pin = $pins.PSObject.Properties[$dep].Value
        $depPath = Scoped (Join-Path $modules "$dep\package.json")
        $local = (Get-Content -Raw -Encoding utf8 -LiteralPath $depPath | ConvertFrom-Json).version
        if (!$pin -or $local -ne $pin) { throw "Version mismatch for $dep (locked $pin, installed $local)." }
    }
    $electronVersion = (Get-Content -Raw -Encoding ascii -LiteralPath (Join-Path $electron 'version')).Trim()
    if ($electronVersion -ne $pkg.devDependencies.electron) { throw 'Electron runtime and pin do not match.' }
    Assert-Tree $electron
    # Build outside the developer's existing dist, which may be in use.
    if (!(Test-Path -LiteralPath $packageRoot)) { $null = New-Item -ItemType Directory -Path $packageRoot }
    $stage = Scoped (Join-Path $packageRoot ('.build-' + [Guid]::NewGuid().ToString('N')))
    $null = New-Item -ItemType Directory -Path $stage
    $renderer = Scoped (Join-Path $stage 'resources\app\dist')
    Invoke-Checked 'node.exe' @('node_modules/vite/bin/vite.js', 'build', '--outDir', $renderer)
    Assert-Tree $renderer
    if (!(Test-Path -LiteralPath (Join-Path $renderer 'index.html') -PathType Leaf)) { throw 'Renderer build missing index.html.' }
} finally { Pop-Location }

Push-Location -LiteralPath $root
try {
    $rustVersion = (& $cargoPath --version).Trim()
    if ($LASTEXITCODE -ne 0 -or $rustVersion -notmatch '^cargo 1\.100\.1\b') { throw 'Use the pinned cargo 1.100.1 toolchain.' }
    Invoke-Checked $cargoPath @('build','--locked','--release','--target',$targetTriple,'--target-dir',$target,'-p','refshelf')
} finally { Pop-Location }

foreach ($entry in Get-ChildItem -LiteralPath $electron -Force) {
    if ($entry.Name -in @('electron.exe','resources')) { continue }
    Copy-Item -LiteralPath $entry.FullName -Destination $stage -Recurse
}
Copy-CheckedFile (Join-Path $electron 'electron.exe') (Join-Path $stage 'RefShelf.exe')
& (Join-Path $PSScriptRoot 'set-windows-app-identity.ps1') -StagingDirectory $stage -Version $pkg.version
$resources = Join-Path $stage 'resources'
$app = Join-Path $resources 'app'
$null = New-Item -ItemType Directory -Path (Join-Path $app 'src\main'), (Join-Path $app 'src\preload')
$originalResources = Join-Path $electron 'resources'
if (Test-Path -LiteralPath $originalResources) {
    foreach ($entry in Get-ChildItem -LiteralPath $originalResources -Force) {
        if ($entry.Name -in @('default_app.asar','app','app.asar')) { continue }
        Copy-Item -LiteralPath $entry.FullName -Destination $resources -Recurse
    }
}
Copy-CheckedFile (Join-Path $target "$targetTriple\release\refshelf.exe") (Join-Path $resources 'refshelf.exe')
foreach ($part in @('main','preload')) {
    $dir = Join-Path $desktop "src\$part"
    Assert-Tree $dir
    foreach ($file in Get-ChildItem -LiteralPath $dir -File) {
        if ($file.Name -match '\.test\.' -or $file.Extension -notin @('.cjs','.js','.json')) { continue }
        Copy-CheckedFile $file.FullName (Join-Path $app "src\$part\$($file.Name)")
    }
    if (!(Test-Path -LiteralPath (Join-Path $app "src\$part\index.cjs") -PathType Leaf)) { throw "Missing runtime entry: $part" }
}

$null = New-Item -ItemType Directory -Path (Join-Path $app 'assets')
Copy-CheckedFile (Join-Path $desktop 'assets/refshelf.png') (Join-Path $app 'assets/refshelf.png')
$runtime = [ordered]@{name=$pkg.name;productName=$pkg.productName;version=$pkg.version;main=$pkg.main;private=$true;license=$pkg.license}
[IO.File]::WriteAllText((Join-Path $app 'package.json'), ($runtime | ConvertTo-Json), $utf8)
Copy-CheckedFile (Join-Path $root 'LICENSE') (Join-Path $stage 'REFSHELF-LICENSE.txt')
Copy-CheckedFile (Join-Path $root 'THIRD_PARTY_NOTICES.md') (Join-Path $stage 'THIRD_PARTY_NOTICES.md')
Copy-CheckedFile (Join-Path $root 'docs\P07-WINDOWS-PORTABLE.md') (Join-Path $stage 'START-HERE.md')
foreach ($dep in @('react','react-dom')) {
    Copy-CheckedFile (Join-Path $modules "$dep\LICENSE") (Join-Path $stage "$dep-LICENSE.txt")
}
$build = [ordered]@{
    product='RefShelf'; platform='Windows x64'; kind='private portable preview'; signed=$false
    source_commit=$revision; source_dirty=$dirty; electron=$electronVersion; node=$nodeVersion; cargo=$rustVersion
    backend='resources/refshelf.exe'; bundled_optional_codecs=@()
}
[IO.File]::WriteAllText((Join-Path $stage 'BUILD-INFO.json'), ($build | ConvertTo-Json), $utf8)
Assert-Tree $stage
$manifest = @(Get-ChildItem -LiteralPath $stage -File -Force -Recurse | ForEach-Object {
    $relative = $_.FullName.Substring($stage.Length + 1).Replace('\','/')
    $digest = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$digest  $relative"
} | Sort-Object)
[IO.File]::WriteAllLines((Join-Path $stage 'SHA256SUMS'), [string[]]$manifest, $utf8)
if (Test-Path -LiteralPath $out) { throw "Output appeared during build; retained separate staging area: $stage" }
[IO.Directory]::Move($stage, $out)
Write-Output "Private portable package: $out"
