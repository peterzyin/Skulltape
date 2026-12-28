# Signs the installer in out\ and writes out\latest.json, which tells installed copies of Skulltape about it.
# Takes the key from TAURI_SIGNING_PRIVATE_KEY and its password from TAURI_SIGNING_PRIVATE_KEY_PASSWORD, and does
# nothing without them. A script of its own, so that nothing that is built can read the key. See .github\workflows\release.yml.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    Write-Host 'No signing key: installed copies will not hear of this version.'
    return
}

$config = Get-Content "$root\src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json
$version = $config.version
$updater = $config.plugins.updater
if (-not $updater.pubkey -or @($updater.endpoints).Count -ne 1) {
    throw 'There is a signing key, but "endpoints" or "pubkey" in tauri.conf.json is not filled in.'
}
$name = "Skulltape-$version-setup.exe"
$url = $updater.endpoints[0] -replace '/latest/download/latest\.json$', "/download/v$version/$name"
if ($url -eq $updater.endpoints[0]) { throw 'The address in tauri.conf.json must end in /releases/latest/download/latest.json' }

$setup = "$root\out\$name"
Remove-Item "$setup.sig", "$root\out\latest.json" -ErrorAction SilentlyContinue
# The version is part of what is signed, so nobody can pass off an old installer as a new one.
& "$root\ui\node_modules\.bin\tauri.cmd" signer sign --app-version $version $setup | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'The installer could not be signed. Are the key and its password right?' }
$signature = [IO.File]::ReadAllText("$setup.sig").Trim()

# The second line of a key and of a signature holds two bytes for the kind and eight that name the key.
function Get-KeyName($text) {
    $lines = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($text.Trim())) -split "`n"
    [BitConverter]::ToString([Convert]::FromBase64String($lines[1].Trim()), 2, 8)
}
if ((Get-KeyName $signature) -ne (Get-KeyName $updater.pubkey)) {
    throw 'The signing key does not belong to "pubkey" in tauri.conf.json. Installed copies would refuse this version.'
}

$latest = [ordered]@{
    version   = $version
    pub_date  = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
    platforms = @{ 'windows-x86_64' = [ordered]@{ url = $url; signature = $signature } }
}
[IO.File]::WriteAllText("$root\out\latest.json", ($latest | ConvertTo-Json -Depth 4) + "`n")
Write-Host "Ready: $root\out\latest.json"
