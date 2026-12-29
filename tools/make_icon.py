"""Build the Quill Notes icon from the supplied quill artwork.

The green "S" is removed and replaced with a small blue, spiral-bound notepad.
Outputs:
  assets/quill-notes.png      256x256 RGBA
  assets/quill-notes.ico      multi-size Windows icon
  assets/icon_256.rgba        raw RGBA, embedded in the executable as the window icon
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "assets" / "quill-notes-source.png"
ASSETS = ROOT / "assets"
SIZE = 256
SS = 4  # supersampling factor


def remove_green_s(im: Image.Image) -> Image.Image:
    """Erase the green S and its antialiased fringe, leaving the black tile."""
    px = im.load()
    w, h = im.size
    mask = Image.new("L", (w, h), 0)
    mp = mask.load()
    for y in range(135, h):
        for x in range(150, 240):
            r, g, b, a = px[x, y]
            if a > 8 and g > r + 8 and g > b + 5:
                mp[x, y] = 255
    mask = mask.filter(ImageFilter.MaxFilter(5))
    # The mask is drawn on a supersampled canvas so its edge is smooth.
    mask = mask.resize((w * SS, h * SS), Image.Resampling.LANCZOS)
    black = Image.new("RGBA", (w * SS, h * SS), (0, 0, 0, 255))
    big = im.resize((w * SS, h * SS), Image.Resampling.LANCZOS)
    big.paste(black, (0, 0), mask)
    return big


def rr(draw: ImageDraw.ImageDraw, box, radius, **kw):
    s = SS
    draw.rounded_rectangle([v * s for v in box], radius=radius * s, **kw)


def draw_notepad(draw: ImageDraw.ImageDraw):
    s = SS

    def box(x0, y0, x1, y1):
        return [x0 * s, y0 * s, x1 * s, y1 * s]

    # Back cover: deep blue, slightly larger than the page.
    rr(draw, (150, 157, 230, 237), 7, fill=(13, 89, 122, 255))
    rr(draw, (151, 160, 229, 236), 6, fill=(24, 132, 176, 255))

    # White sheet of paper.
    rr(draw, (158, 166, 228, 233), 4, fill=(247, 251, 253, 255), outline=(200, 222, 233, 255), width=2 * s)

    # Blue ruled lines.
    for y in range(181, 228, 9):
        draw.rounded_rectangle(box(165, y, 221, y + 2.2), radius=1.1 * s, fill=(93, 160, 199, 255))
    # Short last line, like a page that has been written on.
    draw.rounded_rectangle(box(165, 226, 200, 228.2), radius=1.1 * s, fill=(93, 160, 199, 255))

    # Blue binding strip at the top of the pad.
    rr(draw, (148, 147, 231, 172), 8, fill=(39, 169, 220, 255))
    rr(draw, (148, 147, 231, 164), 8, fill=(78, 195, 235, 255))
    draw.rectangle(box(148, 160, 231, 172), fill=(39, 169, 220, 255))

    # Four white wire rings, each with a dark hole.
    for cx in (165, 186, 207, 224):
        draw.rounded_rectangle(box(cx - 3.2, 143, cx + 3.2, 163), radius=3.2 * s, fill=(245, 251, 254, 255))
        draw.ellipse(box(cx - 2.2, 153, cx + 2.2, 158.5), fill=(18, 89, 122, 255))

    # A soft highlight along the left edge of the pad.
    draw.rounded_rectangle(box(150.5, 166, 152.5, 231), radius=1 * s, fill=(80, 178, 214, 255))


def main():
    ASSETS.mkdir(exist_ok=True)
    src = Image.open(SRC).convert("RGBA")
    if src.size != (SIZE, SIZE):
        src = src.resize((SIZE, SIZE), Image.Resampling.LANCZOS)

    base = remove_green_s(src)

    # Draw at 4x, then downsample for clean edges.
    overlay = Image.new("RGBA", base.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)
    draw_notepad(draw)
    base = Image.alpha_composite(base, overlay)
    icon = base.resize((SIZE, SIZE), Image.Resampling.LANCZOS)

    # Force fully transparent pixels to transparent black, keep the rest intact.
    icon.save(ASSETS / "quill-notes.png")
    (ASSETS / "icon_256.rgba").write_bytes(icon.tobytes())

    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    frames = [icon.resize((n, n), Image.Resampling.LANCZOS) for n in sizes]
    frames[-1].save(ASSETS / "quill-notes.ico", format="ICO", sizes=[(n, n) for n in sizes], append_images=frames[:-1])

    # Preview sheet for quick visual checks.
    sheet = Image.new("RGBA", (256 + 32 * 4 + 60, 280), (238, 240, 243, 255))
    sheet.alpha_composite(icon, (10, 12))
    x = 280
    for n in (64, 48, 32, 20, 16):
        small = icon.resize((n, n), Image.Resampling.LANCZOS)
        sheet.alpha_composite(small, (x, 20))
        x += n + 6
    sheet.save(ROOT / "tools" / "icon_preview.png")


if __name__ == "__main__":
    main()
