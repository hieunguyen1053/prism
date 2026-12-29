$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
foreach ($Path in @('dist', '.work', '.work/staging')) {
    $Full = Join-Path $Root $Path
    if (Test-Path $Full) {
        $Item = Get-Item -Force $Full
        if ($Item.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) { throw "Unexpected reparse point: $Path" }
    }
}
& (Join-Path $PSScriptRoot 'bootstrap-windows.ps1') -Release
if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) { throw 'Windows dependency setup failed.' }
& cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw 'Cargo release build failed.' }

New-Item -ItemType Directory -Force '.work/staging', 'dist' | Out-Null
$Stage = Join-Path (Join-Path $Root '.work/staging') ("package-windows-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $Stage | Out-Null
try {
    $MetadataPath = Join-Path $Stage 'dependencies.json'
    $MetadataOutput = & cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
    [IO.File]::WriteAllText($MetadataPath, ($MetadataOutput -join [Environment]::NewLine), [Text.UTF8Encoding]::new($false))

    $CompilerPath = Join-Path $Stage 'compiler.json'
    $CompilerOutput = & cargo --config .work/retex-bib.toml metadata --manifest-path crates/prism-compiler/Cargo.toml --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'Compiler metadata failed.' }
    [IO.File]::WriteAllText($CompilerPath, ($CompilerOutput -join [Environment]::NewLine), [Text.UTF8Encoding]::new($false))
    $Version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
    $App = Join-Path $Stage 'Prism-Windows-x64'
    $Resources = Join-Path $App 'resources'
    $LicenseDir = Join-Path $Resources 'licenses'
    New-Item -ItemType Directory -Force $LicenseDir | Out-Null
    Copy-Item 'target/release/prism.exe' (Join-Path $App 'Prism.exe')
    Copy-Item '.work/vendor/prism-compiler.exe' (Join-Path $Resources 'prism-compiler.exe')
    Copy-Item '.work/vendor/tex-fmt.exe' (Join-Path $Resources 'tex-fmt.exe')
    Copy-Item 'LICENSE' $LicenseDir
    Get-ChildItem licenses -Filter '*.txt' -File | Copy-Item -Destination $LicenseDir
    & (Join-Path $PSScriptRoot 'notices.ps1') $MetadataPath $CompilerPath (Join-Path $LicenseDir 'Dependencies.txt')
    Copy-Item '.work/vendor/tex-cache' $Resources -Recurse
    Get-ChildItem (Join-Path $Resources 'tex-cache') -Recurse -File -Force -Include '*.lock','*.prefetch' | Remove-Item -Force
    Copy-Item 'assets/logitropic.svg' (Join-Path $Resources 'prism.svg')
    @(
        'Prism for Windows 11 x64',
        '',
        'Extract this folder and run Prism.exe. Prism stores its local data in your Windows user profile.',
        'This portable build needs no Python, Node.js, Electron, or embedded browser.'
    ) | Set-Content -LiteralPath (Join-Path $App 'README.txt') -Encoding UTF8

    function Invoke-SelfCheck([string]$Executable, [string]$Profile) {
        $Previous = $env:PRISM_HOME
        try {
            $env:PRISM_HOME = $Profile
            & $Executable --self-check
            if ($LASTEXITCODE -ne 0) { throw "Bundle self-check failed: $Executable" }
        } finally {
            if ($null -eq $Previous) { Remove-Item Env:PRISM_HOME -ErrorAction SilentlyContinue }
            else { $env:PRISM_HOME = $Previous }
        }
    }
    Invoke-SelfCheck (Join-Path $App 'Prism.exe') (Join-Path $Stage 'profile')

    $ArchiveName = 'Prism-Windows-x64.zip'
    $ArchivePath = Join-Path $Stage $ArchiveName
    Compress-Archive -LiteralPath $App -DestinationPath $ArchivePath -CompressionLevel Optimal
    $ArchiveCheck = Join-Path $Stage 'archive-check'
    Expand-Archive -LiteralPath $ArchivePath -DestinationPath $ArchiveCheck
    Invoke-SelfCheck (Join-Path $ArchiveCheck 'Prism-Windows-x64/Prism.exe') (Join-Path $Stage 'profile-extracted')
    $Hash = (Get-FileHash -Algorithm SHA256 $ArchivePath).Hash.ToLowerInvariant()
    "$Hash *$ArchiveName" | Set-Content -LiteralPath (Join-Path $Stage "$ArchiveName.sha256") -Encoding ASCII
    "com.logitropic.prism $Version windows-x64" | Set-Content -LiteralPath (Join-Path $Stage '.prism-package-windows') -Encoding ASCII

    $Outputs = @('Prism-Windows-x64', $ArchiveName, "$ArchiveName.sha256", '.prism-package-windows')
    $Marker = Join-Path $Root 'dist/.prism-package-windows'
    if (Test-Path $Marker) {
        $MarkerItem = Get-Item -Force $Marker
        if ($MarkerItem.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint) -or
            (Get-Content -LiteralPath $Marker -Raw) -notmatch '^com\.logitropic\.prism [0-9]+\.[0-9]+\.[0-9]+ windows-x64\s*$') {
            throw 'Unexpected Windows package marker in dist.'
        }
    }
    foreach ($Name in $Outputs) {
        $Destination = Join-Path (Join-Path $Root 'dist') $Name
        if (Test-Path $Destination) {
            $Item = Get-Item -Force $Destination
            if ($Item.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) { throw "Refusing reparse point: dist/$Name" }
            if (-not (Test-Path $Marker)) { throw "Refusing to replace unrelated output: dist/$Name" }
        }
    }

    $Backup = Join-Path (Join-Path $Root 'dist') ('.previous-windows-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $Backup | Out-Null
    $Moved = [Collections.Generic.List[string]]::new()
    try {
        foreach ($Name in $Outputs) {
            $Destination = Join-Path (Join-Path $Root 'dist') $Name
            if (Test-Path $Destination) { Move-Item -LiteralPath $Destination -Destination $Backup }
            Move-Item -LiteralPath (Join-Path $Stage $Name) -Destination (Join-Path $Root 'dist')
            $Moved.Add($Name)
        }
        $Check = Get-FileHash -Algorithm SHA256 (Join-Path (Join-Path $Root 'dist') $ArchiveName)
        if ($Check.Hash.ToLowerInvariant() -ne $Hash) { throw 'Final archive checksum mismatch.' }
    } catch {
        foreach ($Name in $Outputs) {
            $Destination = Join-Path (Join-Path $Root 'dist') $Name
            if (Test-Path $Destination) { Move-Item -LiteralPath $Destination -Destination $Stage -Force }
            $Old = Join-Path $Backup $Name
            if (Test-Path $Old) { Move-Item -LiteralPath $Old -Destination (Join-Path $Root 'dist') -Force }
        }
        throw
    } finally {
        Remove-Item -LiteralPath $Backup -Recurse -Force -ErrorAction SilentlyContinue
    }
    Write-Host "Prism $Version for Windows 11 x64"
    Get-Item (Join-Path (Join-Path $Root 'dist') $ArchiveName) | Select-Object Name, Length
} finally {
    Remove-Item -LiteralPath $Stage -Recurse -Force -ErrorAction SilentlyContinue
}
