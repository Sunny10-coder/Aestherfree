<#
.SYNOPSIS
    Produce release artifacts: binary, SBOM, SHA-256 checksums, installer.

.DESCRIPTION
    Builds the release binary, writes a dependency SBOM from cargo metadata, writes
    SHA256SUMS, and (if Inno Setup is installed) compiles AETHER-Setup.exe.

    Signing is deliberately NOT done here. Unsigned output is labelled as such in
    dist\UNSIGNED.txt, because an unsigned binary must never be presented as signed.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts/release.ps1
#>
[CmdletBinding()]
param(
    [string]$Version = '0.1.0',
    [ValidateSet('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')]
    [string]$Target = 'x86_64-pc-windows-msvc'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    & (Join-Path $PSScriptRoot 'build.ps1') -Release -Target $Target
    if ($LASTEXITCODE -ne 0) { throw "build failed" }

    $dist = Join-Path $root 'dist'
    $exe = Join-Path $dist 'AETHER.exe'

    Write-Host '==> SBOM (cargo metadata)'
    $metadata = cargo metadata --format-version 1 --all-features
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed" }
    $metadata | Out-File -FilePath (Join-Path $dist 'sbom.cargo-metadata.json') -Encoding utf8

    # Compact human-readable SBOM: one line per package.
    $sbom = @()
    $json = $metadata | ConvertFrom-Json
    foreach ($pkg in ($json.packages | Sort-Object name)) {
        $license = if ($pkg.license) { $pkg.license } else { 'UNKNOWN' }
        $sbom += ("{0} {1} {2}" -f $pkg.name, $pkg.version, $license)
    }
    $sbom | Out-File -FilePath (Join-Path $dist 'SBOM.txt') -Encoding utf8

    Write-Host '==> installer'
    $iss = Join-Path $PSScriptRoot 'installer.iss'
    $iscc = Get-Command iscc.exe -ErrorAction SilentlyContinue
    if ($iscc) {
        & $iscc.FullName "/DMyAppVersion=$Version" "/O$dist" $iss
        if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
    }
    else {
        Write-Warning "iscc.exe not found: AETHER-Setup.exe was not built (install Inno Setup 6)."
    }

    Write-Host '==> checksums'
    $files = Get-ChildItem $dist -File | Where-Object { $_.Name -ne 'SHA256SUMS' }
    $lines = foreach ($f in $files) {
        $hash = (Get-FileHash $f.FullName -Algorithm SHA256).Hash.ToLower()
        "$hash  $($f.Name)"
    }
    $lines | Out-File -FilePath (Join-Path $dist 'SHA256SUMS') -Encoding ascii

    @(
        'These artifacts are UNSIGNED.',
        'No Authenticode certificate was available to the build; Windows SmartScreen may warn.',
        'Verify integrity with: Get-FileHash dist\AETHER.exe -Algorithm SHA256'
    ) | Out-File -FilePath (Join-Path $dist 'UNSIGNED.txt') -Encoding utf8

    Write-Host "==> done: $dist"
    $lines | Out-Host
}
finally {
    Pop-Location
}
