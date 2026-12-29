import argparse
import gzip
import hashlib
import io
from pathlib import Path
import tarfile
import tomllib


def tar_archive(files):
    stream = io.BytesIO()
    with tarfile.open(fileobj=stream, mode="w", format=tarfile.GNU_FORMAT) as archive:
        directories = set()
        for name, content, mode in sorted(files):
            for directory in reversed(Path(name).parents):
                if str(directory) == "." or directory.as_posix() in directories:
                    continue
                info = tarfile.TarInfo("./" + directory.as_posix())
                info.type = tarfile.DIRTYPE
                info.mode = 0o755
                info.uname = info.gname = "root"
                archive.addfile(info)
                directories.add(directory.as_posix())
            info = tarfile.TarInfo("./" + name)
            info.size = len(content)
            info.mode = mode
            info.uname = info.gname = "root"
            archive.addfile(info, io.BytesIO(content))
    return gzip.compress(stream.getvalue(), mtime=0)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    version = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    components = root / "build/components/linux"
    package = root / "apps/linux/package"
    geo = components / "geo"
    binary = args.binary.read_bytes()
    if binary[:4] != b"\x7fELF" or binary[4:6] != b"\x02\x01" or binary[18:20] != b"\x3e\x00":
        raise ValueError("relay-linux 必须为 Linux amd64 ELF")
    ui_binary = (components / "relay-native-ui").read_bytes()
    if ui_binary[:4] != b"\x7fELF" or ui_binary[4:6] != b"\x02\x01" or ui_binary[18:20] != b"\x3e\x00":
        raise ValueError("relay-native-ui 必须为 Linux amd64 ELF")
    files = [
        ("usr/lib/relay/relay-linux", binary, 0o755),
        ("usr/lib/relay/relay-native-ui", ui_binary, 0o755),
        ("usr/share/doc/relay/nsh-LICENSE-APACHE.txt", (root / "notices/nsh-LICENSE-APACHE.txt").read_bytes(), 0o644),
        ("usr/share/doc/relay/circle-flags-LICENSE.txt", (root / "notices/circle-flags-LICENSE.txt").read_bytes(), 0o644),
        ("usr/share/doc/relay/material-color-utilities-LICENSE.txt", (root / "notices/material-color-utilities-LICENSE.txt").read_bytes(), 0o644),
        ("usr/lib/relay/mihomo", (components / "mihomo").read_bytes(), 0o755),
        ("usr/bin/relay", (package / "relay").read_text(encoding="utf-8").encode(), 0o755),
        ("usr/lib/relay/relay-helper", (package / "relay-helper").read_text(encoding="utf-8").encode(), 0o755),
        ("usr/lib/systemd/user/relay.service", (package / "relay.service").read_bytes(), 0o644),
        ("usr/share/applications/net.relay.client.desktop", (package / "relay.desktop").read_bytes(), 0o644),
        ("usr/share/icons/hicolor/scalable/apps/relay.svg", (root / "assets/icons/relay-app.svg").read_bytes(), 0o644),
        ("usr/share/icons/hicolor/scalable/apps/net.relay.client.svg", (root / "assets/icons/relay-app.svg").read_bytes(), 0o644),
        ("usr/share/icons/hicolor/scalable/apps/relay-menu-checkbox-on.svg", (root / "assets/icons/relay-menu-checkbox-on.svg").read_bytes(), 0o644),
        ("usr/share/icons/hicolor/scalable/apps/relay-menu-checkbox-off.svg", (root / "assets/icons/relay-menu-checkbox-off.svg").read_bytes(), 0o644),
        (
            "usr/share/polkit-1/actions/org.relay.client.policy",
            (package / "org.relay.client.policy").read_bytes(),
            0o644,
        ),
        ("usr/share/doc/relay/LICENSE", (root / "LICENSE").read_bytes(), 0o644),
        (
            "usr/share/doc/relay/zashboard-LICENSE.txt",
            (root / "notices/zashboard-LICENSE.txt").read_bytes(),
            0o644,
        ),
        ("usr/share/doc/relay/README.md", (root / "README.md").read_bytes(), 0o644),
        (
            "usr/share/doc/relay/copyright",
            b"Relay: GPL-3.0-only; Mihomo: GPL-3.0; zashboard: MIT; NSH and Material Color Utilities: Apache-2.0.\n"
            b"Relay license: /usr/share/doc/relay/LICENSE\n"
            b"zashboard license: /usr/share/doc/relay/zashboard-LICENSE.txt\n"
            b"NSH license: /usr/share/doc/relay/nsh-LICENSE-APACHE.txt\n"
            b"Material Color Utilities license: /usr/share/doc/relay/material-color-utilities-LICENSE.txt\n",
            0o644,
        ),
    ]
    for name in ["GeoIP.dat", "GeoSite.dat", "Country.mmdb", "GeoLite2-ASN.mmdb"]:
        resource = geo / name
        if not resource.is_file():
            raise ValueError(f"发行包缺少 Geo 资源：{name}")
        files.append((f"usr/lib/relay/geo/{name}", resource.read_bytes(), 0o644))
    for path in sorted((components / "ui").rglob("*")):
        if path.is_file():
            files.append(("usr/share/relay/ui/" + path.relative_to(components / "ui").as_posix(), path.read_bytes(), 0o644))
    if not (components / "nsh/bundle.nshc").is_file():
        raise ValueError("发行包缺少 NSH 界面")
    for path in sorted((components / "nsh").rglob("*")):
        if path.is_file():
            files.append(("usr/lib/relay/nsh/" + path.relative_to(components / "nsh").as_posix(), path.read_bytes(), 0o644))
    if not (components / "ui/index.html").is_file():
        raise ValueError("发行包缺少 zashboard")
    control = (
        f"Package: relay\nVersion: {version}\nArchitecture: amd64\n"
        "Maintainer: Relay maintainers <relay@localhost>\n"
        "Section: net\nPriority: optional\n"
        "Depends: libc6 (>= 2.39), libgcc-s1, libcap2-bin, libgtk-4-1 (>= 4.14), fonts-noto-cjk, "
        "pkexec, polkit-kde-agent-1, python3 (>= 3.11), ca-certificates, "
        "kdialog, libkf6config-bin, libglib2.0-bin, gsettings-desktop-schemas, "
        "dbus-bin, xdg-utils, systemd, util-linux\n"
        f"Installed-Size: {(sum(len(content) for _, content, _ in files) + 1023) // 1024}\n"
        "Description: Relay proxy client for Kubuntu 26.04 LTS\n"
        " Native NSH interface and Plasma tray with Mihomo and zashboard.\n"
    ).encode()
    controls = [
        ("control", control, 0o644),
        ("prerm", (package / "prerm").read_text(encoding="utf-8").encode(), 0o755),
        ("postrm", (package / "postrm").read_text(encoding="utf-8").encode(), 0o755),
    ]
    md5sums = "".join(f"{hashlib.md5(content).hexdigest()}  {name}\n" for name, content, _ in files)
    controls.append(("md5sums", md5sums.encode(), 0o644))
    output = root / "build" / f"Relay-{version}-kubuntu-26.04-amd64.deb"
    with output.open("wb") as archive:
        archive.write(b"!<arch>\n")
        for name, content in [
            ("debian-binary", b"2.0\n"),
            ("control.tar.gz", tar_archive(controls)),
            ("data.tar.gz", tar_archive(files)),
        ]:
            header = f"{name + '/':<16}{0:<12}{0:<6}{0:<6}{'100644':<8}{len(content):<10}`\n"
            archive.write(header.encode("ascii"))
            archive.write(content)
            if len(content) % 2:
                archive.write(b"\n")
    digest = hashlib.sha256(output.read_bytes()).hexdigest()
    output.with_suffix(".deb.sha256").write_text(f"{digest}  {output.name}\n", encoding="ascii")
    print(output)
    print(f"SHA-256: {digest}")


if __name__ == "__main__":
    main()
