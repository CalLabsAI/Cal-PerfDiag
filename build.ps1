# Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
# SPDX-License-Identifier: MIT
# Builds or tests the app. Examples: .\build.ps1    .\build.ps1 test    .\build.ps1 streamdeck
# .\build.ps1 setup builds the installer with the app and the plugin in it. .\build.ps1 setup trial
# builds one that shows everything but changes nothing outside the temporary folder.
# Adds the tools that ship with Rust to the path, and builds in a short folder
# because the linker fails when paths are very long.
param([Parameter(ValueFromRemainingArguments)][string[]]$Command)
if (-not $Command) { $Command = 'build', '--release' }
$tools = Join-Path (rustc --print sysroot) 'lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained'
if (Test-Path $tools) { $env:PATH = "$tools;$env:PATH" }
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'cal-build' }
if ($Command[0] -eq 'setup') {
    # The installer holds the other two, so they are built first, each by this same script.
    & $PSCommandPath
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & $PSCommandPath streamdeck
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $env:CAL_SETUP_APP = "$PSScriptRoot\dist\Cal-PerfDiag.exe"
    $env:CAL_SETUP_PLUGIN = "$PSScriptRoot\dist\Cal-PerfDiag.streamDeckPlugin"
    $trial = $Command -contains 'trial'
    $name = if ($trial) { 'Cal-PerfDiag-Setup-trial.exe' } else { 'Cal-PerfDiag-Setup.exe' }
    $extra = @(if ($trial) { '--features', 'trial' })
    Push-Location $PSScriptRoot
    try { cargo build --release --package perfdiag-setup @extra } finally {
        Pop-Location
        $env:CAL_SETUP_APP = $env:CAL_SETUP_PLUGIN = $null
    }
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Copy-Item "$env:CARGO_TARGET_DIR\release\Cal-PerfDiag-Setup.exe" "$PSScriptRoot\dist\$name" -Force
    '{0:N0} KB  dist\{1}' -f ((Get-Item "$PSScriptRoot\dist\$name").Length / 1KB), $name
    exit 0
}
Push-Location $PSScriptRoot
$deck = $Command[0] -eq 'streamdeck'
if ($deck) { $Command = 'build', '--release', '--package', 'perfdiag-streamdeck' }
try {
    # The DLL that draws inside games goes into the exe, so it is built first.
    if (-not $deck -and $Command[0] -in 'build', 'test', 'run' -and $Command -notcontains 'perfdiag-hook') {
        cargo build --release --package perfdiag-hook
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        $env:CAL_HOOK_DLL = "$env:CARGO_TARGET_DIR\release\perfdiag_hook.dll"
    }
    cargo @Command
} finally { Pop-Location }
if ($deck) {
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    # The Stream Deck software installs a zip with the plugin's folder in it. The entries are written
    # one by one, because Windows PowerShell would put backslashes in their names.
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $name = 'com.callabsai.perfdiag.sdPlugin'
    $folder = "$PSScriptRoot\streamdeck\$name"
    New-Item -ItemType Directory -Force "$PSScriptRoot\dist" | Out-Null
    $to = "$PSScriptRoot\dist\Cal-PerfDiag.streamDeckPlugin"
    if (Test-Path $to) { Remove-Item $to }
    $files = [ordered]@{}
    Get-ChildItem $folder -Recurse -File | Sort-Object FullName | Where-Object Extension -ne '.exe' | ForEach-Object {
        $files[$_.FullName.Substring($folder.Length + 1).Replace('\', '/')] = $_.FullName
    }
    $files['LICENSE'] = "$PSScriptRoot\LICENSE"
    $files['perfdiag-streamdeck.exe'] = "$env:CARGO_TARGET_DIR\release\perfdiag-streamdeck.exe"
    $zip = [IO.Compression.ZipFile]::Open($to, 'Create')
    try {
        foreach ($file in $files.GetEnumerator()) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file.Value, "$name/$($file.Key)", 'Optimal')
        }
    } finally { $zip.Dispose() }
    '{0:N0} KB  dist\Cal-PerfDiag.streamDeckPlugin' -f ((Get-Item $to).Length / 1KB)
    exit 0
}
if ($LASTEXITCODE -eq 0 -and $Command[0] -eq 'build' -and $Command -contains '--release') {
    New-Item -ItemType Directory -Force "$PSScriptRoot\dist" | Out-Null
    Copy-Item "$env:CARGO_TARGET_DIR\release\Cal-PerfDiag.exe" "$PSScriptRoot\dist\" -Force
    '{0:N0} KB  dist\Cal-PerfDiag.exe' -f ((Get-Item "$PSScriptRoot\dist\Cal-PerfDiag.exe").Length / 1KB)
}
exit $LASTEXITCODE
