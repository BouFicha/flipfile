"""Rebuild assets/flipfile.ico (and assets/logo.png) from the SVGs.

    python scripts/make_icon.py

Renders with headless Edge (ships with Windows), downsizes with Pillow.
16-24 px use logo-small.svg (no arrows), bigger sizes use logo.svg.
"""
import pathlib
import subprocess
import sys
import tempfile

from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
EDGE = pathlib.Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
RENDER = 1024
SMALL = (16, 20, 24)
LARGE = (32, 40, 48, 64, 128, 256)


def render(svg: pathlib.Path, tmp: pathlib.Path) -> Image.Image:
    html = tmp / f"{svg.stem}.html"
    html.write_text(
        f'<html><body style="margin:0;background:transparent">'
        f'<img src="{svg.as_uri()}" width="{RENDER}" height="{RENDER}" style="display:block">'
        f"</body></html>",
        encoding="utf-8",
    )
    png = tmp / f"{svg.stem}.png"
    subprocess.run(
        [str(EDGE), "--headless", "--disable-gpu", "--hide-scrollbars",
         "--default-background-color=00000000", f"--window-size={RENDER},{RENDER}",
         f"--screenshot={png}", html.as_uri()],
        check=True, capture_output=True, timeout=60,
    )
    img = Image.open(png).convert("RGBA")
    assert img.size == (RENDER, RENDER), img.size
    assert img.getpixel((0, 0))[3] == 0, "background is not transparent"
    return img


def main() -> int:
    with tempfile.TemporaryDirectory() as t:
        tmp = pathlib.Path(t)
        full, small = render(ASSETS / "logo.svg", tmp), render(ASSETS / "logo-small.svg", tmp)
    frames = [small.resize((s, s), Image.LANCZOS) for s in SMALL]
    frames += [full.resize((s, s), Image.LANCZOS) for s in LARGE]
    frames[-1].save(
        ASSETS / "flipfile.ico",
        sizes=[f.size for f in frames],
        append_images=frames[:-1],
    )
    full.resize((512, 512), Image.LANCZOS).save(ASSETS / "logo.png")
    check = Image.open(ASSETS / "flipfile.ico")
    print("ico sizes:", sorted(check.info["sizes"]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
