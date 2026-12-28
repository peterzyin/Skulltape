# Builds Skulltape for other PCs: out\app\ holds the finished program as it is installed, and
# out\Skulltape-<version>-setup.exe installs it.
# Needs a filled runtime folder (scripts\setup.ps1). Quit a Skulltape that runs from out\app first.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$app = "$root\out\app"
$built = "$root\target\ship"

function Invoke-Tool($name) {
    & $name @args
    if ($LASTEXITCODE -ne 0) { throw "$name failed with exit code $LASTEXITCODE" }
}

# Error messages would otherwise contain the folders of the PC it was built on.
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~ -Clink-arg=/PDBALTPATH:%_PDB%"
$env:CARGO_TARGET_DIR = $built
# Before the long build: its files could not be replaced.
if (Get-Process skulltape*, obs-* -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$app\*" }) {
    throw "Skulltape is running from $app. Quit it in the tray first."
}

Push-Location $root
try {
    # npm.cmd, because npm.ps1 of npm 11 reads its arguments from the text of the call and finds `@args` there.
    Invoke-Tool npm.cmd --prefix ui run build
    Invoke-Tool cargo build --release --config 'profile.release.strip=true' -p skulltape-recorder --bin skulltape-rec
    Invoke-Tool cargo build --release --config 'profile.release.strip=true' -p skulltape-cli
    Invoke-Tool cargo build --release --manifest-path src-tauri\Cargo.toml --features tauri/custom-protocol
} finally {
    Pop-Location
    Remove-Item Env:RUSTFLAGS, Env:CARGO_TARGET_DIR
}

if (Test-Path $app) { Remove-Item -Recurse -Force $app }
New-Item -ItemType Directory $app | Out-Null
Get-ChildItem "$root\runtime" -Force |
    Where-Object { $_.Name -ne '.obs-cache' -and $_.Extension -notin '.pdb', '.log' } |
    Copy-Item -Destination $app -Recurse
Get-ChildItem $app -Recurse -Filter *.pdb | Remove-Item
Copy-Item "$built\release\skulltape-rec.exe", "$built\release\skulltape-cli.exe", "$built\release\skulltape.exe", "$root\LICENSE", "$root\src-tauri\icons\icon.png" $app

# What we pass on comes with its licenses.
$notices = [Text.StringBuilder]::new([IO.File]::ReadAllText("$root\docs\THIRD-PARTY.md"))
foreach ($font in 'inter', 'jetbrains-mono') {
    [void]$notices.Append("`n`n==== Font: $font`n`n" + [IO.File]::ReadAllText("$root\ui\node_modules\@fontsource\$font\LICENSE"))
}
foreach ($file in Get-ChildItem "$root\crates\effects\assets\*-LICENSE.txt") {
    [void]$notices.Append("`n`n==== Font: $($file.Name -replace '-LICENSE.txt')`n`n" + [IO.File]::ReadAllText($file.FullName))
}
$registry = Get-ChildItem "$(if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" })\registry\src" -Directory
$users = [ordered]@{} # license text -> the crates that have it
foreach ($manifest in "$root\src-tauri\Cargo.toml", "$root\crates\recorder\Cargo.toml") {
    $tree = cargo tree --manifest-path $manifest -e normal --prefix none --format '{p}'
    if ($LASTEXITCODE -ne 0) { throw 'cargo tree failed' }
    foreach ($crate in $tree | ForEach-Object { ($_ -split ' ')[0, 1] -join '-' -replace '-v(?=\d)', '-' } | Sort-Object -Unique) {
        foreach ($file in $registry | ForEach-Object { Get-ChildItem "$($_.FullName)\$crate\*" -File -Include LICENSE*, LICENCE*, COPYING*, NOTICE* -ErrorAction SilentlyContinue }) {
            $text = [IO.File]::ReadAllText($file.FullName).Trim()
            if (-not $users.Contains($text)) { $users[$text] = [Collections.Generic.SortedSet[string]]::new() }
            [void]$users[$text].Add($crate)
        }
    }
}
foreach ($text in $users.Keys) { [void]$notices.Append("`n`n==== $($users[$text] -join ', ')`n`n$text") }
[IO.File]::WriteAllText("$app\THIRD-PARTY.txt", $notices.ToString())

# Nothing private may leave this PC.
$name = [regex]::Escape($env:USERNAME)
foreach ($exe in 'skulltape.exe', 'skulltape-rec.exe', 'skulltape-cli.exe') {
    $text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes("$app\$exe"))
    $found = [regex]::Matches($text, "[\w:\\/ .~-]*[\\/]$name[\\/][\w\\/ .-]*") | Select-Object -First 3
    if ($found) { throw "$exe contains a path of this PC: $($found.Value -join ', ')" }
}
$size = (Get-ChildItem $app -Recurse -File | Measure-Object Length -Sum).Sum
Write-Host ("Ready: {0}, {1:N0} MB" -f $app, ($size / 1MB))

$version = (Get-Content "$root\src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).version
Invoke-Tool "$root\target\tools\nsis-3.11\makensis.exe" /V2 "/DROOT=$root" "/DVERSION=$version" "$root\scripts\installer.nsi"
$setup = Get-Item "$root\out\Skulltape-$version-setup.exe"
Write-Host ("Ready: {0}, {1:N0} MB" -f $setup, ($setup.Length / 1MB))
