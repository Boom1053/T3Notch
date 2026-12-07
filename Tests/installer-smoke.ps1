param([Parameter(Mandatory=$true)][string]$Installer)
$ErrorActionPreference = 'Stop'
$installerPath = (Resolve-Path -LiteralPath $Installer).Path
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$uninstallKeys = @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*')
function ExistingInstall { @(Get-ItemProperty $uninstallKeys -ErrorAction SilentlyContinue | Where-Object {$_.DisplayName -eq 'T3Notch'}) }
if ((ExistingInstall).Count) { throw 'Refusing smoke test on a machine with an existing T3Notch installation.' }
$oldStartup = (Get-ItemProperty -LiteralPath $runKey -Name T3Notch -ErrorAction SilentlyContinue).T3Notch
$target = Join-Path $env:TEMP ('T3Notch-smoke-' + [guid]::NewGuid().ToString('N'))
$vault = Join-Path $env:LOCALAPPDATA 'T3Notch\local-session.dpapi'
$before = if (Test-Path -LiteralPath $vault) {(Get-FileHash -LiteralPath $vault).Hash} else {$null}
try {
    $setup = Start-Process -FilePath $installerPath -ArgumentList @('/S',("/D="+$target)) -Wait -PassThru
    if ($setup.ExitCode -ne 0) { throw "Installer failed: $($setup.ExitCode)" }
    $exe = Join-Path $target 't3notch.exe'
    $remove = Join-Path $target 'uninstall.exe'
    if (!(Test-Path -LiteralPath $exe) -or !(Test-Path -LiteralPath $remove)) { throw 'Expected isolated installation files not found.' }
    $installed = @(ExistingInstall)
    if ($installed.Count -ne 1 -or $installed[0].UninstallString -notlike "*$target*") { throw 'Unexpected uninstall registration.' }
    Write-Output ('INSTALL_OK version='+(Get-Item -LiteralPath $exe).VersionInfo.ProductVersion)
    $uninstaller = Start-Process -FilePath $remove -ArgumentList '/S' -Wait -PassThru
    if ($uninstaller.ExitCode -ne 0) { throw "Uninstaller failed: $($uninstaller.ExitCode)" }
    if ((Test-Path -LiteralPath $exe) -or (ExistingInstall).Count) { throw 'Uninstall did not remove binary and registration.' }
    Write-Output 'UNINSTALL_OK'
    $after = if (Test-Path -LiteralPath $vault) {(Get-FileHash -LiteralPath $vault).Hash} else {$null}
    if ($before -ne $after) { throw 'Local credential file changed during installer smoke test.' }
    Write-Output 'CREDENTIAL_STORAGE_UNCHANGED'
} finally {
    if ($null -ne $oldStartup) { New-ItemProperty -LiteralPath $runKey -Name T3Notch -Value $oldStartup -PropertyType String -Force | Out-Null }
}
