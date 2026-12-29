param([switch]$Release)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$sdk = $env:ANDROID_HOME
if (!$sdk) { throw 'Set ANDROID_HOME to the Android SDK directory' }
$ndk = "$sdk/ndk/27.3.13750724/toolchains/llvm/prebuilt/windows-x86_64/bin"
$lld = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-msvc/bin/gcc-ld/ld.lld.exe'
if (!(Test-Path "$ndk/clang.exe")) { throw 'Install Android NDK 27.3.13750724' }
Push-Location $root
try {
    & "$PSScriptRoot/components.ps1" android
    foreach ($abi in 'arm64-v8a','x86_64') {
        $target = if ($abi -eq 'arm64-v8a') { 'aarch64-linux-android' } else { 'x86_64-linux-android' }
        $clang = "$ndk/${target}29-clang.cmd"
        $suffix = $target.Replace('-','_')
        Set-Item "Env:CC_$suffix" $clang
        Set-Item "Env:AR_$suffix" "$ndk/llvm-ar.exe"
        Set-Item "Env:CARGO_TARGET_$($suffix.ToUpperInvariant())_LINKER" "$ndk/clang.exe"
        Set-Item "Env:CARGO_TARGET_$($suffix.ToUpperInvariant())_RUSTFLAGS" "-C link-arg=--target=${target}29 -C link-arg=--ld-path=$lld -C link-arg=-Wl,-z,max-page-size=16384"
        cargo build --locked --release -p relay-android --no-default-features --features android --target $target --target-dir target
        if ($LASTEXITCODE) { throw "Rust build failed for $abi" }
        Copy-Item -Force "target/$target/release/librelay_android.so" "build/components/android/jniLibs/$abi/"
    }
    & "$PSScriptRoot/package-android.ps1" -Release:$Release
} finally { Pop-Location }
