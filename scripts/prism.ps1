param(
    [Parameter(Position = 0)][string]$Operation = 'run',
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$Remaining
)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
$env:CARGO_TARGET_DIR = Join-Path $Root 'target'
$env:CARGO_BUILD_BUILD_DIR = Join-Path $Root 'target'

function Invoke-Cargo([string[]]$CargoArgs) {
    & cargo @CargoArgs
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
try {
    New-Item -ItemType Directory $Active -ErrorAction Stop | Out-Null
    $OwnsActive = $true
    [IO.File]::WriteAllText((Join-Path $Active 'pid'), "$PID`n", [Text.UTF8Encoding]::new($false))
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
    if ($OwnsActive) {
        Remove-Item -LiteralPath (Join-Path $Active 'pid') -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $Active -Force -ErrorAction SilentlyContinue
    }
    & (Join-Path $PSScriptRoot 'disk-maintenance.ps1') auto
}
