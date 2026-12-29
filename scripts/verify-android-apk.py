#!/usr/bin/env python3
"""Verify the ARM64 APK produced by the native Android build."""
import hashlib
import json
import struct
import sys
import zipfile
from pathlib import Path


def verify_arm64_elf(data: bytes, name: str):
    # ELF64 little-endian, EM_AARCH64.
    header = struct.unpack_from("<16sHHIQQQIHHHHHH", data)
    if header[0][:6] != b"\x7fELF\x02\x01" or header[2] != 183:
        raise ValueError(f"{name}: expected an ARM64 ELF shared library")
    phoff, phentsize, phnum = header[5], header[9], header[10]
    load_count = 0
    for i in range(phnum):
        kind, _, offset, virtual, _, _, _, align = struct.unpack_from("<IIQQQQQQ", data, phoff + i * phentsize)
        if kind != 1:  # PT_LOAD
            continue
        load_count += 1
        if align < 16384 or offset % 16384 != virtual % 16384:
            raise ValueError(f"{name}: PT_LOAD is not compatible with 16 KiB pages")
    if load_count == 0:
        raise ValueError(f"{name}: missing loadable ELF segments")


def main():
    apk_path, bundle_path, bundle_sha = sys.argv[1:]
    bundle = Path(bundle_path)
    native = {
        "lib/arm64-v8a/libmihomo.so",
        "lib/arm64-v8a/librelay_android.so",
        "lib/arm64-v8a/libnsh.so",
    }
    assets = {f"assets/nsh/{path.relative_to(bundle).as_posix()}": path for path in bundle.rglob("*") if path.is_file()}
    licenses = {"assets/" + name for name in (
        "LICENSE", "nsh-LICENSE-APACHE.txt", "circle-flags-LICENSE.txt", "material-color-utilities-LICENSE.txt"
    )}
    geo_manifest = json.loads(Path(__file__).with_name("geo-assets.json").read_text(encoding="utf-8"))
    geo = {"assets/geo/" + asset["filename"]: asset["sha256"] for asset in geo_manifest["assets"]}
    with zipfile.ZipFile(apk_path) as apk:
        bad = apk.testzip()
        if bad is not None:
            raise ValueError(f"APK CRC failed: {bad}")
        files = {entry.filename for entry in apk.infolist() if not entry.is_dir()}
        if len(files) != sum(not entry.is_dir() for entry in apk.infolist()):
            raise ValueError("APK contains duplicate file names")
        if {name for name in files if name.startswith("lib/")} != native:
            raise ValueError("APK native library list differs from ARM64 contract")
        if not licenses <= files or "classes.dex" not in files or "AndroidManifest.xml" not in files:
            raise ValueError("APK missing application or required licenses")
        if {name for name in files if name.startswith("assets/nsh/")} != set(assets):
            raise ValueError("APK NSH asset list differs from tested release bundle")
        if hashlib.sha256(apk.read("assets/nsh/bundle.nshc")).hexdigest() != bundle_sha:
            raise ValueError("APK NSH bytecode digest differs from tested release bundle")
        for name, path in assets.items():
            if apk.read(name) != path.read_bytes():
                raise ValueError(f"APK NSH asset mismatch: {name}")
        if {name for name in files if name.startswith("assets/geo/")} != set(geo):
            raise ValueError("APK GEO asset list differs from pinned manifest")
        for name, digest in geo.items():
            with apk.open(name) as source:
                if hashlib.file_digest(source, "sha256").hexdigest() != digest:
                    raise ValueError(f"APK GEO asset digest mismatch: {name}")
        for name in sorted(native):
            verify_arm64_elf(apk.read(name), name)
        print(f"Verified APK CRC, {len(native)} ARM64 ELF files with 16 KiB alignment, {len(assets)} tested NSH files, {len(geo)} verified GEO resources and required licenses")


if __name__ == "__main__":
    main()
