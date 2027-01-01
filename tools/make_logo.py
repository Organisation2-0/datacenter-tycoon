"""Erzeugt das DcT-Logo (PNG, ICO, Roh-RGBA) ohne Schriftarten: Die Buchstaben sind aus
Rechtecken, Halbkreisen und Ringen gezeichnet. Aufruf: python tools/make_logo.py"""
from PIL import Image, ImageDraw, ImageFilter
import os

S = 4  # Supersampling
N = 1024 * S


def p(v):
    return v * S


def box(x0, y0, x1, y1):
    return [p(x0), p(y0), p(x1), p(y1)]


def letters_mask(kind):
    """Maske fuer 'D'+'T' (kind='dt') oder 'c' (kind='c')."""
    m = Image.new("L", (N, N), 0)
    d = ImageDraw.Draw(m)
    if kind == "dt":
        # D: Schaft + Halbkreis, innen ausgespart
        d.rectangle(box(111, 330, 181, 670), fill=255)
        d.pieslice(box(181 - 170, 330, 181 + 170, 670), -90, 90, fill=255)
        d.pieslice(box(181 - 100, 400, 181 + 100, 600), -90, 90, fill=0)
        # Schaft nach dem Aushoehlen wiederherstellen
        d.rectangle(box(111, 330, 181, 670), fill=255)
        # T: Balken + Schaft
        d.rectangle(box(673, 330, 913, 400), fill=255)
        d.rectangle(box(758, 330, 828, 670), fill=255)
    else:
        cx, cy, r, w = 512, 535, 135, 70
        d.ellipse(box(cx - r, cy - r, cx + r, cy + r), fill=255)
        d.ellipse(box(cx - r + w, cy - r + w, cx + r - w, cy + r - w), fill=0)
        d.pieslice(box(cx - r - 10, cy - r - 10, cx + r + 10, cy + r + 10), -38, 38, fill=0)
    return m


def background():
    img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    # Farbverlauf
    grad = Image.new("RGBA", (N, N))
    top, bottom = (18, 32, 58), (6, 10, 20)
    px = grad.load()
    for y in range(N):
        t = y / (N - 1)
        col = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,)
        for x in range(N):
            px[x, y] = col
    mask = Image.new("L", (N, N), 0)
    ImageDraw.Draw(mask).rounded_rectangle(box(0, 0, 1024, 1024), radius=p(230), fill=255)
    img.paste(grad, (0, 0), mask)
    layer = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    # Rahmen
    d.rounded_rectangle(box(16, 16, 1008, 1008), radius=p(214), outline=(53, 196, 255, 150), width=p(8))
    # Rack-Linien mit LEDs
    leds = [(74, 222, 128, 230), (53, 196, 255, 230), (255, 166, 64, 230)]
    for i, y in enumerate((752, 786, 820)):
        d.rounded_rectangle(box(140, y - 5, 884, y + 5), radius=p(5), fill=(255, 255, 255, 22))
        d.ellipse(box(846, y - 8, 862, y + 8), fill=leds[i])
    img = Image.alpha_composite(img, layer)
    return img, mask


def main():
    img, clip = background()
    glow = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    cyan = Image.new("RGBA", (N, N), (53, 196, 255, 255))
    white = Image.new("RGBA", (N, N), (242, 247, 255, 255))
    c_mask = letters_mask("c")
    dt_mask = letters_mask("dt")
    # weicher Schein hinter den Buchstaben
    halo = Image.new("L", (N, N), 0)
    halo.paste(c_mask, (0, 0))
    halo = halo.filter(ImageFilter.GaussianBlur(p(26)))
    glow.paste(Image.new("RGBA", (N, N), (53, 196, 255, 120)), (0, 0), halo)
    img = Image.alpha_composite(img, glow)
    img.paste(white, (0, 0), dt_mask)
    img.paste(cyan, (0, 0), c_mask)
    # Ecken nochmals beschneiden (Schein darf nicht ueber den Rand)
    final = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    final.paste(img, (0, 0), clip)
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "branding")
    os.makedirs(out, exist_ok=True)
    big = final.resize((1024, 1024), Image.LANCZOS)
    big.save(os.path.join(out, "dct-logo-1024.png"))
    big.resize((512, 512), Image.LANCZOS).save(os.path.join(out, "dct-logo-512.png"))
    big.save(os.path.join(out, "dct.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    with open(os.path.join(out, "dct-logo-256.rgba"), "wb") as f:
        f.write(big.resize((256, 256), Image.LANCZOS).tobytes())
    print("Logo geschrieben nach", os.path.abspath(out))


if __name__ == "__main__":
    main()
