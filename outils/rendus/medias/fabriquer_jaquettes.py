"""Fabrique les jaquettes de jeux inventés des rendus hors écran, dans `jaquettes/`.

    uv run --no-project --with pillow==13.0.0 python -I -X utf8 outils/rendus/medias/fabriquer_jaquettes.py

Déterministe, comme `fabriquer.py`. Aucun vrai jeu : les titres et les dessins sont inventés, et
sous la licence de Récif (MIT). Les lettres sont de la police KingsRequin (OFL 1.1).
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ICI = Path(__file__).resolve().parent
SORTIE = ICI / "jaquettes"
POLICE = ICI.parents[2] / "app" / "polices" / "KingsRequin-Bold.ttf"
TAILLE = (400, 600)

Couleur = tuple[int, int, int]


def degrade(taille: tuple[int, int], haut: Couleur, bas: Couleur) -> Image.Image:
    image = Image.new("RGB", taille)
    trace = ImageDraw.Draw(image)
    for y in range(taille[1]):
        t = y / (taille[1] - 1)
        trace.line([(0, y), (taille[0], y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(haut, bas)))
    return image


def titre(image: Image.Image, texte: str, y: int, couleur: Couleur) -> None:
    trace = ImageDraw.Draw(image)
    police = ImageFont.truetype(str(POLICE), 46)
    for ligne in texte.split("\n"):
        largeur = trace.textlength(ligne, font=police)
        trace.text(((image.width - largeur) / 2, y), ligne, font=police, fill=couleur)
        y += 52


def montagnes(t: ImageDraw.ImageDraw, l: int, h: int) -> None:
    t.ellipse((250, 120, 340, 210), fill=(255, 236, 190))
    t.polygon([(0, 420), (120, 230), (230, 390), (310, 280), (l, 430), (l, h), (0, h)], fill=(60, 74, 120))
    t.polygon([(0, 500), (150, 380), (280, 480), (l, 400), (l, h), (0, h)], fill=(24, 30, 58))


def phare(t: ImageDraw.ImageDraw, l: int, h: int) -> None:
    t.polygon([(200, 190), (0, 110), (0, 270)], fill=(250, 214, 120))
    t.polygon([(170, 220), (230, 220), (250, 480), (150, 480)], fill=(236, 232, 224))
    t.rectangle((163, 300, 237, 340), fill=(196, 60, 52))
    t.rectangle((174, 170, 226, 220), fill=(255, 240, 180))
    t.rectangle((0, 480, l, h), fill=(16, 38, 60))


def anneaux(t: ImageDraw.ImageDraw, l: int, h: int) -> None:
    for i, couleur in enumerate([(255, 110, 90), (250, 170, 80), (240, 220, 130), (120, 210, 190)]):
        r = 170 - i * 38
        t.ellipse((l / 2 - r, 330 - r, l / 2 + r, 330 + r), outline=couleur, width=16)


def ville(t: ImageDraw.ImageDraw, l: int, h: int) -> None:
    for i, haut in enumerate([330, 250, 390, 210, 300, 360, 270, 400]):
        x = i * 50
        t.rectangle((x, haut, x + 46, h), fill=(20, 16, 40))
        for y in range(haut + 16, h - 20, 34):
            allumee = (i * 7 + y // 34) % 3
            t.rectangle((x + 10, y, x + 18, y + 12), fill=(255, 92, 170) if allumee == 0 else (60, 44, 96))
            t.rectangle((x + 28, y, x + 36, y + 12), fill=(90, 230, 240) if allumee == 1 else (60, 44, 96))


def losanges(t: ImageDraw.ImageDraw, l: int, h: int) -> None:
    for i in range(6):
        d = 180 - i * 28
        teinte = 60 + i * 30
        t.polygon([(l / 2, 320 - d), (l / 2 + d * 0.7, 320), (l / 2, 320 + d), (l / 2 - d * 0.7, 320)],
                  fill=(teinte, 40 + i * 10, 200 - i * 12))


def foret(t: ImageDraw.ImageDraw, l: int, h: int) -> None:
    for rang, (base, couleur) in enumerate([(470, (52, 110, 88)), (540, (28, 72, 60)), (620, (12, 40, 36))]):
        for i in range(-1, 6):
            x = i * 90 + rang * 34
            t.polygon([(x, base), (x + 50, base - 230 + rang * 20), (x + 100, base)], fill=couleur)


def vagues(t: ImageDraw.ImageDraw, l: int, h: int) -> None:
    for i in range(5):
        y = 300 + i * 62
        for x in range(-60, l, 120):
            decalage = 60 if i % 2 else 0
            t.pieslice((x + decalage, y, x + decalage + 120, y + 120), 180, 360, fill=(20, 60 + i * 26, 120 + i * 24))


def damier(t: ImageDraw.ImageDraw, l: int, h: int) -> None:
    for i in range(8):
        for j in range(6):
            if (i + j) % 2:
                t.rectangle((i * 50, 280 + j * 50, i * 50 + 49, 329 + j * 50), fill=(228, 120, 60))


# Le nom du fichier, le titre dessiné, le haut et le bas du fond, le motif, la place et la couleur du titre.
JAQUETTES = [
    ("cimes", "LES CIMES", (250, 160, 120), (90, 70, 130), montagnes, 40, (40, 24, 50)),
    ("phare", "LE PHARE", (30, 52, 84), (70, 110, 140), phare, 30, (250, 240, 214)),
    ("orbite", "ORBITE", (22, 20, 44), (44, 30, 70), anneaux, 40, (250, 240, 230)),
    ("neon", "RUE NÉON", (70, 24, 90), (200, 60, 120), ville, 50, (255, 236, 250)),
    ("prisme", "ÉCLATS", (14, 14, 30), (40, 20, 70), losanges, 40, (220, 210, 255)),
    ("sylve", "SYLVE", (190, 220, 190), (90, 160, 130), foret, 60, (20, 56, 48)),
    ("maree", "MARÉE\nHAUTE", (240, 226, 196), (150, 200, 210), vagues, 60, (20, 60, 90)),
    ("damier", "ROI DE\nPIQUE", (60, 30, 26), (110, 50, 36), damier, 60, (250, 220, 180)),
]


def main() -> None:
    SORTIE.mkdir(exist_ok=True)
    for nom, texte, haut, bas, motif, y, couleur in JAQUETTES:
        image = degrade(TAILLE, haut, bas)
        motif(ImageDraw.Draw(image), *TAILLE)
        titre(image, texte, y, couleur)
        image.save(SORTIE / f"{nom}.png", optimize=True)
    # Couchée, comme l'image de la boutique d'un magasin : elle tient dans le cadre, entière.
    image = degrade((460, 215), (40, 60, 40), (120, 140, 70))
    titre(image, "GRANDE PLAINE", 80, (250, 246, 220))
    image.save(SORTIE / "plaine.png", optimize=True)


if __name__ == "__main__":
    main()
