"""Regenerate the desktop raster resources from the supplied Relay SVGs.

Requires Python with Pillow plus Inkscape and llvm-rc on PATH.
Pass --rc to point at an alternate LLVM Resource Compiler.
"""

import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from PIL import Image


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rc", default="llvm-rc")
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    base = root / "assets/icons"
    (root / "ui/assets/relay-app.svg").write_bytes((base / "relay-app.svg").read_bytes())
    with TemporaryDirectory() as temp:
        preview = Path(temp) / "preview.png"

        def render(name, size):
            subprocess.run(
                [
                    "inkscape",
                    str(base / name),
                    f"--export-filename={preview}",
                    f"--export-width={size}",
                    f"--export-height={size}",
                ],
                check=True,
            )
            with Image.open(preview) as image:
                return image.convert("RGBA")

        app = render("relay-app.svg", 512)
        app.save(
            base / "relay.ico",
            sizes=[(size, size) for size in (16, 24, 32, 48, 64, 128, 256)],
        )
        for state in ("connected", "connecting", "disconnected", "error"):
            image = render(f"tray-{state}-color.svg", 32)
            rgba = image.tobytes()
            argb = bytes(
                component
                for red, green, blue, alpha in zip(
                    rgba[0::4], rgba[1::4], rgba[2::4], rgba[3::4]
                )
                for component in (alpha, red, green, blue)
            )
            (base / f"tray-{state}.argb").write_bytes(argb)
    subprocess.run([args.rc, "/FO", "relay.res", "relay.rc"], cwd=base, check=True)


if __name__ == "__main__":
    main()
