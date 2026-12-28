param(
    [Parameter(Mandatory=$true)][ValidateSet('windows','linux')][string]$Platform,
    [string]$LinuxUiBinary = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = '0.11.1'
Push-Location $root
try {
    if (!(Get-Command nsh -ErrorAction SilentlyContinue)) { throw "Install Native Shell $version (https://nsh.dev/docs/installation/) and add nsh to PATH" }
    if (!(nsh --version).StartsWith("nsh $version ")) { throw "Native Shell $version is required for matching bytecode and runtime" }
    $output = New-Item -ItemType Directory -Force "build/components/$Platform"
    nsh build ui/native.tsx --release --out "$($output.FullName)/nsh"
    if ($LASTEXITCODE) { throw 'NSH bundle build failed' }
    if (!(Test-Path "$($output.FullName)/nsh/bundle.nshc")) { throw 'NSH bytecode not found' }
    if ($Platform -eq 'linux' -and $IsWindows) {
        if (!$LinuxUiBinary) { throw 'A Linux-built relay-native-ui binary is required for Windows cross-packaging (-LinuxUiBinary path)' }
        Copy-Item -LiteralPath $LinuxUiBinary -Destination "$($output.FullName)/relay-native-ui" -Force
    }
    if ($Platform -eq 'windows') {
        cargo build --manifest-path apps/desktop-ui/Cargo.toml --locked --release --no-default-features --features windows --target x86_64-pc-windows-msvc --target-dir apps/desktop-ui/target
        if ($LASTEXITCODE) { throw 'Windows NSH runner build failed' }
        Copy-Item apps/desktop-ui/target/x86_64-pc-windows-msvc/release/relay-native-ui.exe "$($output.FullName)/Relay-ui.exe" -Force
    }
    if ($Platform -eq 'linux' -and !$IsWindows) {
        cargo build --manifest-path apps/desktop-ui/Cargo.toml --locked --release --no-default-features --features linux --target x86_64-unknown-linux-gnu --target-dir apps/desktop-ui/target
        if ($LASTEXITCODE) { throw 'Linux NSH runner build failed' }
        Copy-Item apps/desktop-ui/target/x86_64-unknown-linux-gnu/release/relay-native-ui "$($output.FullName)/relay-native-ui" -Force
    }
    Copy-Item notices/nsh-LICENSE-APACHE.txt,notices/circle-flags-LICENSE.txt,notices/material-color-utilities-LICENSE.txt -Destination $output -Force
} finally { Pop-Location }
