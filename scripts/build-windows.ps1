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
    Compress-Archive -Path build/components/windows/* -DestinationPath build/Relay-windows-x64.zip -Force
} finally { Pop-Location }
