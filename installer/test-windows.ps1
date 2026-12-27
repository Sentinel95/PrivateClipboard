# Run in a clean, disposable Windows x64 test account with the Rust MSVC toolchain.
param([Parameter(Mandatory)][string]$Msi)
$ErrorActionPreference = 'Stop'
$Msi = (Resolve-Path -LiteralPath $Msi).Path
$install = Join-Path $env:LOCALAPPDATA 'Programs\Private Clipboard'
$history = Join-Path $env:LOCALAPPDATA 'PrivateClipboard'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Private Clipboard.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Private Clipboard.lnk'
if ((Test-Path $desktop) -or (Test-Path $install) -or (Test-Path $history) -or (Test-Path $shortcut) -or (Get-Process clipboard_tray -ErrorAction SilentlyContinue)) {
    throw 'Use a clean Windows test account. Existing data or installation found.'
}
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    cargo test --locked --release -- --include-ignored
    if ($LASTEXITCODE) {throw 'Native tests failed'}
} finally { Pop-Location }
function Invoke-InstallerTest([string]$Action, [int]$ExpectedCode = 0) {
    $log = Join-Path $env:TEMP "PrivateClipboard-$Action.log"
    $arguments = "/i `"$Msi`" /qf /norestart /L*v `"$log`""
    $process = Start-Process -FilePath msiexec.exe -ArgumentList $arguments -PassThru -Wait
    if ($process.ExitCode -ne $ExpectedCode) {throw "MSI $Action failed. See $log"}
}
Write-Host 'Click Next twice. Verify that Install is shown. Click Cancel, confirm, and finish.'
Invoke-InstallerTest 'cancel' 1602
if ((Test-Path $install) -or (Test-Path $shortcut) -or (Test-Path $desktop)) {throw 'Cancel left files behind'}
Write-Host 'Click Next twice, then Install. Leave both optional checkboxes off and click Finish.'
Invoke-InstallerTest 'install'
try {
    $exe = Join-Path $install 'clipboard_tray.exe'
    if (!(Test-Path $exe) -or !(Test-Path $shortcut)) {throw 'App or Start menu entry missing'}
    if (Test-Path $desktop) {throw 'Unrequested desktop shortcut'}
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    if ($link.TargetPath -ne $exe) {throw 'Wrong shortcut target'}
    Add-Type -AssemblyName System.Drawing
    $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($exe)
    if (!$icon) {throw 'Executable has no associated icon'}
    $icon.Dispose()
    $iconPath = [Environment]::ExpandEnvironmentVariables(($link.IconLocation -split ',')[0].Trim('"'))
    if (!(Test-Path -LiteralPath $iconPath)) {throw 'Missing installed shortcut icon'}
    if ((Get-Item $exe).VersionInfo.ProductVersion -ne '0.9.5') {throw 'Wrong app version'}
} finally {
    Write-Host 'Click Next, select Remove, verify the confirmation, click Remove again and finish.'
    Invoke-InstallerTest 'remove'
}
if ((Test-Path $exe) -or (Test-Path $shortcut)) {throw 'Uninstall left installed files behind'}
Write-Output 'PASS native tests, cancellation, installation, shortcut and uninstallation'
