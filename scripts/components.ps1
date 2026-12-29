param([ValidateSet('windows','android','linux')][string]$Platform = 'windows', [switch]$LegacyWeb)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$cache = Join-Path $root 'build/downloads'
$out = Join-Path $root "build/components/$Platform"
New-Item -ItemType Directory -Force $cache,$out | Out-Null
function Get-Asset($repo, $tag, $name, $digest, $url = "https://github.com/$repo/releases/download/$tag/$name") {
    $file = Join-Path $cache $name
    if ((Test-Path $file) -and (Get-FileHash $file).Hash -eq $digest) { return $file }
    $temp = "$file.$PID.tmp"
    Invoke-WebRequest $url -OutFile $temp
    if ((Get-FileHash $temp).Hash -ne $digest) { throw "SHA-256 mismatch for $name" }
    Move-Item -LiteralPath $temp -Destination $file -Force
    return $file
}
$tag = 'v1.19.36'
if ($Platform -eq 'android') {
    $assets = New-Item -ItemType Directory -Force "$out/assets"
    Remove-Item "$assets/dashboard.zip","$assets/zashboard-LICENSE.txt" -ErrorAction SilentlyContinue
    Copy-Item "$root/LICENSE","$root/notices/nsh-LICENSE-APACHE.txt","$root/notices/circle-flags-LICENSE.txt","$root/notices/material-color-utilities-LICENSE.txt" -Destination $assets -Force
    $nshVersion = 'v0.11.1'
    if ((& nsh --version) -notmatch '^nsh 0\.11\.1 ') { throw 'Install Native Shell CLI 0.11.1' }
    $nshArchive = Get-Asset 'longbridge/nsh' $nshVersion "nsh-embed-android-$nshVersion.zip" '9102f125ad1effbe613f8ba07bb566d066819c179c7f1775907211337ca4e2c8' "https://github.com/longbridge/nsh/releases/download/$nshVersion/nsh-embed-android.zip"
    $nshDir = New-Item -ItemType Directory -Force "$out/nsh"
    $zip = [IO.Compression.ZipFile]::OpenRead($nshArchive)
    try {
        [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('nsh-embed-android/nsh.aar'), "$nshDir/nsh.aar", $true)
    } finally { $zip.Dispose() }
    $zip = [IO.Compression.ZipFile]::OpenRead("$nshDir/nsh.aar")
    try {
        [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('classes.jar'), "$nshDir/classes.jar", $true)
        foreach ($abi in 'arm64-v8a','x86_64') {
            $dir = New-Item -ItemType Directory -Force "$out/jniLibs/$abi"
            [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("jni/$abi/libnsh.so"), "$dir/libnsh.so", $true)
        }
    } finally { $zip.Dispose() }
    & nsh build "$root/ui" --release --out "$assets/nsh"
    if ($LASTEXITCODE) { throw 'Native Shell bundle build failed' }
    $revision = 'd3dadabf36a8bc9b957f3b023e2b41d47cc17cd0'
    $source = Get-Asset 'MetaCubeX/mihomo' $tag "mihomo-$revision.zip" 'a6ea60e8783b6c5206644317a366255b322788160d5ed969bb6cc832c921d459' "https://codeload.github.com/MetaCubeX/mihomo/zip/$revision"
    Expand-Archive -LiteralPath $source -DestinationPath $cache -Force
    $ndk = "$env:ANDROID_HOME/ndk/27.3.13750724/toolchains/llvm/prebuilt/windows-x86_64/bin"
    foreach ($abi in 'arm64-v8a','x86_64') {
        $arch,$triple = switch ($abi) {
            'arm64-v8a' { 'arm64','aarch64' }
            'x86_64' { 'amd64','x86_64' }
        }
        $dir = New-Item -ItemType Directory -Force "$out/jniLibs/$abi"
        $go = [Diagnostics.ProcessStartInfo]::new((Get-Command go.exe).Source)
        $go.UseShellExecute = $false
        $go.WorkingDirectory = "$cache/mihomo-$revision"
        $go.Environment['GOOS'] = 'android'
        $go.Environment['GOARCH'] = $arch
        $go.Environment['GOTOOLCHAIN'] = 'go1.26.12'
        $go.Environment['CGO_ENABLED'] = '1'
        $go.Environment['CC'] = "`"$ndk/$triple-linux-android29-clang.cmd`""
        foreach ($arg in 'build','-buildvcs=false','-tags','cmfa,with_gvisor','-trimpath','-ldflags',"-s -w -linkmode external -extldflags=-Wl,-z,max-page-size=16384 -X github.com/metacubex/mihomo/constant.Version=$tag",'-o',"$dir/libmihomo.so",'.') {
            $go.ArgumentList.Add($arg)
        }
        $process = [Diagnostics.Process]::Start($go)
        $process.WaitForExit()
        if ($process.ExitCode) { throw "Mihomo build failed for $abi" }
    }
    return
}
$geoRevision = '041e1cb664ed8df4f91f9c329d07face2565a1ec'
$geoAssets = @(
    @{ Name = 'geoip.dat'; Packaged = 'GeoIP.dat'; Digest = 'ee2eef2e340ee28729eb2a81929e20fc4662a98151f893f1a04bf4b275606ffc' },
    @{ Name = 'geosite.dat'; Packaged = 'GeoSite.dat'; Digest = '7c52dd8f1085a863529743896badb8a034b37b28f66f783dd62215b1f5c514e8' },
    @{ Name = 'country.mmdb'; Packaged = 'Country.mmdb'; Digest = 'fded1433834a974a398e7c8f2841246df152badbbb69264e4c14b24b98a63a66' },
    @{ Name = 'GeoLite2-ASN.mmdb'; Packaged = 'GeoLite2-ASN.mmdb'; Digest = '397f7c0549849a70463779c0710aa17c098ab705d98d0231f97e4cf4127a88c8' }
)
$geo = New-Item -ItemType Directory -Force "$out/geo"
foreach ($asset in $geoAssets) {
    $source = Get-Asset 'MetaCubeX/meta-rules-dat' $geoRevision $asset.Name $asset.Digest "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/$geoRevision/$($asset.Name)"
    Copy-Item $source "$geo/$($asset.Packaged)" -Force
}
if ($Platform -eq 'linux') {
    $core = Get-Asset 'MetaCubeX/mihomo' $tag "mihomo-linux-amd64-compatible-$tag.gz" 'fd5dffb1d8b3a9428fc63b42dc31c7620165cb46a76e0fe313eb1d41ef4d0f69'
    $inputStream = [IO.File]::OpenRead($core)
    $gzip = [IO.Compression.GZipStream]::new($inputStream, [IO.Compression.CompressionMode]::Decompress)
    $outputStream = [IO.File]::Create("$out/mihomo")
    try { $gzip.CopyTo($outputStream) }
    finally { $outputStream.Dispose(); $gzip.Dispose(); $inputStream.Dispose() }
}
if ($Platform -eq 'windows') {
    $core = Get-Asset 'MetaCubeX/mihomo' $tag "mihomo-windows-amd64-compatible-$tag.zip" 'db4f54de11ebc2e8dcfeb1fe5bee722a4cdcafe66c5f79fc652a55ad98911609'
    $zip = [IO.Compression.ZipFile]::OpenRead($core)
    try {
        $entry = $zip.Entries | Where-Object FullName -like '*.exe' | Select-Object -First 1
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,"$out/mihomo.exe",$true)
    } finally { $zip.Dispose() }
}
# Native builds must not retain legacy web files from a previous local build.
Remove-Item -LiteralPath "$out/ui","$out/zashboard-LICENSE.txt" -Recurse -Force -ErrorAction SilentlyContinue
if (!$LegacyWeb) { return }

$dashboard = Get-Asset 'Zephyruso/zashboard' 'v3.30.0' 'dist.zip' '1f91c014e61e768240a86ad0a9bd565b247ec5a0e26b125fb5d19076682905b7'
Copy-Item "$root/notices/zashboard-LICENSE.txt" -Destination $out -Force
$zip = [IO.Compression.ZipFile]::OpenRead($dashboard)
try {
    $index = $zip.Entries | Where-Object { $_.Name -eq 'index.html' } | Sort-Object { $_.FullName.Length } | Select-Object -First 1
    if (!$index) { throw 'Missing dashboard index.html' }
    $prefix = $index.FullName.Substring(0,$index.FullName.Length - 10)
    $base = [IO.Path]::GetFullPath("$out/ui") + [IO.Path]::DirectorySeparatorChar
    foreach ($entry in $zip.Entries) {
        if (!$entry.Name -or !$entry.FullName.StartsWith($prefix)) { continue }
        $dest = [IO.Path]::GetFullPath((Join-Path $base $entry.FullName.Substring($prefix.Length)))
        if (!$dest.StartsWith($base,[StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid dashboard path' }
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest)) | Out-Null
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$dest,$true)
    }
} finally { $zip.Dispose() }
