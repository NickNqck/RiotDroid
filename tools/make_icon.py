"""Dessine l'icône originale de RiotDroid (assets/riotdroid.ico). À lancer une fois :
python3 tools/make_icon.py  (nécessite Pillow)."""
from pathlib import Path
from PIL import Image, ImageDraw

S = 1024


def gradient(size):
    img = Image.new("RGB", (size, size))
    px = img.load()
    top, bottom = (14, 26, 74), (0, 200, 190)
    for y in range(size):
        for x in range(size):
            t = (x + y) / (2 * (size - 1))
            px[x, y] = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
    return img


def draw():
    bg = gradient(S).convert("RGBA")
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, S - 1, S - 1), radius=200, fill=255)
    base = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    base.paste(bg, (0, 0), mask)
    d = ImageDraw.Draw(base)
    # Téléphone arrondi blanc
    d.rounded_rectangle((300, 130, 724, 894), radius=90, fill=(255, 255, 255, 255))
    d.rounded_rectangle((336, 200, 688, 824), radius=48, fill=(18, 36, 92, 255))
    d.rounded_rectangle((452, 152, 572, 172), radius=10, fill=(190, 200, 220, 255))
    # Éclair stylisé
    bolt = [(580, 230), (390, 540), (500, 540), (440, 790), (640, 460), (530, 460)]
    d.polygon(bolt, fill=(255, 214, 64, 255))
    return base


def main():
    out = Path(__file__).resolve().parent.parent / "assets" / "riotdroid.ico"
    out.parent.mkdir(exist_ok=True)
    img = draw()
    img.save(out, format="ICO", sizes=[(16, 16), (32, 32), (48, 48), (256, 256)])
    print(out)


if __name__ == "__main__":
    main()
