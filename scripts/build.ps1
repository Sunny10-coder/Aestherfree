<#
.SYNOPSIS
    Build AETHER for Windows.

.DESCRIPTION
    Runs the tests, builds the release binary with the size-tuned profile and copies it
    to dist\. It does NOT sign anything: see docs/SECURITY.md.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/build.ps1 -Release
#>
[CmdletBinding()]
param(
    [switch]$Release,
    [switch]$SkipTests,
    [ValidateSet('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')]
    [string]$Target = 'x86_64-pc-windows-msvc'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw "cargo was not found. Install Rust from https://rustup.rs and reopen the shell."
    }

    Write-Host "==> rustup target $Target"
    rustup target add $Target | Out-Host

    if (-not $SkipTests) {
        Write-Host "==> cargo test --workspace"
        cargo test --workspace --target $Target
        if ($LASTEXITCODE -ne 0) { throw "tests failed" }
    }

    # Two binaries, compiled explicitly so neither can be forgotten: the graphical
    # launcher (AETHER.exe, Windows subsystem) and the console tool (aether-cli.exe).
    # The console tool is NOT aether.exe: Windows file names are case-insensitive, so
    # aether.exe and AETHER.exe would be the same file.
    $cargoArgs = @('build', '-p', 'aether-app', '--target', $Target, '--bin', 'AETHER', '--bin', 'aether-cli')
    if ($Release) { $cargoArgs += '--release' }
    Write-Host "==> cargo $($cargoArgs -join ' ')"
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "build failed" }

    $outDir = if ($Release) { 'release' } else { 'debug' }
    $dist = Join-Path $root 'dist'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null

    foreach ($name in @('AETHER.exe', 'aether-cli.exe')) {
        $src = Join-Path $root "target\$Target\$outDir\$name"
        if (-not (Test-Path $src)) { throw "expected binary missing: $src" }
        Copy-Item $src (Join-Path $dist $name) -Force
        $exe = Join-Path $dist $name
        $size = (Get-Item $exe).Length
        $hash = (Get-FileHash $exe -Algorithm SHA256).Hash
        Write-Host ("==> {0}  {1:N0} bytes  sha256 {2}" -f $exe, $size, $hash)
    }
    Write-Host "    (unsigned: no Authenticode signature was applied)"
}
finally {
    Pop-Location
}
