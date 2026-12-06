param([switch]$DownloadHeic)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$fixtures = Join-Path $repo '.local\p01\fixtures'
New-Item -ItemType Directory -Path $fixtures -Force | Out-Null
[IO.File]::WriteAllText((Join-Path $fixtures '.refshelf-p01-sandbox'), "RefShelf P01 disposable fixtures`n")
foreach ($extension in 'png','jpg','webp') {
    & ffmpeg -y -v error -f lavfi -i 'testsrc2=size=64x48:rate=5:duration=1' -frames:v 1 (Join-Path $fixtures ("sample."+$extension))
    if ($LASTEXITCODE -ne 0) { throw "Fixture generation failed: $extension" }
}
& ffmpeg -y -v error -f lavfi -i 'testsrc2=size=64x48:rate=5:duration=1' -c:v libvpx-vp9 (Join-Path $fixtures 'sample.webm')
if ($LASTEXITCODE -ne 0) { throw 'WebM fixture generation failed' }
Copy-Item -LiteralPath (Join-Path $repo 'work\assets\pulse.gif') -Destination (Join-Path $fixtures 'sample.gif')
Copy-Item -LiteralPath (Join-Path $repo 'work\assets\flower.mp4') -Destination (Join-Path $fixtures 'sample.mp4')
# Rust's Unicode-path case uses this exact filename; keep this script ASCII for Windows PowerShell 5.
$unicodeGif = ([string][char]0x0440)+[char]0x0435+[char]0x0444+[char]0x0435+[char]0x0440+[char]0x0435+[char]0x043D+[char]0x0441+' '+[char]::ConvertFromUtf32(0x1F989)+'.gif'
Copy-Item -LiteralPath (Join-Path $fixtures 'sample.gif') -Destination (Join-Path $fixtures $unicodeGif)
Copy-Item -LiteralPath (Join-Path $fixtures 'sample.mp4') -Destination (Join-Path $fixtures 'video.mp4')
if ($DownloadHeic) {
    Invoke-WebRequest -Uri 'https://raw.githubusercontent.com/strukturag/libheif/v1.23.7/examples/example.heic' -OutFile (Join-Path $fixtures 'example.heic')
    if ((Get-FileHash -LiteralPath (Join-Path $fixtures 'example.heic') -Algorithm SHA256).Hash -ne '7F8B363E4936C0666A25F64F3A92FDA10BD8E5453BE4592530B65A55DD98F3F2') { throw 'Upstream HEIC fixture changed; inspect it before decoding' }
}
Write-Output 'Prepared small disposable fixtures in .local/p01/fixtures; no personal media used.'
