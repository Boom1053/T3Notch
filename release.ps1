$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$dir = Join-Path $env:LOCALAPPDATA 'T3Notch\signing'
$key = Join-Path $dir 'updater.key'
if (!(Test-Path $key)) { throw 'Missing updater signing key' }
$secure = Get-Content -LiteralPath (Join-Path $dir 'password.dpapi') | ConvertTo-SecureString
$ptr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
try {
    $env:TAURI_SIGNING_PRIVATE_KEY = [IO.File]::ReadAllText($key)
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($ptr)
    npm.cmd run build -- --config src-tauri/tauri.release.conf.json
    if ($LASTEXITCODE -ne 0) { throw 'Signed build failed' }
} finally {
    [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($ptr)
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
}
node release-manifest.cjs
if ($LASTEXITCODE -ne 0) { throw 'Manifest generation failed' }
