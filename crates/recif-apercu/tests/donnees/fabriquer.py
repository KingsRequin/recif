"""Fabrique les deux petites polices des essais, tirées de KingsRequin (OFL), dans ce dossier.

    uv run --no-project --with fonttools==4.68.0 python -I -X utf8 crates/recif-apercu/tests/donnees/fabriquer.py

- `cff.otf` : quelques lettres en contours CFF (cubiques), l'OpenType de PostScript.
- `symboles.ttf` : les mêmes dessins sans aucune lettre dans leur table des caractères, qui est
  celle des polices de symboles de Windows (plateforme 3, encodage 0, U+F0xx), comme Wingdings.

Déterministe : le relancer ne change aucun octet.
"""
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._c_m_a_p import CmapSubtable

ICI = Path(__file__).resolve().parent
SOURCE = ICI.parents[3] / "app/polices/KingsRequin-Bold.ttf"
LETTRES = "Portezcviuxwhskyajgblndqfm"


def fabriquer(nom: str, famille: str, cff: bool) -> None:
    source = TTFont(SOURCE, recalcTimestamp=False)
    glyphes = source.getGlyphSet()
    noms = [source.getBestCmap()[ord(c)] for c in dict.fromkeys(LETTRES)]
    ordre = [".notdef", *noms]
    police = FontBuilder(source["head"].unitsPerEm, isTTF=not cff)
    police.setupGlyphOrder(ordre)
    dessins = {}
    for g in ordre:
        if cff:
            plume = T2CharStringPen(glyphes[g].width, glyphes)
            glyphes[g].draw(plume)
            dessins[g] = plume.getCharString()
        else:
            plume = TTGlyphPen(glyphes)
            glyphes[g].draw(plume)
            dessins[g] = plume.glyph()
    if cff:
        police.setupCharacterMap({ord(c): n for c, n in zip(dict.fromkeys(LETTRES), noms)})
        police.setupCFF(famille, {"FullName": famille}, dessins, {})
    else:
        police.setupCharacterMap({})
        police.setupGlyf(dessins)
    police.setupHorizontalMetrics({g: (round(glyphes[g].width), 0) for g in ordre})
    police.setupHorizontalHeader(ascent=source["hhea"].ascent, descent=source["hhea"].descent)
    police.setupNameTable({"familyName": famille, "styleName": "Regular"})
    police.setupOS2(sTypoAscender=source["hhea"].ascent, sTypoDescender=source["hhea"].descent)
    police.setupPost()
    if not cff:
        table = CmapSubtable.newSubtable(4)
        table.platformID, table.platEncID, table.language = 3, 0, 0
        table.cmap = {0xF021 + i: n for i, n in enumerate(noms)}
        police.font["cmap"].tables = [table]
    police.font.recalcTimestamp = False
    police.font["head"].created = police.font["head"].modified = 0
    police.save(ICI / nom)


fabriquer("cff.otf", "Essai CFF", cff=True)
fabriquer("symboles.ttf", "Essai Symboles", cff=False)
