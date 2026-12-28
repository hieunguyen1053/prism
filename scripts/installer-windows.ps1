param([switch]$TestInstall)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
$Version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
$Marker = (Get-Content dist/.prism-package-windows -Raw).Trim()
if (!$Version -or $Marker -ne "com.logitropic.prism $Version windows-x64") {
    throw 'Run scripts\prism.ps1 package before creating an installer.'
}
$App = Join-Path $Root 'dist\Prism-Windows-x64'
$Name = "Prism-$Version-Windows-x64-Setup.exe"
$Destination = Join-Path $Root "dist\$Name"
if (Test-Path -LiteralPath $Destination) { throw "Already exists: $Destination" }
$Compiler = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
if (!(Test-Path $Compiler)) { $Compiler = (Get-Command makensis.exe).Source }
$Stage = Join-Path $Root ('.work\setup-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $Stage | Out-Null
try {
    $Setup = Join-Path $Stage $Name
    $Icon = Join-Path $Stage 'Prism.ico'
    & python -I -B scripts/installer-icons.py $Icon
    if ($LASTEXITCODE) { throw 'Could not extract the Prism icon.' }

    # Only remove the files shipped with Prism. Keep any other files in place.
    $Cleanup = Join-Path $Stage 'cleanup.nsh'
    $Resources = Join-Path $App 'resources'
    $Entries = Get-ChildItem $Resources -Force -Recurse | Sort-Object FullName -Descending
    $Entries | ForEach-Object {
        $Relative = [IO.Path]::GetRelativePath($App, $_.FullName).Replace('$', '$$')
        $Action = if ($_.PSIsContainer) { 'RMDir' } else { 'Delete' }
        $Action + ' "$INSTDIR\' + $Relative + '"'
    } | Set-Content $Cleanup -Encoding utf8BOM
    Add-Content $Cleanup 'RMDir "$INSTDIR\resources"' -Encoding utf8BOM
    & $Compiler /V2 "/DVERSION=$Version" "/DAPP=$App" "/DOUTPUT=$Setup" "/DICONFILE=$Icon" "/DRESOURCE_CLEANUP=$Cleanup" packaging\Prism.nsi
    if ($LASTEXITCODE -or !(Test-Path $Setup)) { throw 'NSIS packaging failed.' }

    if ($TestInstall) {
        if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Use a disposable CI runner for the installation test.' }
        $Installed = Join-Path $env:LOCALAPPDATA 'Programs\Prism'
        $Link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Prism.lnk'
        if ((Test-Path $Installed) -or (Test-Path $Link)) { throw 'Existing Prism installation found.' }
        $env:PRISM_HOME = Join-Path $Stage 'profile'
        New-Item -ItemType Directory $env:PRISM_HOME | Out-Null
        $Sentinel = Join-Path $env:PRISM_HOME 'existing.txt'
        Set-Content $Sentinel 'preserve'
        # The updater stages a complete copy before changing the running app.
        # NSIS requires an unquoted /D= at the end, even when it contains spaces.
        $Pending = Join-Path $Stage 'Pending Update'
        $Process = Start-Process $Setup -ArgumentList "/S /PRISMSTAGE /D=$Pending" -Wait -PassThru
        $Key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\com.logitropic.prism'
        if ($Process.ExitCode -ne 0 -or (Test-Path $Link) -or (Test-Path $Installed) -or (Test-Path $Key)) {
            throw 'Staging must leave the current installation and registration untouched.'
        }
        foreach ($Entry in 'Prism.exe','Prism.ico','resources','Uninstall.exe') {
            if (!(Test-Path (Join-Path $Pending $Entry))) { throw "Missing staged $Entry" }
        }
        $Check = Start-Process "$Pending\Prism.exe" -ArgumentList '--self-check' -Wait -PassThru
        if ($Check.ExitCode -ne 0) { throw 'Staged app failed its self-check.' }
        foreach ($Pass in 1,2) {
            $Process = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
            if ($Process.ExitCode -ne 0 -or !(Test-Path $Link)) { throw "Setup failed on pass $Pass" }
            $Check = Start-Process "$Installed\Prism.exe" -ArgumentList '--self-check' -Wait -PassThru
            if ($Check.ExitCode -ne 0) { throw 'Installed app failed its self-check.' }
        }
        $Remove = Start-Process "$Installed\Uninstall.exe" -ArgumentList '/S' -Wait -PassThru
        if ($Remove.ExitCode -ne 0 -or (Test-Path "$Installed\Prism.exe") -or (Test-Path $Link)) {
            throw 'Uninstall failed.'
        }
        if ((Get-Content $Sentinel) -ne 'preserve') { throw 'User profile changed.' }
    }
    Move-Item -LiteralPath $Setup -Destination $Destination
} finally {
    Remove-Item -LiteralPath $Stage -Recurse -Force
}
