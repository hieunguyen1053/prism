param(
    [Parameter(Mandatory = $true)][string]$MetadataPath,
    [Parameter(Mandatory = $true)][string]$CompilerPath,
    [Parameter(Mandatory = $true)][string]$OutputPath
)
$ErrorActionPreference = 'Stop'
$Metadata = Get-Content -LiteralPath $MetadataPath -Raw -Encoding UTF8 | ConvertFrom-Json
$Compiler = Get-Content -LiteralPath $CompilerPath -Raw -Encoding UTF8 | ConvertFrom-Json
$Packages = ($Metadata.packages + $Compiler.packages) | Sort-Object id -Unique
$Groups = @{}

function Add-LicenseFiles([string]$Label, [string]$Directory) {
    if (-not (Test-Path -LiteralPath $Directory -PathType Container)) { return }
    Get-ChildItem -LiteralPath $Directory -File | Where-Object {
        $_.Name -match '^(copying|copyright|license|licence|licensing|notice)'
    } | Sort-Object Name | ForEach-Object {
        $Text = (Get-Content -LiteralPath $_.FullName -Raw -Encoding UTF8).Trim()
        if ($Text) {
            if (-not $Groups.ContainsKey($Text)) { $Groups[$Text] = [Collections.Generic.List[string]]::new() }
            $Groups[$Text].Add($Label)
        }
    }
}

$Writer = [IO.StreamWriter]::new($OutputPath, $false, [Text.UTF8Encoding]::new($false))
try {
    $Writer.WriteLine('Prism dependency notices')
    $Writer.WriteLine()
    $Writer.WriteLine('Rust crates, including build dependencies')
    $Writer.WriteLine()
    foreach ($Package in ($Packages | Sort-Object @{ Expression = { $_.name.ToLowerInvariant() } }, version)) {
        if ($Package.name -in @('prism', 'prism-compiler', 'prism-compiler-protocol')) { continue }
        $Label = "$($Package.name) $($Package.version)"
        $License = if ($Package.license) { $Package.license } else { 'See distribution' }
        $Repository = if ($Package.repository) { $Package.repository } else { '' }
        $Writer.WriteLine("$Label $License $Repository")
        $Directory = Split-Path -Parent $Package.manifest_path
        Add-LicenseFiles $Label $Directory
        if ($Package.name -eq 'mupdf-sys') {
            Add-LicenseFiles 'MuPDF' (Join-Path $Directory 'mupdf')
            $ThirdParty = Join-Path $Directory 'mupdf/thirdparty'
            if (Test-Path -LiteralPath $ThirdParty -PathType Container) {
                Get-ChildItem -LiteralPath $ThirdParty -Directory | Sort-Object Name | ForEach-Object {
                    Add-LicenseFiles "MuPDF / $($_.Name)" $_.FullName
                }
            }
        }
    }
    $Writer.WriteLine()
    $Writer.WriteLine('License files and notices supplied with the distributions')
    foreach ($Text in $Groups.Keys) {
        $Writer.WriteLine()
        $Writer.WriteLine('-' * 75)
        $Writer.WriteLine((($Groups[$Text] | Sort-Object -Unique) -join ', '))
        $Writer.WriteLine()
        $Writer.WriteLine($Text)
    }
} finally {
    $Writer.Dispose()
}
