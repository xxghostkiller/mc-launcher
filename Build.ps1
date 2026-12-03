[CmdletBinding()]
param([string]$Engine, [switch]$Test, [switch]$Package)
$ErrorActionPreference = 'Stop'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (!(Test-Path -LiteralPath $compiler)) {throw 'This launcher build requires 64-bit Windows with .NET Framework 4.x.'}
if ($Package -and !$Engine) {throw 'Pass -Engine with your Dense City release executable to package both programs.'}
$out = [IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot 'build')).FullName
$code = Join-Path $PSScriptRoot 'launcher'
$engineHash = (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'release-engine.sha256')).Trim()
if ($Engine) {
    $Engine = (Resolve-Path -LiteralPath $Engine).Path
    $engineHash = (Get-FileHash -LiteralPath $Engine -Algorithm SHA256).Hash
}
if ($engineHash -notmatch '^[a-fA-F0-9]{64}$') {throw 'Invalid engine digest.'}
$identity = Join-Path $out 'DenseBuildId.cs'
[IO.File]::WriteAllText($identity, ('internal static class DenseBuildId { internal const string Sha256 = "' + $engineHash.ToUpperInvariant() + '"; }'))
$sources = @((Get-ChildItem -LiteralPath $code -File -Filter '*.cs').FullName) + @($identity)
$flags = @('/nologo','/optimize+','/debug-','/platform:x64','/codepage:65001','/r:System.Windows.Forms.dll','/r:System.Drawing.dll','/r:System.Xml.Linq.dll','/r:System.Web.Extensions.dll')
$exe = Join-Path $out 'MC-Nightshift.exe'
& $compiler @flags /target:winexe "/win32icon:$code\nightshift.ico" "/resource:$PSScriptRoot\LICENSE.txt,MCNightshift.LICENSE.txt" "/out:$exe" @sources
if ($LASTEXITCODE) {throw 'Launcher build failed.'}
if ($Test) {
    foreach ($testName in @('CityRecordingTest','PortableTest')) {
        $testExe = Join-Path $out ($testName + '.exe')
        & $compiler @flags /target:exe "/main:$testName" "/out:$testExe" @sources "$PSScriptRoot\tests\$testName.cs"
        if ($LASTEXITCODE) {throw "$testName could not be built."}
        if ($Engine -and $testName -eq 'PortableTest') { & $testExe $Engine } else { & $testExe }
        if ($LASTEXITCODE) {throw "$testName failed."}
    }
}
if ($Package) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    # Only the approved distributable files enter the player download. The
    # private decoder tables, third-party runtimes, saves and caches stay local.
    $items = [ordered]@{
        'MC-Nightshift.exe' = $exe
        'victory-maximum-dense.exe' = $Engine
        'README.md' = "$PSScriptRoot\README.md"
        'LICENSE.txt' = "$PSScriptRoot\LICENSE.txt"
        'images/first-launch.png' = "$PSScriptRoot\images\first-launch.png"
    }
    foreach ($notice in (Get-ChildItem -LiteralPath "$PSScriptRoot\engine\license-notices" -Recurse -File)) {
        $rel = $notice.FullName.Substring(("$PSScriptRoot\engine\").Length).Replace('\','/')
        $items["engine/$rel"] = $notice.FullName
    }
    $items['engine/THIRD_PARTY_NOTICES.md'] = "$PSScriptRoot\engine\THIRD_PARTY_NOTICES.md"
    $archivePath = Join-Path $out ('release-' + [guid]::NewGuid().ToString('N') + '.zip')
    $zip = [IO.Compression.ZipFile]::Open($archivePath, [IO.Compression.ZipArchiveMode]::Create)
    try { foreach ($name in $items.Keys) {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$items[$name],$name)
    } } finally { $zip.Dispose() }
    $archive = Join-Path $out 'MC-Launcher-Windows-x64.zip'
    Move-Item -LiteralPath $archivePath -Destination $archive -Force
    $checks = foreach ($entry in @($exe,$archive)) {
        (Get-FileHash -LiteralPath $entry).Hash.ToLowerInvariant() + '  ' + [IO.Path]::GetFileName($entry)
    }
    $checks += $engineHash.ToLowerInvariant() + '  victory-maximum-dense.exe'
    [IO.File]::WriteAllLines((Join-Path $out 'SHA256SUMS.txt'),[string[]]$checks)
}
Write-Host "Built $exe"
