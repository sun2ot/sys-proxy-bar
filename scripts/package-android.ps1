param([switch]$Release)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path $PSScriptRoot
$tools = Join-Path $env:ANDROID_HOME 'build-tools/35.0.0'
$android = Join-Path $env:ANDROID_HOME 'platforms/android-35/android.jar'
$java = Join-Path $env:JAVA_HOME 'bin'
$source = Join-Path $root 'apps/android/app/src/main'
$components = Join-Path $root 'build/components/android'
$build = New-Item -Type Directory -Force "$root/build/android"
$stage = New-Item -Type Directory "$build/package-$([Guid]::NewGuid().ToString('N'))"
try {
    $classes = New-Item -Type Directory "$stage/classes"
    $dex = New-Item -Type Directory "$stage/dex"
    $sources = (Get-ChildItem "$source/java" -Recurse -Filter '*.java').FullName
    & "$java/javac.exe" -encoding UTF-8 --release 8 -classpath $android -d $classes @sources
    & "$java/jar.exe" cf "$stage/classes.jar" -C $classes .
    & "$tools/d8.bat" --min-api 29 --lib $android --output $dex "$stage/classes.jar"
    $extra = @()
    if (!$Release) { $extra += '--debug-mode' }
    & "$tools/aapt2.exe" link -I $android --manifest "$source/AndroidManifest.xml" -A "$components/assets" @extra -o "$stage/resources.apk"
    $zip = [IO.Compression.ZipFile]::Open("$stage/resources.apk",[IO.Compression.ZipArchiveMode]::Update)
    try {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,"$dex/classes.dex",'classes.dex') | Out-Null
        foreach ($abi in 'arm64-v8a','x86_64') {
            foreach ($name in 'libmihomo.so','librelay_android.so') {
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,"$components/jniLibs/$abi/$name","lib/$abi/$name") | Out-Null
            }
        }
    } finally { $zip.Dispose() }
    & "$tools/zipalign.exe" -f -p 4 "$stage/resources.apk" "$stage/aligned.apk"
    if ($Release) {
        Copy-Item "$stage/aligned.apk" "$build/Relay-release-unsigned.apk" -Force
        return
    }
    $keydir = New-Item -ItemType Directory -Force (Join-Path $env:USERPROFILE '.android')
    $key = Join-Path $keydir 'debug.keystore'
    if (!(Test-Path $key)) {
        & "$java/keytool.exe" -genkeypair -keystore $key -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Android Debug,O=Android,C=US'
    }
    & "$tools/apksigner.bat" sign --ks $key --ks-pass pass:android --key-pass pass:android --ks-key-alias androiddebugkey --out "$stage/signed.apk" "$stage/aligned.apk"
    & "$tools/apksigner.bat" verify "$stage/signed.apk"
    Copy-Item "$stage/signed.apk" "$build/Relay-debug.apk" -Force
} finally {
    $actual = (Resolve-Path -LiteralPath $stage).Path
    if ([IO.Path]::GetDirectoryName($actual) -eq $build.FullName -and $stage.Name -match '^package-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $actual -Recurse -Force
    }
}
