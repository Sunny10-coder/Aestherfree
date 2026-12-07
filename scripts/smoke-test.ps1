# AETHER installer smoke test.
#
# Proves the whole delivery path on a real Windows machine, in the order a user
# experiences it:
#
#   1. silent install (per user, no elevation);
#   2. the Start Menu shortcut exists and points at the installed executable;
#   3. the autostart entry, when the task is selected, passes --startup;
#   4. launching with no arguments starts the GUI and keeps running (double click);
#   5. --startup starts in the tray without exiting;
#   6. --selftest-window renders real frames through the five-pass pipeline and the
#      JSON report says ok;
#   7. silent uninstall removes the executable, the shortcut and the autostart value.
#
# Any failure throws, so the CI step fails instead of producing a green run for an
# installer that does not work.

[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Setup,
    [int]$Frames = 30
)

$ErrorActionPreference = 'Stop'

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\AETHER'
$exe = Join-Path $installDir 'AETHER.exe'
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\AETHER\AETHER.lnk'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$report = Join-Path $env:TEMP 'aether-smoke-report.json'

function Step($message) { Write-Host "==> $message" }

function Start-App([string[]]$arguments) {
    return Start-Process -FilePath $exe -ArgumentList $arguments -PassThru
}

# ---------------------------------------------------------------- 1. install
Step "silent install: $Setup"
if (Test-Path $report) { Remove-Item $report -Force }
$install = Start-Process -FilePath $Setup `
    -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/TASKS=autostart' `
    -Wait -PassThru
if ($install.ExitCode -ne 0) { throw "installer exited with $($install.ExitCode)" }
if (-not (Test-Path $exe)) { throw "the installer did not create $exe" }
Write-Host "    installed $exe ($((Get-Item $exe).Length) bytes)"

# ---------------------------------------------------------------- 2. shortcut
Step 'Start Menu shortcut'
if (-not (Test-Path $shortcut)) { throw "missing shortcut: $shortcut" }
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($shortcut)
if ($link.TargetPath -ne $exe) { throw "shortcut targets $($link.TargetPath), expected $exe" }
if ($link.Arguments) { throw "shortcut should pass no arguments, found '$($link.Arguments)'" }
Write-Host "    $shortcut -> $($link.TargetPath)"

# ---------------------------------------------------------------- 3. autostart
Step 'autostart entry'
$value = (Get-ItemProperty -Path $runKey -Name 'AETHER' -ErrorAction SilentlyContinue).AETHER
if (-not $value) { throw 'the autostart task did not write the Run value' }
if ($value -notmatch '--startup') { throw "autostart must pass --startup, found '$value'" }
Write-Host "    Run\AETHER = $value"

# ---------------------------------------------------------------- 4. GUI start
Step 'launching with no arguments opens the GUI'
$gui = Start-App @()
Start-Sleep -Seconds 4
$gui.Refresh()
if ($gui.HasExited) { throw "the launcher exited immediately with code $($gui.ExitCode)" }
Write-Host "    pid $($gui.Id) still running"
Stop-Process -Id $gui.Id -Force
Start-Sleep -Milliseconds 500

# ---------------------------------------------------------------- 5. tray start
Step 'launching with --startup stays resident'
$tray = Start-App @('--startup')
Start-Sleep -Seconds 3
$tray.Refresh()
if ($tray.HasExited) { throw "the tray instance exited with code $($tray.ExitCode)" }
Write-Host "    pid $($tray.Id) still running"
Stop-Process -Id $tray.Id -Force
Start-Sleep -Milliseconds 500

# ---------------------------------------------------------------- 6. first frame
Step "rendering $Frames frames through the real pipeline"
$selftest = Start-Process -FilePath $exe `
    -ArgumentList "--selftest-window", "$Frames", '--report', $report -Wait -PassThru
if (-not (Test-Path $report)) { throw 'the self-test wrote no report' }
$json = Get-Content $report -Raw | ConvertFrom-Json
if ($selftest.ExitCode -ne 0) { throw "self-test exited with $($selftest.ExitCode)" }
if (-not $json.ok) { throw "self-test reported failure: $($json | ConvertTo-Json -Depth 6 -Compress)" }
if ([int]$json.frames -lt $Frames) { throw "rendered $($json.frames) of $Frames frames" }
if (-not $json.pipeline.ok) { throw "shader pipeline check failed: $($json.pipeline.detail)" }
if (-not $json.window) { throw "no window was created: $($json.window_error)" }
Write-Host ("    frames={0} hardware={1} capture={2} covered_pixels={3} hotkey={4}" -f `
        $json.frames, $json.hardware, $json.capture, $json.pipeline.covered_pixels, $json.hotkey)

# ---------------------------------------------------------------- 7. uninstall
Step 'silent uninstall'
$uninstaller = Join-Path $installDir 'unins000.exe'
if (-not (Test-Path $uninstaller)) { throw "missing uninstaller: $uninstaller" }
$uninstall = Start-Process -FilePath $uninstaller `
    -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
if ($uninstall.ExitCode -ne 0) { throw "uninstaller exited with $($uninstall.ExitCode)" }

# The uninstaller removes its own process image asynchronously; wait for it.
for ($i = 0; $i -lt 20 -and (Test-Path $exe); $i++) { Start-Sleep -Milliseconds 500 }
if (Test-Path $exe) { throw "uninstall left $exe behind" }
if (Test-Path $shortcut) { throw "uninstall left the shortcut behind" }
$leftover = (Get-ItemProperty -Path $runKey -Name 'AETHER' -ErrorAction SilentlyContinue).AETHER
if ($leftover) { throw "uninstall left the autostart value: $leftover" }
Write-Host '    executable, shortcut and autostart entry are gone'

Write-Host 'AETHER installer smoke test passed'
