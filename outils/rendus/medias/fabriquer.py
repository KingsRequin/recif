"""Fabrique les médias d'essai des rendus hors écran (R288), dans ce dossier.

    uv run --no-project --with pillow==13.0.0 python -I -X utf8 outils/rendus/medias/fabriquer.py

Le CPython d'uv, parce que le Pillow du Python du Store est hors de portée de `-I`. La vidéo et
le son passent par ffmpeg 7.1.1 (winget), seule version admise.

Le script est déterministe : aucune date, aucun hasard non semé, Pillow figé, archives datées
d'une date fixe, ffmpeg en mode « bitexact » sur un seul fil. Le relancer ne change aucun octet
(`git status` reste propre) ; les fichiers sont versionnés tels quels (`.gitattributes` : ni
fin de ligne convertie, ni rien d'autre). Le tout fait moins de 2 Mo.

Rien ici ne vient d'ailleurs : les images et les modèles sont calculés, la vidéo et le son synthétisés par ffmpeg, les
textes inventés ; les jaquettes sont de `fabriquer_jaquettes.py`, et `branche*.txt` et `signes*` sont écrits à la main.
Tout est sous la licence de Récif (MIT). Les lettres sont dessinées avec la police KingsRequin (OFL 1.1).
"""
import gzip
import io
import json
import math
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from PIL.TiffImagePlugin import IFDRational

ICI = Path(__file__).resolve().parent
POLICES = ICI.parents[2] / "app" / "polices"
FFMPEG_ADMIS = "ffmpeg version 7.1.1"
# Les options qui retirent de la vidéo et du son tout ce qui changerait d'une fois à l'autre
# (version de l'encodeur, dates, métadonnées de la source).
BITEXACT = ["-fflags", "+bitexact", "-flags:v", "+bitexact", "-flags:a", "+bitexact"]
DATE_ZIP = (1980, 1, 1, 0, 0, 0)
TAILLE_MAX = 2 * 1024 * 1024


def ecrire(nom: str, donnees: bytes) -> None:
    (ICI / nom).write_bytes(donnees)


def texte(nom: str, contenu: str) -> None:
    """Un fichier texte en UTF-8, fins de ligne `\\n`."""
    ecrire(nom, contenu.encode("utf-8"))


# ---------------------------------------------------------------------------- images


def degrade(taille: tuple[int, int], haut: tuple[int, int, int], bas: tuple[int, int, int]) -> Image.Image:
    """Un dégradé vertical de `haut` à `bas`."""
    largeur, hauteur = taille
    image = Image.new("RGB", taille)
    trace = ImageDraw.Draw(image)
    for y in range(hauteur):
        t = y / max(1, hauteur - 1)
        couleur = tuple(round(a + (b - a) * t) for a, b in zip(haut, bas))
        trace.line([(0, y), (largeur, y)], fill=couleur)
    return image


def photo() -> None:
    """Un coucher de soleil sur la mer, 1200 × 800, avec les données EXIF d'un appareil."""
    image = degrade((1200, 520), (54, 42, 110), (250, 150, 70))
    mer = degrade((1200, 280), (40, 70, 120), (12, 24, 48))
    toile = Image.new("RGB", (1200, 800))
    toile.paste(image, (0, 0))
    trace = ImageDraw.Draw(toile)
    trace.ellipse((520, 380, 680, 540), fill=(255, 214, 120))
    # La mer, posée après le soleil : il se couche derrière l'horizon.
    toile.paste(mer, (0, 520))
    for i in range(14):
        y = 540 + i * 18
        demi = 90 - i * 5
        trace.line([(600 - demi, y), (600 + demi, y)], fill=(250, 190, 110), width=3)
    trace.polygon([(0, 520), (180, 430), (330, 490), (470, 440), (560, 520)], fill=(30, 22, 50))
    trace.polygon([(760, 520), (900, 450), (1040, 480), (1200, 410), (1200, 520)], fill=(26, 20, 44))
    exif = Image.Exif()
    exif[0x010F] = "Canon"
    exif[0x0110] = "Canon EOS R6"
    exif[0x0132] = "2026:07:14 18:32:05"
    reglages = exif.get_ifd(0x8769)
    reglages[0x9003] = "2026:07:14 18:32:05"
    reglages[0x829A] = IFDRational(1, 250)
    reglages[0x829D] = IFDRational(28, 10)
    reglages[0x8827] = 100
    reglages[0x920A] = IFDRational(35, 1)
    sortie = io.BytesIO()
    toile.save(sortie, "JPEG", quality=85, subsampling=2, exif=exif.tobytes())
    ecrire("photo.jpg", sortie.getvalue())


def portrait() -> None:
    """1200 × 800 stockée, orientation EXIF 6 (à tourner d'un quart de tour à droite) : quatre
    quarts rouge, vert, bleu et blanc dans le repère stocké, pour voir la rotation."""
    image = Image.new("RGB", (1200, 800))
    trace = ImageDraw.Draw(image)
    trace.rectangle((0, 0, 599, 399), fill=(220, 40, 40))
    trace.rectangle((600, 0, 1199, 399), fill=(40, 180, 70))
    trace.rectangle((0, 400, 599, 799), fill=(40, 80, 220))
    trace.rectangle((600, 400, 1199, 799), fill=(245, 245, 245))
    exif = Image.Exif()
    exif[0x0112] = 6
    sortie = io.BytesIO()
    image.save(sortie, "JPEG", quality=85, subsampling=2, exif=exif.tobytes())
    ecrire("portrait.jpg", sortie.getvalue())


def affiche() -> None:
    """Une affiche de 900 × 1200 : des formes et un titre, en PNG."""
    image = Image.new("RGB", (900, 1200), (18, 20, 28))
    trace = ImageDraw.Draw(image)
    trace.ellipse((120, 160, 780, 820), fill=(255, 92, 147))
    trace.ellipse((260, 300, 640, 680), fill=(18, 20, 28))
    trace.rectangle((80, 880, 820, 900), fill=(34, 211, 197))
    police = ImageFont.truetype(POLICES / "KingsRequin-Bold.ttf", 96)
    trace.text((450, 1000), "RÉCIF", fill=(237, 232, 90), font=police, anchor="mm")
    petite = ImageFont.truetype(POLICES / "KingsRequin-Medium.ttf", 36)
    trace.text((450, 1110), "Aperçu d'essai", fill=(200, 205, 215), font=petite, anchor="mm")
    sortie = io.BytesIO()
    image.save(sortie, "PNG", compress_level=9)
    ecrire("affiche.png", sortie.getvalue())


def fond() -> None:
    """Un fond d'écran de 1600 × 900 : un dégradé et des disques doux, en WebP."""
    image = degrade((1600, 900), (16, 40, 70), (90, 30, 80))
    trace = ImageDraw.Draw(image)
    for i, (x, y, r) in enumerate([(300, 250, 180), (1200, 600, 260), (800, 150, 90)]):
        teinte = (60 + 50 * i, 120, 200 - 40 * i)
        trace.ellipse((x - r, y - r, x + r, y + r), fill=teinte)
    sortie = io.BytesIO()
    image.save(sortie, "WEBP", quality=80, method=4)
    ecrire("fond.webp", sortie.getvalue())


def anime() -> None:
    """Un GIF de 160 × 120 : 12 images de 80 ms, une balle qui traverse."""
    palette = [16, 17, 19, 255, 176, 32, 34, 211, 197, 225, 229, 234]
    palette += [0] * (768 - len(palette))
    images = []
    for i in range(12):
        image = Image.new("P", (160, 120), 0)
        image.putpalette(palette)
        trace = ImageDraw.Draw(image)
        x = 14 + i * 12
        y = 60 - round(30 * math.sin(math.pi * i / 11))
        trace.rectangle((0, 100, 159, 104), fill=3)
        trace.ellipse((x - 12, y - 12, x + 12, y + 12), fill=1 if i % 2 == 0 else 2)
        images.append(image)
    sortie = io.BytesIO()
    images[0].save(
        sortie, "GIF", save_all=True, append_images=images[1:], duration=80, loop=0, optimize=False
    )
    ecrire("anime.gif", sortie.getvalue())


def couverture() -> bytes:
    """La pochette de 300 × 300 de `chanson.mp3`, en JPEG."""
    image = degrade((300, 300), (255, 176, 32), (183, 76, 120))
    trace = ImageDraw.Draw(image)
    trace.ellipse((60, 60, 240, 240), fill=(16, 17, 19))
    trace.ellipse((130, 130, 170, 170), fill=(255, 176, 32))
    sortie = io.BytesIO()
    image.save(sortie, "JPEG", quality=85, subsampling=2)
    return sortie.getvalue()


# ---------------------------------------------------------------------------- textes


LOGO = """<svg xmlns="http://www.w3.org/2000/svg" width="320" height="120" viewBox="0 0 320 120">
  <rect x="4" y="4" width="312" height="112" rx="16" fill="#101113" stroke="#22D3C5" stroke-width="4"/>
  <circle cx="64" cy="60" r="30" fill="#FF5C93"/>
  <text x="112" y="74" font-family="Segoe UI" font-size="40" font-weight="700" fill="#E1E5EA">Récif</text>
</svg>
"""

NOTES = """Notes de la semaine

- Rappeler le garage pour la révision de la voiture.
- Acheter du pain, des œufs et du café.
- Trier les photos des vacances d'été.
- Préparer la réunion de lundi : ordre du jour, chiffres, questions.

À ne pas oublier : arroser les plantes avant de partir.
"""

LISEZ_MOI = """# Récif

Un explorateur de fichiers **rapide**, avec un aperçu *instantané*.

## Ce qu'il sait faire

- Montrer un dossier de dix mille fichiers sans attendre.
- Voir une image, un texte ou une vidéo dans l'aperçu.
- Ouvrir Claude Code dans le dossier montré.

## Essayer

```powershell
just rendu simple
```

> Une idée, un défaut ? Tout se note dans `docs/a-corriger.md`.

Plus d'informations sur [le site de Slint](https://slint.dev).
"""

# Un bloc de chaque genre que l'aperçu sait montrer (R272).
GUIDE = """# Le guide du jardin

Un carnet pour **retrouver** *vite* ce qui a été planté, écrit par `outils/carnet.py`. Un
paragraphe assez long se replie au mot, et garde ses ~~erreurs~~ corrections.

## Au printemps

- Semer les tomates à l'abri.
  - Les repiquer en mai.
  - Une tous les soixante centimètres.
- Tailler les rosiers.

1. Bêcher.
2. Pailler.
3. Arroser.

- [x] Commander les graines
- [ ] Réparer la serre

### Combien d'eau

| Plante | Litres | Quand |
|:-------|-------:|:-----:|
| Tomate |      2 | matin |
| Rosier |     10 | soir  |

> Mieux vaut arroser **peu et souvent**.
>
> La terre reste fraîche.

```python
def arroser(plantes, litres=2):
    # Une fois par jour.
    for plante in plantes:
        print(f"{plante} : {litres} litres")
```

---

La suite est dans [les fiches](docs/fiches.md) et sur [un site](https://exemple.fr).
L'arrosage se lance avec [cet outil](outils/arroser.exe).
"""

DONNEES = {
    "nom": "Récif",
    "version": "0.3.0",
    "plans": [{"numero": n, "fait": n <= 2} for n in range(1, 12)],
    "fenetre": {"largeur": 1920, "hauteur": 1030, "apercu": True},
}

CONFIG = """# Réglages d'essai
[fenetre]
largeur = 1920
hauteur = 1030
theme = "sombre"

[apercu]
ouvert = true
place = "droite"

[[favoris]]
nom = "Bureau"
chemin = 'C:\\Users\\Essai\\Desktop'
"""


def code_rust() -> str:
    """Un fichier Rust de 80 lignes."""
    lignes = [
        "//! Un petit programme d'essai : il compte les mots d'un texte.",
        "",
        "use std::collections::BTreeMap;",
        "use std::io::{self, Read};",
        "",
        "/// Le nombre d'apparitions de chaque mot, en minuscules.",
        "fn compter(texte: &str) -> BTreeMap<String, usize> {",
        "    let mut mots = BTreeMap::new();",
        "    for mot in texte.split(|c: char| !c.is_alphanumeric()) {",
        "        if mot.is_empty() {",
        "            continue;",
        "        }",
        "        *mots.entry(mot.to_lowercase()).or_insert(0) += 1;",
        "    }",
        "    mots",
        "}",
        "",
    ]
    for i in range(1, 9):
        lignes += [
            f"/// La fonction d'essai numéro {i}.",
            f"fn essai_{i}(x: u32) -> u32 {{",
            f"    x * {i} + {i * 7}",
            "}",
            "",
        ]
    lignes += [
        "/// Lit l'entrée standard, puis écrit le compte de chaque mot.",
        "fn main() -> io::Result<()> {",
        "    let mut texte = String::new();",
        "    io::stdin().read_to_string(&mut texte)?;",
        "    for (mot, nombre) in compter(&texte) {",
        '        println!("{mot} : {nombre}");',
        "    }",
        "    // Le total des essais, pour l'exemple.",
        "    let total: u32 = (1..=8).map(essai_1).sum();",
        '    println!("total : {total}");',
        "    Ok(())",
        "}",
        "",
        "#[cfg(test)]",
        "mod tests {",
        "    use super::*;",
        "",
    ]
    lignes += [
        "    #[test]",
        "    fn compte_les_mots() {",
        '        let mots = compter("Le chat et le chien.");',
        '        assert_eq!(mots["le"], 2);',
        "    }",
        "}",
    ]
    assert len(lignes) == 80, len(lignes)
    return "\n".join(lignes) + "\n"


def raccourci_internet() -> str:
    return "[InternetShortcut]\r\nURL=https://slint.dev/\r\n"


# ---------------------------------------------------------------------------- PDF


def flux(contenu: str) -> bytes:
    corps = contenu.encode("cp1252")
    return b"<< /Length %d >>\nstream\n" % len(corps) + corps + b"\nendstream"


def pdf() -> bytes:
    """Un bilan de deux pages A4, écrit à la main (Helvetica, WinAnsi), sans date."""

    page1 = "\n".join(
        [
            "BT /F1 28 Tf 72 760 Td (Bilan de l'année 2026) Tj ET",
            "BT /F1 12 Tf 72 730 Td (Récif, explorateur de fichiers : avancement des plans.) Tj ET",
            "0.13 0.83 0.77 rg",
            "72 520 60 160 re f",
            "152 520 60 120 re f",
            "232 520 60 90 re f",
            "312 520 60 40 re f",
            "0 0 0 rg",
            "BT /F1 11 Tf 72 500 Td (Plan 1    Plan 2    Plan 3    Plan 4) Tj ET",
        ]
    )
    page2 = "\n".join(
        [
            "BT /F1 20 Tf 72 760 Td (Ce qui reste à faire) Tj ET",
            "BT /F1 12 Tf 72 730 Td (Les vues, la recherche, les pages et le réseau.) Tj ET",
            "BT /F1 12 Tf 72 712 Td (Puis le thème clair et la page des réglages.) Tj ET",
        ]
    )
    objets = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
        b"/Resources << /Font << /F1 5 0 R >> >> /Contents 6 0 R >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
        b"/Resources << /Font << /F1 5 0 R >> >> /Contents 7 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        flux(page1),
        flux(page2),
        b"<< /Title (Bilan 2026) /Producer (fabriquer.py) >>",
    ]
    return assembler_pdf(objets)


def rapport() -> bytes:
    """Un rapport de douze pages numérotées, aux formes variées : A4, paysage, ticket, carré."""
    formes = {2: (842, 595), 4: (226, 620), 7: (595, 595), 9: (842, 595)}
    objets = [b"<< /Type /Catalog /Pages 2 0 R >>", b""]
    pages = []
    for numero in range(1, 13):
        l, h = formes.get(numero, (595, 842))
        lignes = [
            "0.13 0.83 0.77 rg",
            f"0 {h - 24} {l} 24 re f",
            "0 0 0 rg",
            f"BT /F1 40 Tf 40 {h - 90} Td (Page {numero}) Tj ET",
        ]
        # Un paragraphe en filets, des longueurs qui changent d'une page à l'autre.
        lignes.append("0.55 0.58 0.62 rg")
        for i, y in enumerate(range(h - 130, 60, -22)):
            longueur = (l - 80) * (100 - (i * 7 + numero * 13) % 35) // 100
            lignes.append(f"40 {y} {longueur} 6 re f")
        objets.append(flux("\n".join(lignes)))
        pages.append(len(objets) + 1)
        objets.append(
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Contents %d 0 R "
            b"/Resources << /Font << /F1 27 0 R >> >> >>" % (l, h, len(objets))
        )
    enfants = " ".join(f"{page} 0 R" for page in pages).encode()
    objets[1] = b"<< /Type /Pages /Kids [%s] /Count %d >>" % (enfants, len(pages))
    objets.append(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>")
    titre = "/Title (Rapport d'essai) /Author (Équipe Récif)".encode("latin-1")
    objets.append(b"<< %s /Producer (fabriquer.py) >>" % titre)
    return assembler_pdf(objets)


def assembler_pdf(objets: list[bytes]) -> bytes:
    """Les objets d'un PDF, numérotés depuis 1 (le catalogue d'abord, la fiche à la fin)."""
    sortie = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    places = []
    for numero, objet in enumerate(objets, start=1):
        places.append(len(sortie))
        sortie += b"%d 0 obj\n" % numero + objet + b"\nendobj\n"
    debut_xref = len(sortie)
    sortie += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objets) + 1)
    for place in places:
        sortie += b"%010d 00000 n \n" % place
    sortie += b"trailer\n<< /Size %d /Root 1 0 R /Info %d 0 R >>\n" % (len(objets) + 1, len(objets))
    sortie += b"startxref\n%d\n%%%%EOF\n" % debut_xref
    return bytes(sortie)


# ---------------------------------------------------------------------------- archives


def zip_fixe(entrees: list[tuple[str, bytes]], compression: int) -> bytes:
    """Une archive ZIP datée du 1er janvier 1980, attributs fixes."""
    sortie = io.BytesIO()
    with zipfile.ZipFile(sortie, "w") as archive:
        for nom, donnees in entrees:
            info = zipfile.ZipInfo(nom, date_time=DATE_ZIP)
            info.compress_type = compression
            info.create_system = 0
            info.external_attr = 0o644 << 16
            archive.writestr(info, donnees)
    return sortie.getvalue()


def vacances() -> list[tuple[str, bytes]]:
    """Le contenu de `vacances.zip` : des dossiers, une famille par ligne ou presque, des tailles
    variées, un chemin long et un nom long. Des octets nuls, que la compression réduit à rien."""
    tailles = {
        "Photos/": 0,
        "Photos/plage.jpg": 2_202_010,
        "Photos/coucher de soleil.jpg": 3_145_728,
        "Photos/Montagne/": 0,
        **{f"Photos/Montagne/sommet {n}.jpg": 1_400_000 + 90_000 * n for n in range(1, 24)},
        "Vidéos/": 0,
        "Vidéos/baignade.mp4": 9_800_000,
        "Musique/": 0,
        "Musique/feu de camp.mp3": 4_300_000,
        "Documents/": 0,
        "Documents/budget.xlsx": 24_576,
        "Documents/itinéraire.pdf": 310_000,
        "Documents/Réservations/Hébergement/Confirmations reçues par courrier/chalet du lac.pdf": 88_000,
        "Liste de tout ce qu'il faut emporter pour deux semaines à la montagne en hiver.docx": 18_400,
        "site/index.html": 5_120,
        "site/carte.svg": 1_800,
        "outils/tri.py": 940,
        "installer.exe": 1_250_000,
        "liste.txt": 412,
        "sauvegarde.7z": 640_000,
    }
    return [(nom, bytes(taille)) for nom, taille in tailles.items()]


def tar_gz(entrees: list[tuple[str, bytes]]) -> bytes:
    """Une archive tar.gz datée de 1970, sans propriétaire, gzip sans nom ni date."""
    brut = io.BytesIO()
    with tarfile.open(fileobj=brut, mode="w", format=tarfile.USTAR_FORMAT) as archive:
        for nom, donnees in entrees:
            info = tarfile.TarInfo(nom)
            info.size = len(donnees)
            info.mtime = 0
            info.mode = 0o644
            info.uid = info.gid = 0
            info.uname = info.gname = ""
            archive.addfile(info, io.BytesIO(donnees))
    sortie = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=sortie, mtime=0, compresslevel=9) as gz:
        gz.write(brut.getvalue())
    return sortie.getvalue()


# ---------------------------------------------------------------------------- 3D


def tore() -> list[tuple[tuple[float, float, float], ...]]:
    """Les triangles d'un tore (rayons 30 et 10 mm), 32 × 16 segments."""
    grand, petit, n, m = 30.0, 10.0, 32, 16

    def point(i: int, j: int) -> tuple[float, float, float]:
        u, v = 2 * math.pi * i / n, 2 * math.pi * j / m
        r = grand + petit * math.cos(v)
        return (r * math.cos(u), r * math.sin(u), petit * math.sin(v))

    triangles = []
    for i in range(n):
        for j in range(m):
            a, b = point(i, j), point(i + 1, j)
            c, d = point(i + 1, j + 1), point(i, j + 1)
            triangles += [(a, b, c), (a, c, d)]
    return triangles


def normale(a, b, c) -> tuple[float, float, float]:
    u = [b[k] - a[k] for k in range(3)]
    v = [c[k] - a[k] for k in range(3)]
    n = (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])
    longueur = math.sqrt(sum(x * x for x in n)) or 1.0
    return tuple(x / longueur for x in n)


def stl() -> bytes:
    triangles = tore()
    entete = b"tore d'essai de Recif".ljust(80, b" ")
    sortie = bytearray(entete + struct.pack("<I", len(triangles)))
    for a, b, c in triangles:
        sortie += struct.pack("<12fH", *normale(a, b, c), *a, *b, *c, 0)
    return bytes(sortie)


def obj() -> str:
    """Un vase de révolution : 24 segments, 12 étages, en OBJ texte."""
    profil = [(12, 0), (16, 6), (20, 14), (21, 24), (18, 34), (13, 42), (10, 50), (9, 58), (11, 64), (14, 70), (15, 74), (14, 76)]
    segments = 24
    lignes = ["# Vase d'essai de Récif", "o vase"]
    for rayon, hauteur in profil:
        for s in range(segments):
            angle = 2 * math.pi * s / segments
            lignes.append(f"v {rayon * math.cos(angle):.4f} {hauteur:.4f} {rayon * math.sin(angle):.4f}")
    for e in range(len(profil) - 1):
        for s in range(segments):
            a = e * segments + s + 1
            b = e * segments + (s + 1) % segments + 1
            c = b + segments
            d = a + segments
            lignes.append(f"f {a} {b} {c} {d}")
    return "\n".join(lignes) + "\n"


def prisme_hexagonal() -> tuple[list[tuple[float, float, float]], list[tuple[int, int, int]]]:
    """Une pièce en prisme hexagonal (écrou sans trou) : 12 sommets, 20 triangles."""
    sommets = []
    for z in (0.0, 8.0):
        for k in range(6):
            angle = math.pi / 3 * k
            sommets.append((round(15 * math.cos(angle), 4), round(15 * math.sin(angle), 4), z))
    triangles = []
    for k in range(1, 5):
        triangles.append((0, k + 1, k))
        triangles.append((6, 6 + k, 6 + k + 1))
    for k in range(6):
        a, b = k, (k + 1) % 6
        triangles.append((a, b, b + 6))
        triangles.append((a, b + 6, a + 6))
    return sommets, triangles


def troismf() -> bytes:
    sommets, triangles = prisme_hexagonal()
    xml_sommets = "".join(f'<vertex x="{x}" y="{y}" z="{z}"/>' for x, y, z in sommets)
    xml_triangles = "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}"/>' for a, b, c in triangles)
    modele = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<model unit="millimeter" xml:lang="fr-FR" '
        'xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">'
        '<metadata name="Title">Pièce d\'essai</metadata>'
        '<resources><object id="1" type="model"><mesh>'
        f"<vertices>{xml_sommets}</vertices><triangles>{xml_triangles}</triangles>"
        '</mesh></object></resources><build><item objectid="1"/></build></model>\n'
    )
    types = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" '
        'ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="model" '
        'ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>\n'
    )
    relations = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Target="/3D/3dmodel.model" Id="rel0" '
        'Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>\n'
    )
    return zip_fixe(
        [
            ("[Content_Types].xml", types.encode()),
            ("_rels/.rels", relations.encode()),
            ("3D/3dmodel.model", modele.encode()),
        ],
        zipfile.ZIP_DEFLATED,
    )


def glb() -> bytes:
    """Une boîte de 20 × 10 × 14 en glTF binaire : 24 sommets à normales plates, 36 indices."""
    demi = (10.0, 5.0, 7.0)
    faces = [
        ((1, 0, 0), [(1, -1, -1), (1, 1, -1), (1, 1, 1), (1, -1, 1)]),
        ((-1, 0, 0), [(-1, -1, 1), (-1, 1, 1), (-1, 1, -1), (-1, -1, -1)]),
        ((0, 1, 0), [(-1, 1, -1), (-1, 1, 1), (1, 1, 1), (1, 1, -1)]),
        ((0, -1, 0), [(-1, -1, 1), (-1, -1, -1), (1, -1, -1), (1, -1, 1)]),
        ((0, 0, 1), [(-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1)]),
        ((0, 0, -1), [(1, -1, -1), (-1, -1, -1), (-1, 1, -1), (1, 1, -1)]),
    ]
    positions, normales, indices = bytearray(), bytearray(), bytearray()
    for f, (n, coins) in enumerate(faces):
        for coin in coins:
            positions += struct.pack("<3f", *(c * d for c, d in zip(coin, demi)))
            normales += struct.pack("<3f", *n)
        base = 4 * f
        for i in (0, 1, 2, 0, 2, 3):
            indices += struct.pack("<H", base + i)
    binaire = bytes(positions + normales + indices)
    binaire += b"\0" * (-len(binaire) % 4)
    gltf = {
        "asset": {"version": "2.0", "generator": "fabriquer.py de Récif"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": "boîte"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "indices": 2}]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 24, "type": "VEC3",
             "min": [-d for d in demi], "max": list(demi)},
            {"bufferView": 1, "componentType": 5126, "count": 24, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5123, "count": 36, "type": "SCALAR"},
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": len(positions), "target": 34962},
            {"buffer": 0, "byteOffset": len(positions), "byteLength": len(normales), "target": 34962},
            {"buffer": 0, "byteOffset": len(positions) + len(normales), "byteLength": len(indices),
             "target": 34963},
        ],
        "buffers": [{"byteLength": len(binaire)}],
    }
    return conteneur_glb(gltf, binaire)


def grue() -> bytes:
    """Une grue en glTF binaire, sur Y : un seul cube, que chaque nœud étire, tourne et pose à sa
    place dans son parent."""
    coins = [(x, y, z) for z in (-0.5, 0.5) for y in (-0.5, 0.5) for x in (-0.5, 0.5)]
    faces = [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)]
    positions = b"".join(struct.pack("<3f", *coin) for coin in coins)
    indices = bytes(i for a, b, c, d in faces for i in (a, b, c, a, c, d))

    def bloc(taille, place):
        return {"mesh": 0, "scale": list(taille), "translation": list(place)}

    def tour(axe, degres):
        demi = math.radians(degres) / 2
        return [*(math.sin(demi) * a for a in axe), math.cos(demi)]

    noeuds = [
        {"name": "grue", "children": [1, 2, 3]},
        bloc((16, 2, 16), (0, 1, 0)),
        bloc((3, 30, 3), (0, 17, 0)),
        # La tourelle, tournée de 22,5°, porte tout le haut.
        {"name": "tourelle", "translation": [0, 32, 0], "rotation": tour((0, 1, 0), 22.5),
         "children": [4, 5, 6, 7, 8, 12]},
        bloc((5, 4, 5), (0, 2, 0)),
        bloc((30, 2, 2), (15, 5, 0)),
        bloc((12, 2, 2), (-7, 5, 0)),
        bloc((4, 6, 5), (-12, 3, 0)),
        # Le tirant, penché, et le câble qui porte sa charge.
        {"name": "chariot", "translation": [24, 4, 0], "children": [9, 10, 11]},
        bloc((0.5, 14, 0.5), (0, -7, 0)),
        {**bloc((6, 6, 6), (0, -17, 0)), "rotation": tour((0, 1, 0), 45)},
        {**bloc((26, 0.6, 0.6), (-12, 7, 0)), "rotation": tour((0, 0, 1), -25)},
        # Le poinçon, où le tirant s'accroche.
        bloc((2, 12, 2), (0, 11, 0)),
    ]
    gltf = {
        "asset": {"version": "2.0", "generator": "fabriquer.py de Récif"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": noeuds,
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 8, "type": "VEC3",
             "min": [-0.5] * 3, "max": [0.5] * 3},
            {"bufferView": 1, "componentType": 5121, "count": 36, "type": "SCALAR"},
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": len(positions), "target": 34962},
            {"buffer": 0, "byteOffset": len(positions), "byteLength": len(indices), "target": 34963},
        ],
        "buffers": [{"byteLength": len(positions) + len(indices)}],
    }
    return conteneur_glb(gltf, positions + indices)


def conteneur_glb(gltf: dict, binaire: bytes) -> bytes:
    entete_json = json.dumps(gltf, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    entete_json += b" " * (-len(entete_json) % 4)
    total = 12 + 8 + len(entete_json) + 8 + len(binaire)
    return (
        struct.pack("<III", 0x46546C67, 2, total)
        + struct.pack("<II", len(entete_json), 0x4E4F534A)
        + entete_json
        + struct.pack("<II", len(binaire), 0x004E4942)
        + binaire
    )


# ---------------------------------------------------------------------------- vidéo et son


def ffmpeg(*arguments: str) -> None:
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", *arguments], check=True)


def verifier_ffmpeg() -> None:
    try:
        version = subprocess.run(["ffmpeg", "-version"], capture_output=True, text=True, check=True)
    except (OSError, subprocess.CalledProcessError) as e:
        sys.exit(f"ffmpeg introuvable ({e}) : winget install Gyan.FFmpeg --version 7.1.1")
    premiere = version.stdout.splitlines()[0] if version.stdout else ""
    if not premiere.startswith(FFMPEG_ADMIS):
        sys.exit(f"ffmpeg 7.1.1 attendu (les sorties en dépendent), trouvé : {premiere}")


def video() -> None:
    """2 s de mire 640 × 360 à 25 images/s, H.264, avec une piste son (AAC)."""
    ffmpeg(
        "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25:duration=2",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100:duration=2",
        "-map", "0:v", "-map", "1:a",
        "-c:v", "libx264", "-preset", "medium", "-crf", "30", "-pix_fmt", "yuv420p",
        "-threads", "1", "-c:a", "aac", "-b:a", "64k",
        *BITEXACT, "-map_metadata", "-1", "-movflags", "+faststart",
        str(ICI / "extrait.mp4"),
    )


def son() -> None:
    """4 s de quatre notes, MP3, titre « Générique », artiste « Récif », pochette 300 × 300."""
    with tempfile.TemporaryDirectory() as dossier:
        pochette = Path(dossier) / "pochette.jpg"
        pochette.write_bytes(couverture())
        notes = "if(lt(t,1),523.25,if(lt(t,2),659.25,if(lt(t,3),783.99,1046.5)))"
        # Chaque note se frappe deux fois et s'éteint, plus fort au milieu : une onde qui a du relief.
        force = "0.8*exp(-4*mod(t,0.5))*(0.4+0.6*sin(PI*t/4))"
        ffmpeg(
            "-f", "lavfi", "-i", f"aevalsrc='{force}*sin(2*PI*{notes}*t)':s=44100:d=4",
            "-i", str(pochette),
            "-map", "0:a", "-map", "1:v",
            "-c:a", "libmp3lame", "-b:a", "96k", "-c:v", "copy",
            "-disposition:v", "attached_pic",
            *BITEXACT, "-map_metadata", "-1",
            "-id3v2_version", "3",
            "-metadata", "title=Générique", "-metadata", "artist=Récif",
            "-metadata:s:v", "title=Album cover", "-metadata:s:v", "comment=Cover (front)",
            str(ICI / "chanson.mp3"),
        )


def ogg_enchaine() -> None:
    """Deux Vorbis de 0,5 s mis bout à bout, comme une radio enregistrée : le second quatre fois plus fort."""
    with tempfile.TemporaryDirectory() as dossier:
        bouts = []
        for n, force in enumerate((0.2, 0.8)):
            bout = Path(dossier) / f"{n}.ogg"
            ffmpeg(
                "-f", "lavfi", "-i", f"aevalsrc='{force}*sin(2*PI*440*t)':s=22050:d=0.5",
                "-c:a", "libvorbis", "-b:a", "32k", *BITEXACT, "-map_metadata", "-1",
                "-serial_offset", str(n + 1), str(bout),
            )
            bouts.append(bout.read_bytes())
        ecrire("enchaine.ogg", b"".join(bouts))


def videos_sans_image() -> None:
    """1 s de son (AAC) dans un MP4 sans piste vidéo, puis le même avec une pochette de 300 × 300."""
    with tempfile.TemporaryDirectory() as dossier:
        pochette = Path(dossier) / "pochette.jpg"
        pochette.write_bytes(couverture())
        la = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100:duration=1"]
        aac = ["-c:a", "aac", "-b:a", "32k", *BITEXACT, "-map_metadata", "-1"]
        ffmpeg(*la, *aac, str(ICI / "son-seul.mp4"))
        ffmpeg(
            *la, "-i", str(pochette), "-map", "0:a", "-map", "1:v", "-c:v", "copy",
            "-disposition:v", "attached_pic", *aac, str(ICI / "pochette-seule.mp4"),
        )


# ---------------------------------------------------------------------------- en tout


def main() -> None:
    verifier_ffmpeg()
    photo()
    portrait()
    affiche()
    fond()
    anime()
    texte("logo.svg", LOGO)
    texte("notes.txt", NOTES)
    texte("main.rs", code_rust())
    texte("lisez-moi.md", LISEZ_MOI)
    texte("guide.md", GUIDE)
    texte("donnees.json", json.dumps(DONNEES, ensure_ascii=False, separators=(",", ":")))
    texte("config.toml", CONFIG)
    texte("site.url", raccourci_internet())
    ecrire("bilan.pdf", pdf())
    ecrire("rapport.pdf", rapport())
    contenu = [
        ("notes.txt", NOTES.encode("utf-8")),
        ("lisez-moi.md", LISEZ_MOI.encode("utf-8")),
        ("projet/main.rs", code_rust().encode("utf-8")),
    ]
    ecrire("sauvegarde.zip", zip_fixe(contenu, zipfile.ZIP_DEFLATED))
    ecrire("sauvegarde.tar.gz", tar_gz(contenu))
    ecrire("vacances.zip", zip_fixe(vacances(), zipfile.ZIP_DEFLATED))
    ecrire("tore.stl", stl())
    texte("vase.obj", obj())
    ecrire("piece.3mf", troismf())
    ecrire("boite.glb", glb())
    ecrire("grue.glb", grue())
    video()
    son()
    ogg_enchaine()
    videos_sans_image()
    total = sum(f.stat().st_size for f in ICI.iterdir() if f.is_file())
    if total >= TAILLE_MAX:
        sys.exit(f"Les médias font {total} octets, plus de 2 Mo")
    print(f"Médias écrits dans {ICI} : {total} octets")


if __name__ == "__main__":
    main()
