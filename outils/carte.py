"""La taille de recif.exe, paquet par paquet, lue dans la carte de l'éditeur de liens.

    .\\scripts\\compiler.ps1 -Carte
    python -I -X utf8 outils/carte.py target/publie/recif.map [autre.map] [--tout]

La taille d'un symbole est l'écart jusqu'au suivant ; il compte pour le paquet dont l'objet le porte. Sans LTO, le code
générique compte donc pour le paquet qui s'en sert, pas pour celui qui l'écrit. Les données comprennent les tables de
déroulage (.xdata) ; .pdata, sans symboles, reste à part. Avec une seconde carte, l'écart avec elle.
Seuls les 40 plus gros paquets se montrent, sauf avec --tout.
"""

import re
import sys
from collections import defaultdict

sys.stdout.reconfigure(encoding="utf-8")  # pyright: ignore[reportAttributeAccessIssue]

SYMBOLE = re.compile(r"^ ([0-9a-f]{4}):([0-9a-f]{8,}) +(\S+) +[0-9a-f]{16} (?:[fi ]+ )?(.*)$", re.I)
SECTION = re.compile(r"^ ([0-9a-f]{4}):([0-9a-f]{8,}) ([0-9a-f]{8,})H (\S+) +(CODE|DATA)$", re.I)
# Ce que Visual C++ et Windows mettent eux-mêmes dans l'exe.
SYSTEME = {"libcmt", "libvcruntime", "libucrt", "libcpmt", "msvcrt", "msvcprt", "vcruntime", "ucrt", "oldnames"}


def paquet(objet: str) -> str:
    """Le paquet d'un objet : « libslint-0123abcd.rlib:slint-….o » donne « slint »."""
    objet = objet.strip()
    if not objet or objet.startswith("<"):
        return "(éditeur de liens)"
    archive, _, dedans = objet.rpartition(":")
    nom = (archive or dedans).lower()
    nom = re.split(r"[\\/]", nom)[-1]
    if nom.removesuffix(".lib") in SYSTEME:
        return "(Visual C++)"
    if re.fullmatch(r"windows[._]\d.*", nom) or (nom.endswith((".dll", ".lib")) and not nom.startswith("lib")):
        return "(imports de Windows)"
    nom = re.sub(r"\.(rlib|lib|o|obj)$", "", nom)
    nom = re.sub(r"[-.][0-9a-f]{16}.*$", "", nom)
    return nom.removeprefix("lib") if archive else nom.split(".")[0]


def lire(chemin: str) -> tuple[dict, dict]:
    """Pour chaque paquet, ses octets de code et de données ; et la taille de chaque section."""
    symboles, fins, genres, sections = defaultdict(list), defaultdict(int), {}, defaultdict(int)
    with open(chemin, encoding="utf-8", errors="replace") as carte:
        for ligne in carte:
            if m := SECTION.match(ligne):
                rang, debut, taille = int(m[1], 16), int(m[2], 16), int(m[3], 16)
                fins[rang] = max(fins[rang], debut + taille)
                genres[rang] = m[5].upper()
                sections[m[4].split("$")[0]] += taille
            elif m := SYMBOLE.match(ligne):
                symboles[int(m[1], 16)].append((int(m[2], 16), paquet(m[4])))
    octets = defaultdict(lambda: [0, 0])
    for rang, liste in symboles.items():
        # Les tables d'imports se disent à des places hors de toute section.
        liste = [s for s in liste if s[0] < fins[rang]]
        if not liste:
            continue
        # Au même endroit (fonctions identiques, réunies), le premier nommé compte seul.
        liste.sort(key=lambda s: s[0])
        suivants = [s[0] for s in liste[1:]] + [fins[rang]]
        for (debut, nom), suivant in zip(liste, suivants):
            octets[nom][genres[rang] != "CODE"] += max(0, suivant - debut)
        octets["(sans nom)"][genres[rang] != "CODE"] += liste[0][0]
    return octets, sections


def montrer(chemins: list[str], tout: bool) -> None:
    octets, sections = lire(chemins[0])
    avant = lire(chemins[1])[0] if len(chemins) > 1 else None
    print("Sections :", ", ".join(f"{nom} {taille:,}".replace(",", " ") for nom, taille in sorted(sections.items(), key=lambda s: -s[1])[:12]))
    print(f"{'Paquet':32}{'Code':>12}{'Données':>12}{'Total':>12}" + (f"{'Écart':>12}" if avant else ""))
    noms = set(octets) | set(avant or ())
    ordre = sorted(noms, key=lambda n: -max(sum(octets[n]), sum(avant[n]) if avant else 0))
    for nom in ordre if tout else ordre[:40]:
        ligne = f"{nom:32}{octets[nom][0]:12}{octets[nom][1]:12}{sum(octets[nom]):12}"
        print(ligne + (f"{sum(octets[nom]) - sum(avant[nom]):+12}" if avant else ""))
    total = sum(map(sum, octets.values()))
    print(f"{'Total, ' + str(len(noms)) + ' paquets':56}{total:12}" + (f"{total - sum(map(sum, avant.values())):+12}" if avant else ""))


if __name__ == "__main__":
    cartes = [a for a in sys.argv[1:] if not a.startswith("--")]
    if not 1 <= len(cartes) <= 2:
        sys.exit(__doc__)
    montrer(cartes, "--tout" in sys.argv)
