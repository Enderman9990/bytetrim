# Signs a draft release with the private update key, which never leaves this
# computer, then publishes it. Apps refuse an update without this signature.
#
#   .\scripts\sign-release.ps1 v1.0.7
param(
    [Parameter(Mandatory)][string]$Tag,
    [string]$Key = "$env:USERPROFILE\.bytetrim\update.key",
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
$repo = 'Enderman9990/bytetrim'
$version = $Tag.TrimStart('v')
if (-not (Test-Path $Key)) { throw "No signing key at $Key" }
function Assert-Ok($what) { if ($LASTEXITCODE -ne 0) { throw "$what failed" } }

$work = Join-Path ([IO.Path]::GetTempPath()) "bytetrim-sign-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory $work | Out-Null
Set-Location (Split-Path $PSScriptRoot)

gh release download $Tag -R $repo -D $work -p 'bytetrim-windows-x64.exe' -p 'bytetrim-linux-x86_64.AppImage' -p 'bytetrim-macos-arm64.app.tar.gz' -p '*_amd64.deb'
Assert-Ok 'Download'
$files = @(Get-ChildItem $work)
if ($files.Count -ne 4) { throw "Expected 4 downloads in $Tag, found $($files.Count)" }

if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
    $secret = Read-Host 'Password of the signing key' -AsSecureString
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = (New-Object Net.NetworkCredential('', $secret)).Password
}
foreach ($file in $files) {
    # The version is part of the signed name, so an old build cannot pose as new.
    $signed = Join-Path $work "${version}__$($file.Name)"
    Copy-Item $file.FullName $signed
    npx tauri signer sign -f $Key $signed | Out-Null
    Assert-Ok "Signing $($file.Name)"
    Move-Item "$signed.sig" "$($file.FullName).sig"
    Remove-Item $signed
}
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $null

if ($DryRun) { Write-Output "Signed in $work (nothing uploaded)"; return }
gh release upload $Tag (Get-ChildItem $work -Filter *.sig).FullName -R $repo --clobber
Assert-Ok 'Upload'
gh release edit $Tag -R $repo --draft=false --latest
Assert-Ok 'Publishing'
Remove-Item $work -Recurse -Force
Write-Output "$Tag is signed and published."
