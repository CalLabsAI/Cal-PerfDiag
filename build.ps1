# Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
# SPDX-License-Identifier: MIT
# Builds or tests the app. Examples: .\build.ps1    .\build.ps1 test
# Adds the tools that ship with Rust to the path, and builds in a short folder
# because the linker fails when paths are very long.
param([Parameter(ValueFromRemainingArguments)][string[]]$Command)
if (-not $Command) { $Command = 'build', '--release' }
$tools = Join-Path (rustc --print sysroot) 'lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained'
if (Test-Path $tools) { $env:PATH = "$tools;$env:PATH" }
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'cal-build' }
Push-Location $PSScriptRoot
try {
    # The DLL that draws inside games goes into the exe, so it is built first.
    if ($Command[0] -in 'build', 'test', 'run' -and $Command -notcontains 'perfdiag-hook') {
        cargo build --release --package perfdiag-hook
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        $env:CAL_HOOK_DLL = "$env:CARGO_TARGET_DIR\release\perfdiag_hook.dll"
    }
    cargo @Command
} finally { Pop-Location }
if ($LASTEXITCODE -eq 0 -and $Command[0] -eq 'build' -and $Command -contains '--release') {
    New-Item -ItemType Directory -Force "$PSScriptRoot\dist" | Out-Null
    Copy-Item "$env:CARGO_TARGET_DIR\release\Cal-PerfDiag.exe" "$PSScriptRoot\dist\" -Force
    '{0:N0} KB  dist\Cal-PerfDiag.exe' -f ((Get-Item "$PSScriptRoot\dist\Cal-PerfDiag.exe").Length / 1KB)
}
exit $LASTEXITCODE
