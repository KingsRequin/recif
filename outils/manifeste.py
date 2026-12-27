"""Comprime les fichiers d'une version de Récif et écrit `recif.json`, qui les décrit : ce que lit la mise à jour automatique
(crates/recif-pose/src/manifeste.rs). Rien n'est signé ici.

    python -I manifeste.py <dossier> <version> <fichier>...

Écrit dans <dossier> un `<nom>.xz` par fichier, et `recif.json`. Appelé par scripts/empaqueter.ps1 ; outils/essai-maj/signer.py
s'en sert pour ses fausses Releases.
"""

import hashlib
import json
import lzma
import pathlib
import sys


def comprimer(octets):
    """Le filtre x86 fait gagner 6 % sur un programme. Récif refuse un dictionnaire de plus de 16 Mio (source.rs)."""
    lzma2 = {"id": lzma.FILTER_LZMA2, "preset": 9 | lzma.PRESET_EXTREME, "dict_size": 8 << 20}
    return lzma.compress(octets, lzma.FORMAT_XZ, filters=[{"id": lzma.FILTER_X86}, lzma2])


def mesurer(octets):
    return {"taille": len(octets), "sha256": hashlib.sha256(octets).hexdigest()}


def ecrire(dossier, version, fichiers):
    """Rend les octets de `recif.json`."""
    decrits = []
    for fichier in fichiers:
        octets = fichier.read_bytes()
        comprime = comprimer(octets)
        (dossier / (fichier.name + ".xz")).write_bytes(comprime)
        decrits.append({"nom": fichier.name, **mesurer(octets), "comprime": mesurer(comprime)})
    octets = json.dumps({"version": version, "fichiers": decrits}).encode()
    (dossier / "recif.json").write_bytes(octets)
    return octets


if __name__ == "__main__":
    ecrire(pathlib.Path(sys.argv[1]), sys.argv[2], [pathlib.Path(nom) for nom in sys.argv[3:]])
