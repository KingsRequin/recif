"""Vérifie les pages chiffrées des essais, ou les refait avec --refaire."""

import argparse
from pathlib import Path

from pypdf import PdfReader, PdfWriter
from pypdf.constants import UserAccessPermissions

ICI = Path(__file__).resolve().parent
BILAN = ICI.parents[3] / "outils/rendus/medias/bilan.pdf"
CAS = [
    ("protege.pdf", "AES-128", 4, "lecture"),
    ("protege-r6.pdf", "AES-256", 6, "lecture"),
    ("verrouille.pdf", "AES-128", 4, ""),
]


def verifier(chemin, revision, lecture):
    source = PdfReader(BILAN)
    essai = PdfReader(chemin, password=lecture)
    if not essai.is_encrypted or essai.trailer["/Encrypt"]["/R"] != revision:
        raise ValueError(f"{chemin.name} : protection inattendue")
    if essai.metadata != source.metadata or len(essai.pages) != len(source.pages):
        raise ValueError(f"{chemin.name} : fiche ou nombre de pages différents")
    for page, modele in zip(essai.pages, source.pages, strict=True):
        if page.get_contents().get_data() != modele.get_contents().get_data():
            raise ValueError(f"{chemin.name} : contenu différent")


if __name__ == "__main__":
    options = argparse.ArgumentParser(description=__doc__)
    options.add_argument("--refaire", action="store_true")
    refaire = options.parse_args().refaire
    for nom, methode, revision, mot in CAS:
        fichier = ICI / nom
        if refaire:
            sortie = PdfWriter(clone_from=BILAN)
            droits = UserAccessPermissions.all()
            if not mot:
                droits &= ~UserAccessPermissions.EXTRACT
            sortie.encrypt(mot, "proprietaire", permissions_flag=droits, algorithm=methode)
            sortie.write(fichier)
        verifier(fichier, revision, mot)
        print(f"{nom} vérifié")
