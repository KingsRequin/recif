"""Prend les sources et les outils des manifestes, chacun fixé par son commit ou son SHA-256 (R3009). Employé par compiler.py.

Un manifeste a une ligne par paquet : nom, commit ou SHA-256, origine, puis, pour une source, sa licence et ce qui reste hors de
l'archive (des mesures d'essai). Rien ne s'exécute ici. Relancé, il reprend où il en était.
"""
import csv
import hashlib
import subprocess
import sys
import urllib.request
from pathlib import Path


def lire_manifeste(fichier: Path) -> list[list[str]]:
    with fichier.open(encoding="utf-8", newline="") as lu:
        titres, *lignes = csv.reader(lu, delimiter="\t")
    if titres[0] != "nom":
        sys.exit(f"{fichier.name} : la ligne des titres manque")
    return lignes


def prendre(nom: str, version: str, origine: str, _licence: str = "", hors: str = "", *, dans: Path) -> Path:
    """Le paquet, dans le dossier `dans` ; il n'est pris que s'il y manque."""
    dans.mkdir(parents=True, exist_ok=True)
    if len(version) == 40:
        return _prendre_depot(nom, version, origine, hors, dans)
    return _prendre_fichier(version, origine, dans)


def _git(*mots: str) -> None:
    subprocess.run(["git", "-c", "core.autocrlf=false", *mots], check=True)


def _prendre_depot(nom: str, commit: str, origine: str, hors: str, dans: Path) -> Path:
    fichier = dans / f"{nom}-{commit[:12]}.tar.gz"
    if fichier.exists():
        return fichier
    depot = dans / f"{nom}.git"
    if not depot.is_dir():
        _git("init", "-q", "--bare", str(depot))
    a = ["-C", str(depot)]
    # GitHub, GitLab et les autres donnent un commit précis, même quand la branche a avancé.
    _git(*a, "fetch", "-q", "--depth", "1", origine, commit)
    exclus = [f":(exclude){chemin}" for chemin in hors.split()]
    neuf = fichier.with_suffix(".neuf")
    _git(*a, "archive", "--format=tar.gz", f"--prefix={nom}/", "-o", str(neuf), commit, "--", ".", *exclus)
    neuf.replace(fichier)
    return fichier


def _prendre_fichier(empreinte: str, origine: str, dans: Path) -> Path:
    fichier = dans / origine.rsplit("/", 1)[1]
    if not fichier.exists():
        with urllib.request.urlopen(origine) as page:
            fichier.write_bytes(page.read())
    lue = hashlib.sha256(fichier.read_bytes()).hexdigest()
    if lue != empreinte:
        sys.exit(f"{fichier.name} : empreinte {lue}, et non {empreinte}")
    return fichier
