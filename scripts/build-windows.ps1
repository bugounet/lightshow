[CmdletBinding()]
param(
    [switch]$ProbeOnly
)

$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
Push-Location -LiteralPath $project
try {
    . (Join-Path $PSScriptRoot 'use-rust.ps1')
    $cargo = (Get-Command cargo.exe -CommandType Application | Select-Object -First 1).Source
    $rustc = (Get-Command rustc.exe -CommandType Application | Select-Object -First 1).Source
    & $rustc -vV
    if ($LASTEXITCODE -ne 0) { throw 'The Windows Rust compiler is unavailable.' }
    & $cargo -V
    if ($LASTEXITCODE -ne 0) { throw 'Cargo for Windows is unavailable.' }

    # This probe uses only Rust std and USER32. It can run before the project's
    # dependencies have been downloaded from crates.io.
    $probe = Join-Path $project 'target\probe\lightshow-window.exe'
    New-Item -ItemType Directory -Force -Path (Split-Path $probe) | Out-Null
    # Rerunning the command while the previous diagnostic is visible should
    # reuse its existing window instead of replacing a running Windows image.
    $window = Get-Process -Name 'lightshow-window' -ErrorAction SilentlyContinue |
        Where-Object Path -EQ $probe | Select-Object -First 1
    if (!$window) {
        & $rustc 'src\bin\probe.rs' --edition=2021 -o $probe
        if ($LASTEXITCODE -ne 0) { throw 'Could not compile or link the Win32 probe.' }
        $window = Start-Process -FilePath $probe -PassThru
    }
    if (!$window.WaitForInputIdle(10000)) { throw 'The diagnostic window is unresponsive.' }
    Write-Output "Diagnostic window launched (PID $($window.Id))."
    if ($ProbeOnly) { return }

    & $cargo test
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed.' }
    $events = & $cargo build --release --bin lightshow --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw 'The release build failed.' }
    $artifact = $events | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'lightshow' -and $_.executable } |
        Select-Object -Last 1
    if (!$artifact) { throw 'Cargo did not report the executable path.' }
    $executable = $artifact.executable
    if (!$window.HasExited) { [void]$window.CloseMainWindow() }
    $running = Start-Process -FilePath $executable -PassThru
    if (!$running.WaitForInputIdle(10000)) { throw "The process $($running.Id) is unresponsive." }
    Write-Output "Lightshow launched (PID $($running.Id)) : $executable"
}
finally {
    Pop-Location
}



