#!/usr/bin/env bash
# Native Shell UI plus the existing Rust JNI, Android VPN service, and Mihomo.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
: "${ANDROID_HOME:?Set ANDROID_HOME}"
: "${JAVA_HOME:?Set JAVA_HOME}"
sdk="$ANDROID_HOME"
ndk="$sdk/ndk/27.3.13750724/toolchains/llvm/prebuilt/linux-x86_64/bin"
tools="$sdk/build-tools/35.0.1"
android="$sdk/platforms/android-35/android.jar"
cache="$root/build/downloads"
components="$root/build/components/android"
source="$root/apps/android/app/src/main"
version=v1.19.36
revision=d3dadabf36a8bc9b957f3b023e2b41d47cc17cd0
nsh_version=v0.11.1
read -ra abis <<< "${RELAY_ANDROID_ABIS:-arm64-v8a x86_64}"
app_package="${RELAY_ANDROID_PACKAGE:-net.relay.client}"
case "$app_package" in
    net.relay.client|net.relay.client.beta|net.relay.client.ci) ;;
    *) echo "Unsupported application package: $app_package" >&2; exit 1 ;;
esac
debug=true
if [[ "${1:-}" == --release ]]; then debug=false; fi
[[ -x "$ndk/clang" && -f "$android" && -x "$tools/aapt2" ]]
if [[ -z "${RELAY_NSH_BUNDLE_DIR:-}" ]]; then
    [[ "$(nsh --version)" == "nsh ${nsh_version#v} "* ]]
fi
mkdir -p "$cache" "$components/assets" "$components/nsh"

get_asset() {
    local name=$1 digest=$2 url=$3
    if ! echo "$digest  $cache/$name" | sha256sum -c --status; then
        curl -fL --retry 2 "$url" -o "$cache/$name.tmp"
        echo "$digest  $cache/$name.tmp" | sha256sum -c
        mv "$cache/$name.tmp" "$cache/$name"
    fi
}
get_asset "mihomo-$revision.zip" a6ea60e8783b6c5206644317a366255b322788160d5ed969bb6cc832c921d459 "https://codeload.github.com/MetaCubeX/mihomo/zip/$revision"
get_asset "nsh-embed-android-$nsh_version.zip" 9102f125ad1effbe613f8ba07bb566d066819c179c7f1775907211337ca4e2c8 "https://github.com/longbridge/nsh/releases/download/$nsh_version/nsh-embed-android.zip"

# Ship the same pinned Geo databases as the desktop installers, including on
# fresh installations that cannot download them before their VPN is usable.
geo_manifest=$(python3 - "$root/scripts/geo-assets.json" <<'PYGEO'
import json, sys
manifest = json.load(open(sys.argv[1], encoding="utf-8"))
for asset in manifest["assets"]:
    print(asset["remote"], asset["filename"], asset["sha256"],
          f"https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/{manifest['revision']}/{asset['remote']}")
PYGEO
)
mkdir -p "$components/assets/geo"
while read -r remote filename digest url; do
    get_asset "$remote" "$digest" "$url"
    cp "$cache/$remote" "$components/assets/geo/$filename"
done <<< "$geo_manifest"

rm -f "$components/assets/dashboard.zip" "$components/assets/zashboard-LICENSE.txt"
cp LICENSE notices/nsh-LICENSE-APACHE.txt notices/circle-flags-LICENSE.txt notices/material-color-utilities-LICENSE.txt "$components/assets/"
unzip -p "$cache/nsh-embed-android-$nsh_version.zip" nsh-embed-android/nsh.aar > "$components/nsh/nsh.aar"
unzip -p "$components/nsh/nsh.aar" classes.jar > "$components/nsh/classes.jar"
rm -rf "$components/assets/nsh"
if [[ -n "${RELAY_NSH_BUNDLE_DIR:-}" ]]; then
    cp -a "$RELAY_NSH_BUNDLE_DIR" "$components/assets/nsh"
else
    nsh build ui --release --out "$components/assets/nsh"
fi
[[ -f "$components/assets/nsh/bundle.nshc" ]]
unzip -qo "$cache/mihomo-$revision.zip" -d "$cache"
for abi in "${abis[@]}"; do
    case "$abi" in
        arm64-v8a) triple=aarch64-linux-android; arch=arm64 ;;
        x86_64) triple=x86_64-linux-android; arch=amd64 ;;
        *) echo "Unsupported ABI: $abi" >&2; exit 1 ;;
    esac
    mkdir -p "$components/jniLibs/$abi"
    clang="$ndk/${triple}29-clang"
    (
        cd "$cache/mihomo-$revision"
        GOOS=android GOARCH="$arch" GOTOOLCHAIN=go1.26.12 CGO_ENABLED=1 CC="$clang" \
            go build -buildvcs=false -tags cmfa,with_gvisor -trimpath \
              -ldflags "-s -w -linkmode external -extldflags=-Wl,-z,max-page-size=16384 -X github.com/metacubex/mihomo/constant.Version=$version" \
              -o "$components/jniLibs/$abi/libmihomo.so" .
    )
    suffix=${triple//-/_}
    env "CC_$suffix=$clang" "AR_$suffix=$ndk/llvm-ar" \
        "CARGO_TARGET_${suffix^^}_LINKER=$clang" \
        "CARGO_TARGET_${suffix^^}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384" \
        cargo build --locked --release -p relay-android --no-default-features --features android --target "$triple" --target-dir target
    cp "target/$triple/release/librelay_android.so" "$components/jniLibs/$abi/"
    unzip -p "$components/nsh/nsh.aar" "jni/$abi/libnsh.so" > "$components/jniLibs/$abi/libnsh.so"
done

output="$root/build/android"
artifact=Relay
if [[ "$app_package" == net.relay.client.beta ]]; then artifact=Relay-beta; fi
if [[ "$app_package" == net.relay.client.ci ]]; then artifact=Relay-ci; fi
if ! "$debug"; then output="$root/build/android-signing"; fi
mkdir -p "$output"
stage=$(mktemp -d "$output/package-XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/classes" "$stage/dex" "$stage/generated"
"$tools/aapt2" compile --dir "$source/res" -o "$stage/compiled-resources.zip"
extra=()
if "$debug"; then extra+=(--debug-mode); fi
manifest="$source/AndroidManifest.xml"
if [[ "$app_package" != net.relay.client ]]; then
    # Keep Java resource and JNI namespaces while installing in parallel.
    python3 - "$manifest" "$stage/AndroidManifest.xml" "$app_package" <<'PYMANIFEST'
import sys, xml.etree.ElementTree as ET
source, output, package = sys.argv[1:]
ns = 'http://schemas.android.com/apk/res/android'
ET.register_namespace('android', ns)
a = lambda name: '{' + ns + '}' + name
tree = ET.parse(source)
root = tree.getroot()
original = root.attrib['package']
root.set('package', package)
for element in root:
    if element.tag in ('permission', 'uses-permission'):
        name = element.get(a('name'), '')
        if name.startswith(original + '.'):
            element.set(a('name'), package + name[len(original):])
application = root.find('application')
application.set(a('label'), 'Relay Beta' if package.endswith('.beta') else 'Relay CI')
for element in application:
    if element.tag in ('activity', 'activity-alias', 'service', 'receiver', 'provider'):
        for attribute in ('name', 'targetActivity'):
            name = element.get(a(attribute), '')
            if name.startswith('.'):
                element.set(a(attribute), original + name)
tree.write(output, encoding='utf-8', xml_declaration=True)
PYMANIFEST
    manifest="$stage/AndroidManifest.xml"
    extra+=(--custom-package net.relay.client)
fi
"$tools/aapt2" link -I "$android" --manifest "$manifest" \
    -A "$components/assets" --java "$stage/generated" "${extra[@]}" \
    -o "$stage/resources.apk" "$stage/compiled-resources.zip"
mapfile -d '' sources < <(find "$source/java" "$stage/generated" -name '*.java' -print0)
"$JAVA_HOME/bin/javac" -encoding UTF-8 --release 8 -classpath "$android:$components/nsh/classes.jar" \
    -d "$stage/classes" "${sources[@]}"
if [[ "${RELAY_RUN_ANDROID_TESTS:-0}" == 1 ]]; then
    mkdir -p "$stage/tests"
    tests=("$root/apps/android/tests/"*Test.java)
    test_cp="$android:$components/nsh/classes.jar:$stage/classes"
    "$JAVA_HOME/bin/javac" -encoding UTF-8 --release 8 -classpath "$test_cp" -d "$stage/tests" "${tests[@]}"
    for test in "${tests[@]}"; do
        "$JAVA_HOME/bin/java" -cp "$test_cp:$stage/tests" "net.relay.client.$(basename "$test" .java)"
    done
fi
"$JAVA_HOME/bin/jar" cf "$stage/classes.jar" -C "$stage/classes" .
dex_mode=--debug
if ! "$debug"; then dex_mode=--release; fi
"$tools/d8" "$dex_mode" --min-api 29 --lib "$android" --output "$stage/dex" \
    "$stage/classes.jar" "$components/nsh/classes.jar"
python3 - "$stage" "$components" "${abis[@]}" <<'PY'
import pathlib, sys, zipfile
stage, components = map(pathlib.Path, sys.argv[1:3])
with zipfile.ZipFile(stage / 'resources.apk', 'a', compression=zipfile.ZIP_DEFLATED) as apk:
    for dex in sorted((stage / 'dex').glob('classes*.dex')):
        apk.write(dex, dex.name)
    for abi in sys.argv[3:]:
        for name in ('libmihomo.so', 'librelay_android.so', 'libnsh.so'):
            apk.write(components / 'jniLibs' / abi / name, f'lib/{abi}/{name}')
PY
"$tools/zipalign" -f -P 16 4 "$stage/resources.apk" "$stage/aligned.apk"
if ! "$debug"; then
    cp "$stage/aligned.apk" "$output/$artifact-release-unsigned.apk"
    exit
fi
key_name=debug.keystore
if [[ "$app_package" == net.relay.client.beta ]]; then key_name=beta-debug.keystore; fi
if [[ "$app_package" == net.relay.client.ci ]]; then key_name=ci-debug.keystore; fi
key="${RELAY_DEBUG_KEYSTORE:-$root/build/signing/$key_name}"
if [[ ! -f "$key" ]]; then
    if [[ "$app_package" == net.relay.client.beta && "${RELAY_CREATE_BETA_DEBUG_KEY:-0}" != 1 ]]; then
        echo "Beta signing key missing; restore the existing key, or explicitly set RELAY_CREATE_BETA_DEBUG_KEY=1 for a new installation identity." >&2
        exit 1
    fi
    mkdir -p "$(dirname "$key")"
    "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$key" -storepass android -keypass android \
        -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Android Debug,O=Android,C=US'
fi
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --key-pass pass:android --ks-key-alias androiddebugkey \
    --v1-signing-enabled true --v2-signing-enabled true --v3-signing-enabled true \
    --out "$stage/signed.apk" "$stage/aligned.apk"
"$tools/apksigner" verify "$stage/signed.apk"
"$tools/zipalign" -c -P 16 4 "$stage/signed.apk"
cp "$stage/signed.apk" "$output/$artifact-debug.apk"
