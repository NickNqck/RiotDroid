"""Dessine l'icône originale de RiotDroid (assets/riotdroid.ico). À lancer une fois :
python3 tools/make_icon.py  (nécessite Pillow).

Un téléphone et un coin de QR code, sur une grille de 16 : chaque taille est
dessinée pour elle-même, donc les bords tombent juste sur les pixels."""
from io import BytesIO
from pathlib import Path
import struct

from PIL import Image, ImageDraw

SIZES = (16, 32, 48, 256)
SMOOTH = 8
TILE, PHONE, GREEN = "#141415", "#ededed", "#00a344"


def draw(size):
    cell = size * SMOOTH / 16
    image = Image.new("RGBA", (size * SMOOTH, size * SMOOTH), (0, 0, 0, 0))
    pen = ImageDraw.Draw(image)

    def box(half_w, half_h, radius, color):
        pen.rounded_rectangle(
            (
                (8 - half_w) * cell,
                (8 - half_h) * cell,
                (8 + half_w) * cell - 1,
                (8 + half_h) * cell - 1,
            ),
            radius * cell,
            fill=color,
        )

    box(8, 8, 3.25, TILE)
    # Au plus petit, le téléphone s'arrête sur un pixel entier.
    box(4, 6 if size == 16 else 6.5, 1.5, PHONE)
    box(3, 3, 0.75, TILE)
    box(2, 2, 0.25, PHONE)
    box(1, 1, 0.25, GREEN)
    return image.resize((size, size), Image.Resampling.BOX)


def main():
    out = Path(__file__).resolve().parent.parent / "assets" / "riotdroid.ico"
    images = []
    for size in SIZES:
        data = BytesIO()
        draw(size).save(data, format="PNG")
        images.append(data.getvalue())
    # Écrit à la main : Pillow réduirait la plus grande image aux autres tailles.
    start = 6 + 16 * len(SIZES)
    table = struct.pack("<HHH", 0, 1, len(SIZES))
    for size, data in zip(SIZES, images):
        table += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), start)
        start += len(data)
    out.write_bytes(table + b"".join(images))
    print(out)


if __name__ == "__main__":
    main()
