[CmdletBinding()]
param([string]$PortableRoot = $env:LIGHTSHOW_RUST_TOOLS)

# This script only adjusts the current PowerShell process.
$projectDir = Split-Path $PSScriptRoot -Parent
if (!$PortableRoot -and !(Get-Command cargo.exe -CommandType Application -ErrorAction SilentlyContinue)) {
    $userCargoDir = if ($env:CARGO_HOME) { Join-Path $env:CARGO_HOME 'bin' } else { Join-Path $env:USERPROFILE '.cargo\bin' }
    if (Test-Path -LiteralPath (Join-Path $userCargoDir 'cargo.exe')) {
        $env:PATH = "$userCargoDir;$env:PATH"
    }
}
if ($PortableRoot) {
    $installed = Get-ChildItem -Directory -LiteralPath (Join-Path $PortableRoot 'rustup\toolchains') -ErrorAction Stop |
        Where-Object { $_.Name -match 'x86_64-pc-windows-gnu$' -and (Test-Path -LiteralPath (Join-Path $_.FullName 'bin\rustc.exe')) } |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (!$installed) { throw "Windows x64 GNU toolchain not found in $PortableRoot." }
    $toolBin = Join-Path $installed.FullName 'bin'
    $mingwBin = Join-Path $PortableRoot 'mingw64\bin'
    $env:RUSTC = Join-Path $toolBin 'rustc.exe'
    $env:RUSTDOC = Join-Path $toolBin 'rustdoc.exe'
    $env:PATH = "$toolBin;$mingwBin;$env:PATH"
    $env:CARGO_HOME = Join-Path $projectDir 'target\cargo-home'
}
if (!(Get-Command cargo.exe -CommandType Application -ErrorAction SilentlyContinue)) {
    throw 'Cargo for Windows was not found. Install Rust or set LIGHTSHOW_RUST_TOOLS to the portable toolchain folder.'
}
