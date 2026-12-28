param([string]$InnoSetupCompiler = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    & "$PSScriptRoot/components.ps1" windows
    & "$PSScriptRoot/build-desktop-ui.ps1" -Platform windows
    cargo build --locked --release -p relay-desktop
    if ($LASTEXITCODE) { throw 'Windows build failed' }
    Copy-Item target/release/relay-desktop.exe build/components/windows/Relay.exe -Force
    Copy-Item LICENSE build/components/windows -Force
    & "$PSScriptRoot/package-windows.ps1" -InnoSetupCompiler $InnoSetupCompiler
} finally { Pop-Location }
