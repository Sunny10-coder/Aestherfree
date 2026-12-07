# AETHER installer smoke test.
#
# Proves the whole delivery path on a real Windows machine, in the order a user
# experiences it:
#
#   1. silent install (per user, no elevation);
#   2. both installed executables exist and are distinct files;
#   3. the Start Menu shortcut exists and points at the installed launcher with no
#      arguments;
#   4. the autostart entry, when the task is selected, passes --startup;
#   5. launching with no arguments starts the GUI and keeps running (double click);
#   6. --startup starts in the tray without exiting;
#   7. --selftest-window renders real frames through the five-pass pipeline, and the
#      JSON report shows a non-zero rendered pixel count;
#   8. the console tool runs the cross-crate self-test from the installed directory;
#   9. silent uninstall removes both executables, the shortcut and the autostart value.
#
# Every wait is bounded by -TimeoutSeconds and every process this script starts is
# killed in a finally block, so a hung launcher fails the build instead of hanging it.
# Any failure throws, so CI cannot go green on an installer that does not work.

[CmdletBinding()]
param(
    # Path to AETHER-Setup.exe. Required; a missing value fails instead of prompting,
    # because CI has nothing to answer a prompt with.
    [string]$Setup,
    [int]$Frames = 30,
    [int]$TimeoutSeconds = 120
)

$ErrorActionPreference = 'Stop'

# ------------------------------------------------------------------ arguments
if ([string]::IsNullOrWhiteSpace($Setup)) {
    throw @'
No installer path was given.
Usage: powershell -ExecutionPolicy Bypass -File scripts/smoke-test.ps1 -Setup <AETHER-Setup.exe> [-Frames 30] [-TimeoutSeconds 120]
'@
}
if ($Frames -lt 1) { throw "-Frames must be at least 1, got $Frames" }
if ($TimeoutSeconds -lt 10) { throw "-TimeoutSeconds must be at least 10, got $TimeoutSeconds" }

$resolved = @(Resolve-Path -LiteralPath $Setup -ErrorAction SilentlyContinue)
if ($resolved.Count -eq 0) { throw "the installer does not exist: '$Setup'" }
$SetupPath = $resolved[0].ProviderPath
if (-not (Test-Path -LiteralPath $SetupPath -PathType Leaf)) {
    throw "the installer path is not a file: '$SetupPath'"
}

# ------------------------------------------------------------------ state
$tracked = [System.Collections.Generic.List[int]]::new()
$installed = $false

function Step([string]$message) { Write-Host "==> $message" }

function Find-InstallDir {
    $candidates = @(
        (Join-Path $env:LOCALAPPDATA 'Programs\AETHER'),
        (Join-Path $env:ProgramFiles 'AETHER'),
        ${env:ProgramFiles(x86)} | ForEach-Object { if ($_) { Join-Path $_ 'AETHER' } }
    ) | Where-Object { $_ }
    foreach ($dir in $candidates) {
        if (Test-Path -LiteralPath (Join-Path $dir 'AETHER.exe')) { return $dir }
    }
    # Fall back to the uninstall registration the installer writes.
    foreach ($root in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
                        'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall')) {
        $entry = Get-ChildItem $root -ErrorAction SilentlyContinue |
            Where-Object { $_.PSChildName -like '{6F1C2F8E-*' } | Select-Object -First 1
        if ($entry) {
            $location = (Get-ItemProperty $entry.PSPath -ErrorAction SilentlyContinue).InstallLocation
            if ($location -and (Test-Path -LiteralPath (Join-Path $location 'AETHER.exe'))) {
                return $location.TrimEnd('\')
            }
        }
    }
    return $null
}

# Starts a process, remembers its id, and returns it. Never waits.
function Invoke-App([string]$path, [string[]]$arguments = @()) {
    if ($arguments.Count -eq 0) {
        $process = Start-Process -FilePath $path -PassThru
    }
    else {
        $process = Start-Process -FilePath $path -ArgumentList $arguments -PassThru
    }
    $tracked.Add($process.Id)
    return $process
}

# Waits for a process with a hard deadline and kills it if it overruns.
function Wait-Exit($process, [string]$what) {
    $milliseconds = $TimeoutSeconds * 1000
    if (-not $process.WaitForExit($milliseconds)) {
        try { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
        catch { Write-Warning "could not kill pid $($process.Id): $_" }
        throw "$what did not finish within $TimeoutSeconds s (pid $($process.Id))"
    }
    $process.Refresh()
    return $process.ExitCode
}

# Runs a process to completion and returns its exit code, with the same deadline.
function Invoke-Bounded([string]$path, [string[]]$arguments, [string]$what) {
    $process = Invoke-App $path $arguments
    return (Wait-Exit $process $what)
}

function Assert-Alive($process, [string]$what) {
    $process.Refresh()
    if ($process.HasExited) {
        throw "$what exited on its own with code $($process.ExitCode)"
    }
}

function Assert-Running([string]$path, [string[]]$arguments, [string]$what) {
    $process = Invoke-App $path $arguments
    Start-Sleep -Seconds 4
    Assert-Alive $process $what
    Write-Host "    pid $($process.Id) still running"
    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    $null = Wait-Exit $process $what
}

try {
    # Windows-only paths are resolved after the argument checks, so a bad invocation
    # fails with a clear message instead of a null-environment error.
    $runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    $reportDir = Join-Path ([System.IO.Path]::GetTempPath()) 'aether smoke test'  # a space on purpose
    $report = Join-Path $reportDir 'report.json'

    # ---------------------------------------------------------------- 1. install
    Step "silent install: $SetupPath"
    New-Item -ItemType Directory -Force -Path $reportDir | Out-Null
    if (Test-Path -LiteralPath $report) { Remove-Item -LiteralPath $report -Force }
    $installed = $true
    $saved = Invoke-Bounded $SetupPath `
        @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/TASKS=autostart') 'the installer'
    $code = $saved
    if ($code -ne 0) { throw "installer exited with $code" }

    $installDir = Find-InstallDir
    if (-not $installDir) { throw 'the installer did not create AETHER.exe anywhere discoverable' }
    $exe = Join-Path $installDir 'AETHER.exe'
    $cli = Join-Path $installDir 'aether-cli.exe'
    Write-Host "    installed into $installDir"
    Write-Host ('    AETHER.exe {0:N0} bytes' -f (Get-Item -LiteralPath $exe).Length)

    # ---------------------------------------------------------------- 2. binaries
    Step 'both executables are installed as separate files'
    if (-not (Test-Path -LiteralPath $cli)) { throw "missing console tool: $cli" }
    $guiSize = (Get-Item -LiteralPath $exe).Length
    $cliSize = (Get-Item -LiteralPath $cli).Length
    if ($guiSize -eq $cliSize) { throw 'AETHER.exe and aether-cli.exe are identical in size; suspect one file' }
    $guiHash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    $cliHash = (Get-FileHash -LiteralPath $cli -Algorithm SHA256).Hash
    if ($guiHash -eq $cliHash) { throw 'AETHER.exe and aether-cli.exe have identical SHA-256 hashes; suspect one file' }
    # aether.exe must not exist: on Windows it would be the same file as AETHER.exe.
    # Use a case-sensitive comparison so the legitimate AETHER.exe is not flagged.
    $names = Get-ChildItem -LiteralPath $installDir -Force -ErrorAction SilentlyContinue |
        ForEach-Object { $_.Name }
    if ($names -ccontains 'aether.exe') {
        throw "aether.exe was installed next to AETHER.exe"
    }

    # ---------------------------------------------------------------- 3. shortcut
    Step 'Start Menu shortcut'
    $shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\AETHER\AETHER.lnk'
    if (-not (Test-Path -LiteralPath $shortcut)) {
        $shortcut = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\AETHER\AETHER.lnk'
    }
    if (-not (Test-Path -LiteralPath $shortcut)) { throw "missing Start Menu shortcut under either profile" }
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($shortcut)
    if ($link.TargetPath -ne $exe) { throw "shortcut targets '$($link.TargetPath)', expected '$exe'" }
    if ($link.Arguments) { throw "the shortcut must pass no arguments, found '$($link.Arguments)'" }
    Write-Host "    $shortcut -> $($link.TargetPath)"

    # ---------------------------------------------------------------- 4. autostart
    Step 'autostart entry'
    $value = (Get-ItemProperty -Path $runKey -Name 'AETHER' -ErrorAction SilentlyContinue).AETHER
    if (-not $value) { throw 'the autostart task did not write the Run value' }
    if ($value -notmatch '--startup') { throw "the autostart entry must pass --startup, found '$value'" }
    if ($value -notmatch 'AETHER\.exe') { throw "the autostart entry does not point at AETHER.exe: '$value'" }
    Write-Host "    Run\AETHER = $value"

    # ---------------------------------------------------------------- 5/6. startup
    Step 'launching with no arguments opens the GUI'
    Assert-Running $exe @() 'the launcher'

    Step 'launching with --startup stays resident in the tray'
    Assert-Running $exe @('--startup') 'the tray instance'

    # ---------------------------------------------------------------- 7. first frame
    Step "rendering $Frames frames through the real five-pass pipeline"
    # One argument string, path quoted: the report directory contains a space on
    # purpose, so an unquoted path would be split into two arguments here.
    $arguments = "--selftest-window $Frames --report `"$report`""
    $code = Invoke-Bounded $exe @($arguments) 'the window self-test'
    if (-not (Test-Path -LiteralPath $report)) { throw "the self-test wrote no report to '$report'" }
    $json = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
    if ($code -ne 0) { throw "self-test exited with $code" }
    if (-not $json.ok) { throw "self-test reported failure: $($json | ConvertTo-Json -Depth 6 -Compress)" }
    if (-not $json.window) { throw "no window was created: $($json.window_error)" }
    if ([int]$json.frames -lt $Frames) { throw "rendered $($json.frames) of $Frames requested frames" }
    if (-not $json.pipeline.ok) { throw "shader pipeline check failed: $($json.pipeline.detail)" }

    # Explicit pixel assertions: "the pipeline ran" is not evidence that it drew
    # anything, so the actual read-back counts are checked.
    $total = [int]$json.pipeline.total_pixels
    $covered = [int]$json.pipeline.covered_pixels
    if ($total -le 0) { throw "the pipeline reported no target pixels ($total)" }
    if ($covered -le 0) { throw 'the five-pass pipeline read back zero covered pixels: nothing was drawn' }
    if ($covered -gt $total) { throw "covered pixels ($covered) exceed the target size ($total)" }
    if ($covered -eq $total) { Write-Warning "every one of the $total checked pixels was covered; check the composite blend" }
    Write-Host ('    frames={0} hardware={1} capture={2} covered_pixels={3}/{4} hotkey={5} dpi={6}' -f `
        $json.frames, $json.hardware, $json.capture, $covered, $total, $json.hotkey, $json.dpi)
    if (@($json.errors).Count -gt 0) {
        Write-Host "    reported fallbacks: $(@($json.errors) -join '; ')"
    }

    # ---------------------------------------------------------------- 8. console tool
    Step 'installed console tool runs the cross-crate self-test'
    $cliLog = Join-Path $reportDir 'cli-selftest.txt'
    $cliProcess = Start-Process -FilePath $cli -ArgumentList @('selftest') `
        -RedirectStandardOutput $cliLog -NoNewWindow -PassThru
    $tracked.Add($cliProcess.Id)
    $code = Wait-Exit $cliProcess 'the console self-test'
    $text = if (Test-Path -LiteralPath $cliLog) { Get-Content -LiteralPath $cliLog -Raw } else { '' }
    if ($code -ne 0) { throw "aether-cli.exe selftest exited with $code`n$text" }
    if ($text -notmatch '0 failed') { throw "aether-cli.exe selftest did not report zero failures:`n$text" }

    # ---------------------------------------------------------------- 9. uninstall
    Step 'silent uninstall'
    $uninstaller = Join-Path $installDir 'unins000.exe'
    if (-not (Test-Path -LiteralPath $uninstaller)) { throw "missing uninstaller: $uninstaller" }
    $code = Invoke-Bounded $uninstaller @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') 'the uninstaller'
    if ($code -ne 0) { throw "uninstaller exited with $code" }
    $installed = $false

    # The uninstaller deletes its own image asynchronously and may restart itself, so
    # poll to a deadline rather than assuming it finished when the process did.
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline -and (Test-Path -LiteralPath $exe)) {
        Start-Sleep -Milliseconds 500
    }
    if (Test-Path -LiteralPath $exe) { throw "uninstall left $exe behind" }
    if (Test-Path -LiteralPath $cli) { throw "uninstall left $cli behind" }
    if (Test-Path -LiteralPath $shortcut) { throw 'uninstall left the Start Menu shortcut behind' }
    $leftover = (Get-ItemProperty -Path $runKey -Name 'AETHER' -ErrorAction SilentlyContinue).AETHER
    if ($leftover) { throw "uninstall left the autostart value: $leftover" }
    Write-Host '    both executables, the shortcut and the autostart entry are gone'

    Write-Host 'AETHER installer smoke test passed'
}
finally {
    # Kill anything this script started that is still alive, oldest last.
    foreach ($id in $tracked) {
        try {
            $process = Get-Process -Id $id -ErrorAction SilentlyContinue
            if ($process -and -not $process.HasExited) {
                Stop-Process -Id $id -Force -ErrorAction SilentlyContinue
            }
        }
        catch { Write-Verbose "process $id was already gone: $_" }
    }
    # Never leave the machine with an installation the operator did not ask for.
    if ($installed) {
        try {
            $dir = Find-InstallDir
            if ($dir) {
                $uninstaller = Join-Path $dir 'unins000.exe'
                if (Test-Path -LiteralPath $uninstaller) {
                    Write-Warning 'cleanup: removing the test installation after a failure'
                    $cleanup = Start-Process -FilePath $uninstaller `
                        -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru
                    $null = $cleanup.WaitForExit($TimeoutSeconds * 1000)
                }
            }
            Remove-Item -LiteralPath $reportDir -Recurse -Force -ErrorAction SilentlyContinue
        }
        catch {
            Write-Warning "cleanup after failure did not complete: $_"
        }
    }
}
