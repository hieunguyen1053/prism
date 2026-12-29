param([switch]$Release)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
if (-not (Test-Path '.work/active')) { throw 'Use scripts/prism.ps1 bootstrap.' }
$Profile = if ($Release) { 'release' } else { 'debug' }
$BuildArgs = @('build', '--manifest-path', 'crates/prism-compiler/Cargo.toml', '--locked')
if ($Release) { $BuildArgs += '--release' }
& cargo --config .work/retex-bib.toml @BuildArgs
if ($LASTEXITCODE -ne 0) { throw 'Compiler worker build failed.' }
foreach ($Path in @('.work/vendor', '.work/vendor/prism-compiler.exe')) {
    if ((Test-Path $Path) -and (Get-Item -Force $Path).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected reparse point: $Path"
    }
}
New-Item -ItemType Directory -Force '.work/vendor' | Out-Null
Copy-Item -LiteralPath "target/$Profile/prism-compiler.exe" -Destination '.work/vendor/prism-compiler.exe' -Force
