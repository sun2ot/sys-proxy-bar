param([string]$InnoSetupCompiler = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    & "$PSScriptRoot/components.ps1" windows
    & "$PSScriptRoot/build-desktop-ui.ps1" -Platform windows
    cargo build --locked --release -p relay-desktop --no-default-features --features windows --target x86_64-pc-windows-msvc --target-dir target
    if ($LASTEXITCODE) { throw 'Windows build failed' }
    Copy-Item target/x86_64-pc-windows-msvc/release/relay-desktop.exe build/components/windows/Relay.exe -Force
    Copy-Item LICENSE build/components/windows -Force
    & "$PSScriptRoot/package-windows.ps1" -InnoSetupCompiler $InnoSetupCompiler
} finally { Pop-Location }
