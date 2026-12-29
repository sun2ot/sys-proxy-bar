param(
    [string]$Payload = '',
    [string]$InnoSetupCompiler = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (!$Payload) { $Payload = Join-Path $root 'build/components/windows' }
$Payload = (Resolve-Path -LiteralPath $Payload).Path
foreach ($file in 'ui','zashboard-LICENSE.txt') {
    if (Test-Path -LiteralPath (Join-Path $Payload $file)) { throw "Legacy web payload is not part of the native installer: $file" }
}
foreach ($file in 'Relay.exe','Relay-ui.exe','mihomo.exe','LICENSE','nsh/bundle.nshc','geo/GeoIP.dat','geo/GeoSite.dat','geo/Country.mmdb','geo/GeoLite2-ASN.mmdb') {
    if (!(Test-Path -LiteralPath (Join-Path $Payload $file) -PathType Leaf)) { throw "Missing Windows payload: $file" }
}
if (!$InnoSetupCompiler) {
    $command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($command) { $InnoSetupCompiler = $command.Source }
}
if (!$InnoSetupCompiler) {
    $InnoSetupCompiler = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 7\ISCC.exe"
    ) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
}
if (!$InnoSetupCompiler) { throw 'Install Inno Setup 6.5 or later, or specify -InnoSetupCompiler' }
$version = [regex]::Match((Get-Content -LiteralPath "$root/Cargo.toml" -Raw), '(?m)^version\s*=\s*"([^"]+)"\s*$').Groups[1].Value
if (!$version) { throw 'Relay version missing from Cargo.toml' }
$output = New-Item -ItemType Directory -Force "$root/build"
$installer = Join-Path $output.FullName "Relay-$version-windows-x64-setup.exe"
& $InnoSetupCompiler "/DAppVersion=$version" "/DPayloadDir=$Payload" "/DOutputDir=$($output.FullName)" "$root/apps/windows/package/relay.iss"
if ($LASTEXITCODE) { throw 'Windows installer build failed' }
if (!(Test-Path -LiteralPath $installer -PathType Leaf)) { throw 'Windows installer missing' }
$hash = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $(Split-Path $installer -Leaf)" | Set-Content -LiteralPath "$installer.sha256" -Encoding ascii
Write-Host "Windows installer: $installer"
