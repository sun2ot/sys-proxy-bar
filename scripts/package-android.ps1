param([switch]$Release)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path $PSScriptRoot
$tools = Join-Path $env:ANDROID_HOME 'build-tools/35.0.0'
$android = Join-Path $env:ANDROID_HOME 'platforms/android-35/android.jar'
$java = Join-Path $env:JAVA_HOME 'bin'
$source = Join-Path $root 'apps/android/app/src/main'
$components = Join-Path $root 'build/components/android'
$output = if ($Release) { 'android-signing' } else { 'android' }
$build = New-Item -Type Directory -Force "$root/build/$output"
$stage = New-Item -Type Directory "$build/package-$([Guid]::NewGuid().ToString('N'))"
try {
    $classes = New-Item -Type Directory "$stage/classes"
    $dex = New-Item -Type Directory "$stage/dex"
    $generated = New-Item -Type Directory "$stage/generated"
    $compiled = "$stage/compiled-resources.zip"
    & "$tools/aapt2.exe" compile --dir "$source/res" -o $compiled
    $extra = @()
    if (!$Release) { $extra += '--debug-mode' }
    & "$tools/aapt2.exe" link -I $android --manifest "$source/AndroidManifest.xml" -A "$components/assets" --java $generated @extra -o "$stage/resources.apk" $compiled
    $sources = (Get-ChildItem "$source/java" -Recurse -Filter '*.java').FullName
    $sources += (Get-ChildItem $generated -Recurse -Filter '*.java').FullName
    & "$java/javac.exe" -encoding UTF-8 --release 8 -classpath "$android;$components/nsh/classes.jar" -d $classes @sources
    & "$java/jar.exe" cf "$stage/classes.jar" -C $classes .
    $dexMode = if ($Release) { '--release' } else { '--debug' }
    & "$tools/d8.bat" $dexMode --min-api 29 --lib $android --output $dex "$stage/classes.jar" "$components/nsh/classes.jar"
    $zip = [IO.Compression.ZipFile]::Open("$stage/resources.apk",[IO.Compression.ZipArchiveMode]::Update)
    try {
        foreach ($file in (Get-ChildItem $dex -Filter 'classes*.dex')) {
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$file.FullName,$file.Name) | Out-Null
        }
        foreach ($abi in 'arm64-v8a','x86_64') {
            foreach ($name in 'libmihomo.so','librelay_android.so','libnsh.so') {
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,"$components/jniLibs/$abi/$name","lib/$abi/$name") | Out-Null
            }
        }
    } finally { $zip.Dispose() }
    & "$tools/zipalign.exe" -f -P 16 4 "$stage/resources.apk" "$stage/aligned.apk"
    if ($Release) {
        Copy-Item "$stage/aligned.apk" "$build/Relay-release-unsigned.apk" -Force
        return
    }
    $keydir = New-Item -ItemType Directory -Force (Join-Path $env:USERPROFILE '.android')
    $key = Join-Path $keydir 'debug.keystore'
    if (!(Test-Path $key)) {
        & "$java/keytool.exe" -genkeypair -keystore $key -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Android Debug,O=Android,C=US'
    }
    & "$tools/apksigner.bat" sign --ks $key --ks-pass pass:android --key-pass pass:android --ks-key-alias androiddebugkey `
        --v1-signing-enabled true --v2-signing-enabled true --v3-signing-enabled true `
        --out "$stage/signed.apk" "$stage/aligned.apk"
    & "$tools/apksigner.bat" verify "$stage/signed.apk"
    & "$tools/zipalign.exe" -c -P 16 4 "$stage/signed.apk"
    Copy-Item "$stage/signed.apk" "$build/Relay-debug.apk" -Force
} finally {
    $actual = (Resolve-Path -LiteralPath $stage).Path
    if ([IO.Path]::GetDirectoryName($actual) -eq $build.FullName -and $stage.Name -match '^package-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $actual -Recurse -Force
    }
}
