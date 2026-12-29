# Run in a clean, disposable Windows x64 test account with the Rust MSVC toolchain.
param([Parameter(Mandatory)][string]$Msi, [string]$PreviousMsi)
$ErrorActionPreference = 'Stop'
$Msi = (Resolve-Path -LiteralPath $Msi).Path
# Query through the Windows Installer engine before modifying this account.
function Test-SetupAction([string]$Path) {
    $engine = New-Object -ComObject WindowsInstaller.Installer
    $db = $engine.OpenDatabase($Path, 0)
    $action = $db.OpenView("SELECT ``Source``, ``Target`` FROM ``CustomAction`` WHERE ``Action`` = 'AppExit'")
    $action.Execute()
    $record = $action.Fetch()
    if (!$record -or $record.StringData(1) -ne 'AppExit' -or $record.StringData(2) -ne 'AppExit') {
        throw 'Missing setup action or inconsistent source'
    }
    $action.Close()
    $binary = $db.OpenView("SELECT ``Data`` FROM ``Binary`` WHERE ``Name`` = 'AppExit'")
    $binary.Execute()
    $data = $binary.Fetch()
    if (!$data -or $data.DataSize(1) -lt 1024) {
        throw 'Windows Installer could not find the setup DLL'
    }
    $binary.Close()
    Write-Output 'PASS Windows Installer setup action and binary lookup'
}
Test-SetupAction $Msi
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
if ($PreviousMsi) {
    $previous = (Resolve-Path -LiteralPath $PreviousMsi).Path
    $priorSetup = Start-Process msiexec.exe -ArgumentList "/i `"$previous`" /qn /norestart" -Wait -PassThru
    if ($priorSetup.ExitCode) {throw 'Previous MSI failed to install'}
    $oldExe = Join-Path $install 'clipboard_tray.exe'
    $oldVersion = (Get-Item $oldExe).VersionInfo.ProductVersion
    if ([version]$oldVersion -ge [version]'0.9.9') {throw 'Expected an older MSI'}
    $live = Start-Process $oldExe -ArgumentList '--tray' -PassThru
    Start-Sleep -Seconds 3
    if ($live.HasExited) {throw 'Previous application did not stay running'}
}
Write-Host 'Click Next twice. Verify that Install is shown. Click Cancel, confirm, and finish.'
Invoke-InstallerTest 'cancel' 1602
if ($PreviousMsi) {
    if ($live.HasExited -or (Get-Item $oldExe).VersionInfo.ProductVersion -ne $oldVersion) {throw 'Cancel changed the running app'}
} elseif ((Test-Path $install) -or (Test-Path $shortcut) -or (Test-Path $desktop)) {throw 'Cancel left files behind'}
Write-Host 'Click Next twice, then Install. Leave both optional checkboxes off and click Finish.'
Invoke-InstallerTest 'install'
if ($PreviousMsi -and !$live.HasExited) {throw 'Old process still running after upgrade'}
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
    if ((Get-Item $exe).VersionInfo.ProductVersion -ne '0.9.9') {throw 'Wrong app version'}
} finally {
    Write-Host 'Click Next, select Remove, verify the confirmation, click Remove again and finish.'
    Invoke-InstallerTest 'remove'
}
if ((Test-Path $exe) -or (Test-Path $shortcut)) {throw 'Uninstall left installed files behind'}
Write-Output 'PASS native tests, cancellation, installation, shortcut and uninstallation'
