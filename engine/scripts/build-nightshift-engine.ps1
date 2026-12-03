# Build the public Dense Trial engine with the toolchain in rust-toolchain.toml.
param([switch]$Offline, [string]$TargetDir = (Join-Path $PSScriptRoot '..\target\nightshift'))
$ErrorActionPreference = 'Stop'
$repo = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$target = [IO.Path]::GetFullPath($TargetDir)
$cargoHome = if ($env:CARGO_HOME) { [IO.Path]::GetFullPath($env:CARGO_HOME) } else { Join-Path $env:USERPROFILE '.cargo' }
$flags = @("--remap-path-prefix=$($env:USERPROFILE)=/build",
           "--remap-path-prefix=$cargoHome=/cargo",
           "--remap-path-prefix=$repo=/nightshift",
           "--remap-path-prefix=$target=/target",
           '-C', 'link-arg=/Brepro')
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
$oldDebug = $env:CARGO_PROFILE_RELEASE_DEBUG
Push-Location -LiteralPath $repo
try {
    # Cargo's separator preserves Windows paths that contain spaces.
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    $env:CARGO_PROFILE_RELEASE_DEBUG = '0'
    $arguments = @('build', '--locked', '--release', '-p', 'victory', '--target-dir', $target)
    if ($Offline) { $arguments += '--offline' }
    & cargo @arguments
    if ($LASTEXITCODE -ne 0) { throw "Cargo exited with code $LASTEXITCODE." }
    Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $target 'release\victory.exe')
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    $env:CARGO_PROFILE_RELEASE_DEBUG = $oldDebug
    Pop-Location
}
