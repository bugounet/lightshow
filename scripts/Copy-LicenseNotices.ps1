[CmdletBinding()]
param([string]$Destination = (Join-Path $PSScriptRoot '..\target\release\licenses'))

$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
$compiler = if ($env:RUSTC) { $env:RUSTC } else { 'rustc' }
$sysroot = & $compiler --print sysroot
if ($LASTEXITCODE -ne 0) { throw 'Could not find the Rust toolchain used for this build.' }
$rustDocs = Join-Path $sysroot 'share\doc\rust'
$report = @('COPYRIGHT-library.html', 'COPYRIGHT.html', 'COPYRIGHT') |
    ForEach-Object { Join-Path $rustDocs $_ } |
    Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
    Select-Object -First 1
if (!$report) { throw "The Rust copyright report is missing from $rustDocs." }

$notices = @(
    'LICENSE', 'THIRD-PARTY.md', 'assets\licenses\rust-dependencies.txt',
    'assets\openssl\LICENSE.txt', 'assets\openssl\THIRD-PARTY.txt',
    'assets\fonts\gidole\OFL.txt', 'assets\fonts\chakra-petch\OFL.txt'
)
foreach ($notice in $notices) {
    $target = Join-Path $Destination $notice
    New-Item -ItemType Directory -Force -Path (Split-Path $target -Parent) | Out-Null
    Copy-Item -LiteralPath (Join-Path $project $notice) -Destination $target -Force
}

$rustTarget = New-Item -ItemType Directory -Force -Path (Join-Path $Destination 'rust')
Copy-Item -LiteralPath $report -Destination $rustTarget.FullName -Force
$rustLicenses = Join-Path $rustDocs 'licenses'
if (Test-Path -LiteralPath $rustLicenses -PathType Container) {
    Copy-Item -LiteralPath $rustLicenses -Destination $rustTarget.FullName -Recurse -Force
}
