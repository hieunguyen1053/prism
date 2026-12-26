$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
if (-not [Environment]::Is64BitOperatingSystem) { throw 'Prism supports Windows 11 x64.' }
foreach ($Tool in @('cargo', 'rustc', 'cmake', 'cl.exe')) {
    if (-not (Get-Command $Tool -ErrorAction SilentlyContinue)) { throw "Missing build tool: $Tool" }
}
if (-not $env:LIBCLANG_PATH) {
    $LLVMBin = Join-Path $env:ProgramFiles 'LLVM/bin'
    if (Test-Path (Join-Path $LLVMBin 'libclang.dll')) {
        $env:LIBCLANG_PATH = $LLVMBin
    } else {
        $Clang = Get-Command clang.exe -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($Clang) { $env:LIBCLANG_PATH = Split-Path $Clang.Source }
    }
}
if (-not $env:LIBCLANG_PATH -or -not (Test-Path (Join-Path $env:LIBCLANG_PATH 'libclang.dll'))) {
    throw 'Missing libclang.dll. Install LLVM/Clang and set LIBCLANG_PATH to its bin directory.'
}
foreach ($Path in @('.work', '.work/tmp', '.work/logs', '.work/vendor', '.work/vendor/tex-cache')) {
    $ItemPath = Join-Path $Root $Path
    if (Test-Path $ItemPath) {
        $Item = Get-Item -Force $ItemPath
        if ($Item.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) { throw "Unexpected reparse point: $Path" }
    }
}
$Vendor = Join-Path $Root '.work/vendor'
$TmpRoot = Join-Path $Root '.work/tmp'
New-Item -ItemType Directory -Force $Vendor, $TmpRoot, (Join-Path $Root '.work/logs'), (Join-Path $Vendor 'tex-cache') | Out-Null
$Temp = Join-Path $TmpRoot ("bootstrap-windows-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $Temp | Out-Null
try {
    function Install-Archive([string]$Name, [string]$Archive, [string]$Hash, [string]$Url) {
        $File = Join-Path $Temp $Archive
        $Destination = Join-Path $Vendor "$Name.exe"
        if (Test-Path $Destination) {
            $Existing = Get-Item -Force $Destination
            if ($Existing.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint) -or $Existing.PSIsContainer) {
                throw "Unexpected helper path: $Destination"
            }
        }
        Write-Host "Downloading $Name for Windows x64"
        Invoke-WebRequest -Uri $Url -OutFile $File
        if ((Get-FileHash -Algorithm SHA256 $File).Hash.ToLowerInvariant() -ne $Hash) {
            throw "Bad $Name download"
        }
        $Unpack = Join-Path $Temp "unpack-$Name"
        Expand-Archive -LiteralPath $File -DestinationPath $Unpack
        $Binary = Get-ChildItem -LiteralPath $Unpack -Filter "$Name.exe" -File -Recurse | Select-Object -First 1
        if (-not $Binary -or ($Binary.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint))) {
            throw "Missing $Name.exe in release archive"
        }
        Copy-Item -LiteralPath $Binary.FullName -Destination $Destination -Force
        & $Destination --version
        if ($LASTEXITCODE -ne 0) { throw "$Name failed its version check" }
    }

    Install-Archive 'tectonic' `
        'tectonic-0.17.0-x86_64-pc-windows-msvc.zip' `
        'f61ce51f0b0ade1015b7de7ef368541c5424e9756ecbd0d7af97d6d48030845f' `
        'https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%400.17.0/tectonic-0.17.0-x86_64-pc-windows-msvc.zip'
    Install-Archive 'tex-fmt' `
        'tex-fmt-x86_64-windows.zip' `
        '9ce7b2e72d434551b7d098c13fa1a4ab66fe1a77fee9ce892fb64f583803be04' `
        'https://github.com/WGUNDERWOOD/tex-fmt/releases/download/v0.6.0/tex-fmt-x86_64-windows.zip'

    $env:TECTONIC_CACHE_DIR = Join-Path $Vendor 'tex-cache'
    $Tectonic = Join-Path $Vendor 'tectonic.exe'
    $Sources = @()
    $Sources += Get-ChildItem tests/fixtures -Filter 'main.tex' -File -Recurse
    $Sources += Get-ChildItem tests/tex-resources -Filter '*.tex' -File
    $Sources += Get-ChildItem assets/templates -Filter 'main.tex' -File -Recurse
    foreach ($Source in $Sources) {
        $Name = if ($Source.Name -eq 'main.tex') { $Source.Directory.Name } else { [IO.Path]::GetFileNameWithoutExtension($Source.Name) }
        $IsTemplate = $Source.Directory.Parent.Name -eq 'templates'
        if ($IsTemplate) { $Name = "template-$Name" }
        $Project = Join-Path $Temp $Name
        New-Item -ItemType Directory -Force $Project | Out-Null
        if ($IsTemplate) {
            Get-ChildItem -LiteralPath $Source.DirectoryName | Copy-Item -Destination $Project -Recurse
        } else {
            Copy-Item -LiteralPath $Source.FullName -Destination (Join-Path $Project 'main.tex')
            Get-ChildItem -LiteralPath $Source.DirectoryName -Filter '*.bib' -File -ErrorAction SilentlyContinue |
                Copy-Item -Destination $Project
        }
        Push-Location $Project
        try {
            $Log = Join-Path (Join-Path $Root '.work/logs') "tex-$Name.log"
            & $Tectonic --untrusted --color never --synctex main.tex *> $Log
            if ($LASTEXITCODE -ne 0 -or -not (Test-Path 'main.pdf') -or -not (Test-Path 'main.synctex.gz') -or
                ($IsTemplate -and (Select-String -Path $Log -Quiet -SimpleMatch 'errors were issued by BibTeX'))) {
                throw "Tectonic resource warmup failed for $Name. See $Log"
            }
        } finally {
            Pop-Location
        }
    }
    Write-Host 'Windows dependencies ready.'
} finally {
    Remove-Item -LiteralPath $Temp -Recurse -Force -ErrorAction SilentlyContinue
}
