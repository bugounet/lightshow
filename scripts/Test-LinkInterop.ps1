[CmdletBinding()]
param([string]$SdkPath)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'use-rust.ps1')
$fixture = Join-Path $repoRoot 'tools\link-interop'
$out = Join-Path $repoRoot 'target\link-interop'
New-Item -Force -ItemType Directory -Path $out | Out-Null

# An SDK clone including the pinned Asio submodule is needed only for this test.
if (!$SdkPath) {
    $SdkPath = Join-Path $out 'sdk'
    if (!(Test-Path -LiteralPath (Join-Path $SdkPath '.git'))) {
        & git clone --branch Link-3.1.5 --depth 1 --recurse-submodules --shallow-submodules https://github.com/Ableton/link.git $SdkPath
        if ($LASTEXITCODE) { throw 'SDK inaccessible. Utilisez -SdkPath avec une copie locale de Ableton/link et ses sous-modules.' }
    }
    $commit = & git -C $SdkPath rev-parse HEAD
    if ($LASTEXITCODE -or !$commit.StartsWith('45931b8')) { throw "Unexpected Link-3.1.5 revision: $commit" }
}
$SdkPath = (Resolve-Path -LiteralPath $SdkPath).Path
if (!(Test-Path -LiteralPath (Join-Path $SdkPath 'include\ableton\Link.hpp'))) { throw "SDK not found in $SdkPath." }

if ((& rustc -vV) -match '^host: x86_64-pc-windows-gnu') {
    $asioBase = Join-Path $SdkPath 'modules\Asio-standalone'
    $asioIncludes = @((Join-Path $asioBase 'include'), (Join-Path $asioBase 'asio\include')) |
        Where-Object { Test-Path -LiteralPath (Join-Path $_ 'asio.hpp') } | Select-Object -First 1
    if (!$asioIncludes) { throw 'The Asio submodule headers are missing.' }
    $dllDir = $out
    & g++ -std=c++17 -O2 -shared -D_WIN32_WINNT=0x0A00 -DINCL_EXTRA_HTON_FUNCTIONS=1 -DLINK_PLATFORM_WINDOWS=1 -DASIO_STANDALONE=1 -DASIO_NO_TYPEID=1 -DNOMINMAX "-I$SdkPath\include" "-I$asioIncludes" (Join-Path $fixture 'peer.cpp') -o (Join-Path $out 'link_reference.dll') "-Wl,--out-implib,$out\liblink_reference.dll.a" -lmpr -lws2_32 -liphlpapi -lwinmm -lmswsock
    if ($LASTEXITCODE) { throw 'The GNU build of the Ableton peer failed.' }
} else {
    $build = Join-Path $out 'cmake'
    & cmake -S $fixture -B $build -A x64 "-DLINK_SDK_DIR=$SdkPath"
    if ($LASTEXITCODE) { throw 'CMake configuration for the Ableton peer failed.' }
    & cmake --build $build --config Release
    if ($LASTEXITCODE) { throw 'The MSVC build of the Ableton peer failed.' }
    $dllDir = Join-Path $build 'Release'
}

$runner = Join-Path $dllDir 'check-link-clock.exe'
& rustc --edition=2021 -O -L "native=$dllDir" (Join-Path $fixture 'compare.rs') -o $runner
if ($LASTEXITCODE) { throw 'The Rust test build failed.' }
& $runner
if ($LASTEXITCODE) { throw "The Ableton SDK tempo and phase test failed ($LASTEXITCODE)." }
