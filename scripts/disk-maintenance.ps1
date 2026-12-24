param([ValidateSet('status', 'dry-run', 'clean', 'auto')][string]$Mode = 'status')
$ErrorActionPreference = 'Stop'
$RootPath = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $RootPath
foreach ($Path in @('target', '.work')) {
    $FullPath = Join-Path $RootPath $Path
    if (Test-Path $FullPath) {
        $Item = Get-Item -Force $FullPath
        if ($Item.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) { throw "Refusing reparse point: $Path" }
    }
}

function Get-TreeBytes([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) { return [int64]0 }
    $Files = Get-ChildItem -LiteralPath $Path -Force -File -Recurse -ErrorAction SilentlyContinue |
        Where-Object { -not $_.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint) }
    $Total = ($Files | Measure-Object -Property Length -Sum).Sum
    if ($null -eq $Total) { return [int64]0 }
    return [int64]$Total
}

function Get-State {
    $Used = (Get-TreeBytes (Join-Path $RootPath 'target')) + (Get-TreeBytes (Join-Path $RootPath '.work'))
    $Drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($RootPath))
    return @{ Used = $Used; Free = $Drive.AvailableFreeSpace }
}

function Show-State($State) {
    Write-Host ('Prism build data {0:N2} GiB, disk available {1:N2} GiB' -f ($State.Used / 1GB), ($State.Free / 1GB))
}

$State = Get-State
Show-State $State
if ($Mode -eq 'status') { return }
if ($Mode -eq 'auto' -and $State.Used -le 10GB -and $State.Free -ge 20GB) { return }
if ((Test-Path '.work/active') -or (Get-Process cargo, rustc -ErrorAction SilentlyContinue)) {
    Write-Host 'Build in progress. Cleanup deferred.'
    if ($State.Free -ge 10GB) { return }
    throw 'Build in progress and less than 10 GiB is free.'
}

$Paths = @(
    '.work/tmp', '.work/staging', '.work/visual-temp', '.work/uv-cache', '.work/tex-work',
    'target/debug/incremental', 'target/release/incremental', 'target/doc',
    'target/release', 'target/debug'
)
$BeforeFree = $State.Free
foreach ($Relative in $Paths) {
    $State = Get-State
    if ($Mode -eq 'auto' -and $State.Used -le 6GB -and $State.Free -ge 20GB) { break }
    $Path = Join-Path $RootPath $Relative
    if (-not (Test-Path -LiteralPath $Path)) { continue }
    if ($Relative.StartsWith('target/') -and -not (Test-Path 'target/CACHEDIR.TAG')) {
        Write-Host "Keeping $Relative because target has no Cargo cache marker."
        continue
    }
    $Item = Get-Item -Force $Path
    if ($Item.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) { throw "Refusing reparse point: $Relative" }
    if ($Relative.StartsWith('target/')) {
        $Running = Get-Process prism -ErrorAction SilentlyContinue | Where-Object {
            $_.Path -and $_.Path.StartsWith((Join-Path $RootPath 'target') + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)
        }
        if ($Running) { Write-Host "Keeping $Relative while Prism is running."; continue }
    }
    if ($Mode -eq 'dry-run') {
        Write-Host "Would clean $Relative"
    } else {
        Write-Host "Cleaning $Relative"
        Remove-Item -LiteralPath $Path -Recurse -Force
    }
}
if ($Mode -ne 'dry-run') {
    $State = Get-State
    Show-State $State
    Write-Host ('Free space change {0:+0.00;-0.00;0.00} GiB' -f (($State.Free - $BeforeFree) / 1GB))
}
if ($Mode -eq 'auto' -and $State.Free -lt 10GB) { throw 'Less than 10 GiB free after cleanup. Build paused.' }
