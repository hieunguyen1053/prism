param(
    [Parameter(Position = 0)][string]$Operation = 'run',
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$Remaining
)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
$env:CARGO_TARGET_DIR = Join-Path $Root 'target'
$env:CARGO_BUILD_BUILD_DIR = Join-Path $Root 'target'

$env:TECTONIC_DEP_BACKEND = 'vcpkg'
if (-not $env:VCPKGRS_TRIPLET) { $env:VCPKGRS_TRIPLET = 'x64-windows-static-md' }
if (-not $env:VCPKG_ROOT) { $env:VCPKG_ROOT = $env:VCPKG_INSTALLATION_ROOT }
# vcpkg's static-md triplet links static libraries against the dynamic CRT.
# Tectonic only infers static Graphite from a static CRT.
$env:CFLAGS_x86_64_pc_windows_msvc = "$env:CFLAGS_x86_64_pc_windows_msvc /DGRAPHITE2_STATIC /DU_STATIC_IMPLEMENTATION"
$env:CXXFLAGS_x86_64_pc_windows_msvc = "$env:CXXFLAGS_x86_64_pc_windows_msvc /std:c++17 /DGRAPHITE2_STATIC /DU_STATIC_IMPLEMENTATION"

function Invoke-Cargo([string[]]$CargoArgs) {
    if ($CargoArgs -match 'prism-compiler[\\/]Cargo.toml') {
        & cargo --config .work/retex-bib.toml @CargoArgs
    } else {
        & cargo @CargoArgs
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo $($CargoArgs -join ' ') failed with exit code $LASTEXITCODE" }
}

if ($Operation -in @('status', 'dry-run', 'clean')) {
    & (Join-Path $PSScriptRoot 'disk-maintenance.ps1') $Operation
    return
}

& (Join-Path $PSScriptRoot 'disk-maintenance.ps1') auto
$Active = Join-Path $Root '.work/active'
New-Item -ItemType Directory -Force (Join-Path $Root '.work') | Out-Null
$OwnsActive = $false
$PriorOffline = $env:CARGO_NET_OFFLINE
try {
    if ($Remaining -contains '--offline' -or $Remaining -contains '--frozen') {
        $env:CARGO_NET_OFFLINE = 'true'
    }
    New-Item -ItemType Directory $Active -ErrorAction Stop | Out-Null
    $OwnsActive = $true
    [IO.File]::WriteAllText((Join-Path $Active 'pid'), "$PID`n", [Text.UTF8Encoding]::new($false))
    if ($Operation -in @('bootstrap', 'package', 'build', 'run', 'test', 'check', 'verify') -or
        $Remaining -match 'prism-compiler[\\/]Cargo.toml') {
        & python (Join-Path $PSScriptRoot 'prepare-windows-compiler.py')
        if ($LASTEXITCODE -ne 0) { throw 'Compiler dependency preparation failed.' }
    }
    if ($Remaining -notcontains '--manifest-path') {
        if ($Operation -in @('build', 'run', 'test')) {
            & (Join-Path $PSScriptRoot 'build-compiler.ps1') -Release:($Remaining -contains '--release')
        } elseif ($Operation -in @('check', 'verify')) {
            Invoke-Cargo @('check', '--locked', '--tests', '--manifest-path', 'crates/prism-compiler/Cargo.toml')
        }
    }
    switch ($Operation.ToLowerInvariant()) {
        'bootstrap' { & (Join-Path $PSScriptRoot 'bootstrap-windows.ps1') }
        'package' { & (Join-Path $PSScriptRoot 'package-windows.ps1') }
        'check' { Invoke-Cargo (@('check') + $Remaining) }
        'test' { Invoke-Cargo (@('test') + $Remaining) }
        'build' { Invoke-Cargo (@('build') + $Remaining) }
        'run' {
            if (-not $Remaining -or $Remaining.Count -eq 0) { Invoke-Cargo @('run') }
            else { Invoke-Cargo (@('run') + $Remaining) }
        }
        'fmt' { Invoke-Cargo (@('fmt') + $Remaining) }
        'clippy' { Invoke-Cargo (@('clippy') + $Remaining) }
        'verify' {
            Invoke-Cargo @('fmt', '--all', '--', '--check')
            Invoke-Cargo @('check', '--locked', '--features', 'visual-tests')
        }
        default { throw "Usage: scripts/prism.ps1 bootstrap|check|test|build|run|fmt|clippy|verify|package|status|dry-run|clean" }
    }
} finally {
    $env:CARGO_NET_OFFLINE = $PriorOffline
    if ($OwnsActive) {
        Remove-Item -LiteralPath (Join-Path $Active 'pid') -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $Active -Force -ErrorAction SilentlyContinue
    }
    & (Join-Path $PSScriptRoot 'disk-maintenance.ps1') auto
}
