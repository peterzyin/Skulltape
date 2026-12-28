# Fills runtime\ with everything the app needs: OBS, FFmpeg and skulltape-rec.exe itself. And target\tools\
# with NSIS, which makes the installer.
# Run it on a fresh clone, and again after a change to crates\recorder.
$ErrorActionPreference = 'Stop'
$obsVersion = '32.1.0' # the version that libobs-wrapper is built against

$root = Split-Path $PSScriptRoot
$runtime = Join-Path $root 'runtime'
New-Item -ItemType Directory -Force $runtime | Out-Null

function Invoke-Tool($name) {
    & $name @args
    if ($LASTEXITCODE -ne 0) { throw "$name failed with exit code $LASTEXITCODE" }
}

if (Test-Path "$runtime\obs.dll") {
    Write-Host "OBS is already in $runtime"
} else {
    if (-not (Get-Command cargo-obs-build -ErrorAction SilentlyContinue)) {
        Invoke-Tool cargo install cargo-obs-build --version 3.0.0 --locked
    }
    Invoke-Tool cargo-obs-build build --out-dir $runtime --cache-dir "$runtime\.obs-cache" --tag $obsVersion --remove-pdbs
}

# Checked, because these programs go to other PCs too. The shared build is half the size of the usual one.
$downloads = @(
    @{
        Have = "$runtime\avcodec-62.dll"; Take = '*\bin'; To = $runtime
        Url = 'https://github.com/GyanD/codexffmpeg/releases/download/8.1.2/ffmpeg-8.1.2-full_build-shared.zip'
        Sha256 = '274923c68904a9b76c73b908f57923dafba81155856cd742138515ded570d066'
    }
    @{
        Have = "$root\target\tools\nsis-3.11\makensis.exe"; Take = '.'; To = "$root\target\tools"
        Url = 'https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.11/nsis-3.11.zip'
        Sha256 = 'c7d27f780ddb6cffb4730138cd1591e841f4b7edb155856901cdf5f214394fa1'
    }
)
foreach ($d in $downloads) {
    if (Test-Path $d.Have) { continue }
    $temp = Join-Path $env:TEMP "skulltape-setup-$(New-Guid)"
    New-Item -ItemType Directory $temp | Out-Null
    try {
        Invoke-Tool curl.exe -sSL --fail --retry 5 --retry-all-errors -o "$temp\file.zip" $d.Url
        if ((Get-FileHash "$temp\file.zip" -Algorithm SHA256).Hash -ne $d.Sha256) { throw "$($d.Url) is not the expected file" }
        Expand-Archive "$temp\file.zip" "$temp\files"
        New-Item -ItemType Directory -Force $d.To | Out-Null
        Copy-Item (Join-Path (Resolve-Path "$temp\files\$($d.Take)") '*') $d.To -Recurse -Force -Exclude ffplay.exe
    } finally {
        Remove-Item -Recurse -Force $temp
    }
}

# OBS and the recorder need these. Most gaming PCs have them, but a fresh Windows does not.
foreach ($dll in 'vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll') {
    Copy-Item "$env:SystemRoot\System32\$dll" $runtime
}

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
Push-Location $root
try {
    Invoke-Tool cargo build --release -p skulltape-recorder --bin skulltape-rec
    Copy-Item (Join-Path $target 'release\skulltape-rec.exe') $runtime
} finally {
    Pop-Location
}
Write-Host "Ready: $runtime\skulltape-rec.exe"
