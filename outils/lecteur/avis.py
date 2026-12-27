"""Lit chaque fichier dont la DLL est faite : aucun sous GPL, et tous les avis de licence qu'il faut donner avec elle.

    python -I -X utf8 outils/lecteur/avis.py <dossier de travail>

Ces fichiers viennent des outils, pas d'une liste à nous :
- ce qui se compile : les dépendances que le compilateur écrit (ninja, et les `.d` de FFmpeg) ;
- ce qui sert à en écrire, ou part tel quel dans la DLL (réglages, police, icône) : les entrées de ninja ;
- mingw-w64 et LLVM, reçus compilés : la carte de l'éditeur de liens nomme leurs objets, dont les sources sont lues aussi.

Tout commentaire qui parle de licence doit être fait de formules connues (formules.tsv) : « citer » va dans les licences avec ses
auteurs ; « nommer » aussi, mais sans texte : le sien est là par un autre ; « connue » y a déjà le sien ; « rien » ne demande rien. Le reste arrête tout, sauf la phrase écrite dans
exceptions.tsv avec sa raison. Une ligne qui ne sert plus arrête aussi. Appelé par compiler.py.
"""
import csv
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from fnmatch import fnmatchcase
from pathlib import Path

ICI = Path(__file__).resolve().parent

# « GNU Lesser/Library General Public License », « LGPL » et `CONFIG_GPL` n'en sont pas.
GPL = re.compile(r"(?<!Lesser )(?<!Library )General Public Licen[sc]e|(?<![A-Za-z_])A?GPL(?!_)", re.IGNORECASE)
PARLE = re.compile(r"licen[sc]|copyright|copyleft|©|\(c\)|permission|permitted|distribut|public domain|spdx|warrant"
                   r"|commercial|rights reserved|terms of use|(?:bsd|mit)[ -]", re.IGNORECASE)
# Ce qui doit avoir disparu d'un commentaire une fois ses formules ôtées. « Copyright » seul ne demande que d'être cité.
RESTE = re.compile(r"licen[sc]|copyleft|\bpermission\b(?! denied)|permitted provided|(?:use|copying|distribution|modification)\w* (?:\w+ ){0,6}permitted"
                   r"|\bredistribut(?:e|ion|able|ed)\b|public domain|\bspdx\b|\bwarrant(?:y|ies)\b|commercial(?! at\b)|rights reserved|terms of use"
                   r"|\b(?:bsd|mit) (?:style|like)\b|may not (?:be used|use|copy|distribute)")
# Une ligne qui nomme un auteur, et non « the above copyright notice ».
AUTEUR = re.compile(r"[Cc](?i:opy(?:right|left))\s*(?:\([cC]\)|©|:|\d|by\b|[A-Z][a-z])|©\s*\d|\([cC]\)\s*\d")

# Le contrôle doit voir la GPL de deux fichiers de FFmpeg que son `configure` laisse passer dans une construction LGPL,
TEMOINS_GPL = ["ffmpeg/libavfilter/perlin.c", "ffmpeg/libavfilter/qp_table.c"]
# et citer des auteurs dont l'avis n'est que dans leur fichier.
TEMOINS_CITES = ["The WebRTC project authors", "Jean-Marc Valin", "Sebastian Gesemann", "Niklas Haas", "Christophe GISQUET", "Loren Merritt"]

BLOCS = {
    ".asm": re.compile(r"(?:^[ \t]*;[^\n]*\n?)+", re.MULTILINE),
    ".py": re.compile(r"(?:^[ \t]*#[^\n]*\n?)+|\"\"\".*?\"\"\"", re.MULTILINE | re.DOTALL),
}
BLOCS_C = re.compile(r"/\*.*?\*/|(?://[^\n]*(?:\n[ \t]*(?=//)|$))+", re.MULTILINE | re.DOTALL)
# Sans commentaires connus : lu en entier.
EN_ENTIER = {".conf", ".txt", ".in", ".xml", ".json", ".manifest", ".def", ".j2"}
BINAIRES = {".otf", ".ico", ".png"}
PAS_DES_SOURCES = {".o", ".obj", ".a", ".lib", ".dll", ".exe", ".pc", ".cmake"}
MARQUES = re.compile(r"^[ \t]*(?:/?\*+/?|//+!?|;+|#+)?[ \t]?|[ \t]*\*+/[ \t]*$|[ \t]+$", re.MULTILINE)


def table(nom: str) -> list[list[str]]:
    with (ICI / nom).open(encoding="utf-8", newline="") as lu:
        return list(csv.reader(lu, delimiter="\t", quoting=csv.QUOTE_NONE))[1:]


def lire(fichier: Path) -> str:
    octets = fichier.read_bytes()
    try:
        return octets.decode("utf-8").replace("\r\n", "\n")
    except UnicodeDecodeError:
        return octets.decode("latin-1").replace("\r\n", "\n")


def a_plat(texte: str) -> str:
    """Le texte sans marques de commentaire ni retours à la ligne, qui couperaient une phrase."""
    return re.sub(r"[\s*#;/%]+", " ", texte)


# --- Quels fichiers ---


def chez_ninja(dossier: Path, ninja: Path) -> set[Path]:
    def dit(*mots: str) -> list[str]:
        return subprocess.run([ninja, "-C", dossier, "-t", *mots], capture_output=True, text=True, encoding="utf-8", check=True).stdout.splitlines()

    trouves = {ligne.strip() for ligne in dit("deps") if ligne.startswith("    ")}
    # Ce qui se compile sans écrire de dépendances.
    for fiche in json.loads((dossier / "compile_commands.json").read_text(encoding="utf-8")):
        if "output" not in fiche or (dossier / fiche["output"]).exists():
            trouves.add(fiche["file"])
    trouves = {(dossier / f).resolve() for f in trouves}
    # Ce qui part tel quel dans la DLL, ou sert à écrire une source. Ce que la construction écrit elle-même est dans les dépendances.
    for f in dit("inputs", "all"):
        entree = (dossier / f).resolve()
        # Une donnée que mpv change en `.inc` n'est dans la DLL que si un fichier inclut ce `.inc`.
        change = (dossier / f"{entree.relative_to(dossier.parent).as_posix()}.inc").resolve() if entree.is_relative_to(dossier.parent) else entree
        if (entree.is_file() and entree.suffix not in PAS_DES_SOURCES and entree.name != "CMakeLists.txt" and ".cmake" not in entree.name
                and not (change != entree and change.exists() and change not in trouves)
                and entree.is_relative_to(dossier.parent.parent) and not entree.is_relative_to(dossier)):
            trouves.add(entree)
    return trouves


def chez_make(dossier: Path) -> set[Path]:
    trouves = set()
    for fiche in dossier.rglob("*.d"):
        if fiche.with_suffix(".o").exists():
            _, _, suite = fiche.read_text(encoding="utf-8").replace("\\\n", " ").partition(": ")
            trouves |= {(dossier / f).resolve() for f in suite.split() if not f.endswith(":")}
    return trouves


def objets_recus(travail: Path, carte: Path) -> set[str]:
    """Les objets de mingw-w64 et de LLVM que la DLL contient. Un nom que nos bibliothèques portent aussi compte."""
    chaine = next((travail / "outils" / "llvm-mingw").iterdir())
    membre = re.compile(r"[0-9a-f]{8} ([0-9a-f]{8}) +\d+ {9}(\S.*):\(.*\)$")
    dans_la_dll = {m[2] for ligne in lire(carte).splitlines() if (m := membre.match(ligne)) and int(m[1], 16)}

    def contenu(bibliotheques) -> set[str]:
        return {nom for b in bibliotheques
                for nom in subprocess.run([chaine / "bin" / "llvm-ar.exe", "t", b], capture_output=True, text=True, check=True).stdout.split()}

    a_nous = contenu((travail / "pose" / "lib").glob("*.a"))
    a_eux = contenu([*chaine.glob("x86_64-w64-mingw32/lib/*.a"), *chaine.glob("lib/clang/*/lib/**/*x86_64*.a")])
    seuls = {nom for nom in dans_la_dll if "/" in nom and Path(nom).is_relative_to(chaine)}
    inconnus = {nom for nom in dans_la_dll - a_nous - a_eux - seuls if not nom.startswith(("libmpv-2.dll.p/", "osdep_mpv.rc"))}
    if inconnus or not dans_la_dll & a_eux:
        sys.exit(f"objets d'origine inconnue dans la DLL : {sorted(inconnus)}")
    return (dans_la_dll & a_eux) | {Path(nom).name for nom in seuls}


def sources_recues(objets: set[str], execution: Path) -> set[Path]:
    """Les sources de ces objets, et ce qu'elles incluent, quel que soit le processeur : trop lire ne trompe pas."""
    par_nom, par_racine = defaultdict(list), defaultdict(list)
    for f in execution.rglob("*"):
        if f.is_file():
            par_nom[f.name].append(f)
            if f.suffix.lower() in {".c", ".s", ".cpp", ".rc"}:
                par_racine[f.stem].append(f)
    a_lire = []
    for objet in objets:
        nom = re.sub(r"^lib64_lib\w+_a-|\.o(?:bj)?$", "", objet)
        nom = {"dllcrt2": "crtdll"}.get(nom, nom)
        trouves = par_nom[nom] if Path(nom).suffix else par_racine[nom]
        if not trouves:
            sys.exit(f"{objet} : sa source n'est pas dans {execution.name}")
        a_lire += trouves
    lus = set()
    while a_lire:
        fichier = a_lire.pop()
        if fichier in lus:
            continue
        lus.add(fichier)
        for demande in re.findall(r"^[ \t]*#[ \t]*include[ \t]*[\"<]([^\">]+)", lire(fichier), re.MULTILINE):
            ici = (fichier.parent / demande).resolve()
            a_lire += [ici] if ici.is_file() else [f for f in par_nom[demande.rsplit("/", 1)[-1]] if f.as_posix().endswith(f"/{demande}")]
    return {f.resolve() for f in lus}


# --- Ce qu'ils disent ---


def commentaires(fichier: Path, texte: str) -> list[str]:
    """Ceux qui parlent de licence, sans leurs marques ; voisins, ils n'en font qu'un."""
    if fichier.suffix in EN_ENTIER:
        return [MARQUES.sub("", texte)]
    blocs, fin = [], None
    for m in BLOCS.get(fichier.suffix, BLOCS_C).finditer(texte):
        net = MARQUES.sub("", m[0]).strip("\n")
        if fin is not None and not texte[fin:m.start()].strip():
            blocs[-1] += "\n" + net
        else:
            blocs.append(net)
        fin = m.end()
    return [b for b in blocs if PARLE.search(b)]


class Mots:
    """Un texte réduit à ses mots, dont chaque morceau se retrouve dans l'original."""

    def __init__(self, texte: str):
        self.texte = texte
        self.places, morceaux, ici = [], [], 0
        for m in re.finditer(r"[^\W_]+|©", texte):
            self.places.append((ici, m.start(), m.end()))
            morceaux.append(m[0].lower())
            ici += len(m[0].lower()) + 1
        self.plat = " ".join(morceaux)

    def original(self, debut: int, fin: int) -> tuple[int, int]:
        dedans = [(d, f) for p, d, f in self.places if debut <= p < fin]
        return dedans[0][0], dedans[-1][1]


def auteurs(texte: str) -> list[str]:
    """Les lignes qui nomment un auteur, avec leur suite : en retrait, après une virgule, ou quand l'année est seule."""
    lignes, trouves = texte.splitlines(), []
    for i, ligne in enumerate(lignes):
        if not AUTEUR.search(ligne):
            continue
        retrait = len(ligne) - len(ligne.lstrip())
        for suite in lignes[i + 1:]:
            seule = not re.sub(r"copyright|all rights reserved|©|\(c\)|[\W\d]", "", ligne, flags=re.IGNORECASE)
            dessous = len(suite) - len(suite.lstrip()) >= retrait + 4
            if not suite.strip() or AUTEUR.search(suite) or not (seule or dessous or ligne.endswith(",")):
                break
            ligne += " " + suite
        trouves.append(" ".join(ligne.split()))
    return trouves


class Avis:
    def __init__(self):
        self.formules = [(re.compile(rf"(?<!\S)(?:{f})(?!\S)"), sorte, couvre) for f, sorte, couvre in table("formules.tsv")]
        self.exceptions = [(motif, phrase, raison) for motif, phrase, raison in table("exceptions.tsv")]
        self.servies: dict[int, list[str]] = defaultdict(list)
        self.employees: set[int] = set()
        self.cites: dict[str, tuple[str, dict[str, None], set[str]]] = {}
        self.reprises: dict[str, list[str]] = {}
        self.auteurs: dict[str, dict[str, None]] = defaultdict(dict)
        self.inconnus: list[str] = []

    def excuser(self, chemin: str, texte: str, forme=lambda phrase: phrase) -> str:
        """Le texte, où les phrases qu'exceptions.tsv explique pour ce fichier laissent des points."""
        for i, (motif, phrase, _) in enumerate(self.exceptions):
            if forme(phrase) in texte and fnmatchcase(chemin, motif):
                texte = texte.replace(forme(phrase), "." * len(forme(phrase)))
                self.servies[i].append(chemin)
        return texte

    def lire(self, chemin: str, fichier: Path) -> bool:
        """Relève les avis d'un fichier ; faux s'il ne dit rien de sa licence."""
        texte = lire(fichier)
        plat = a_plat(texte)
        # Une phrase d'exceptions.tsv libère le fichier entier : la phrase partie, il est refusé.
        if (trouve := GPL.search(plat)) and self.excuser(chemin, plat) == plat:
            self.inconnus.append(f"SOUS GPL : {chemin} : … {plat[max(0, trouve.start() - 200):trouve.end() + 200]} …")
        premier, second, *_ = chemin.split("/")
        projet = {"execution": second, "outils": "en-têtes du compilateur", "pose": "en-têtes des bibliothèques"}.get(premier, premier)
        blocs = commentaires(fichier, texte)
        for bloc in blocs:
            self.bloc(chemin, projet, bloc)
        return bool(blocs)

    def bloc(self, chemin: str, projet: str, bloc: str) -> None:
        for ligne in auteurs(bloc):
            self.auteurs[projet].setdefault(ligne)
        mots = Mots(bloc)
        reste, vus = mots.plat, []
        for i, (formule, sorte, _) in enumerate(self.formules):
            for m in formule.finditer(reste):
                self.employees.add(i)
                vus.append((m.start(), m.end(), sorte))
            # Même longueur, pour que les places restent justes.
            reste = formule.sub(lambda m: "." * len(m[0]), reste)
        avant = 0
        for debut, fin, sorte in sorted(vus):
            d, f = mots.original(debut, fin)
            if sorte == "citer":
                noms = auteurs(bloc[avant:d]) or auteurs(bloc)
                _, tous, ou = self.cites.setdefault(mots.plat[debut:fin], (bloc[d:f], {}, set()))
                tous.update(dict.fromkeys(noms))
                ou.add(projet)
            elif sorte == "nommer":
                self.reprises.setdefault(" ".join(MARQUES.sub("", bloc[d:f]).split()), []).append(chemin)
            avant = f
        if RESTE.search(reste) and (trouve := RESTE.search(reste := self.excuser(chemin, reste, lambda phrase: Mots(phrase).plat))):
            self.inconnus.append(f"{chemin} : … {reste[max(0, trouve.start() - 150):trouve.end() + 150]} …")


def controler(travail: Path, licences: str) -> tuple[str, str]:
    """La preuve, et les avis à ajouter aux textes `licences` ; s'arrête à ce qui n'est ni connu ni permis."""
    travail = travail.resolve()
    construit = travail / "construit"
    lus = chez_make(construit / "ffmpeg")
    if not lus:
        sys.exit("aucune dépendance de FFmpeg : le contrôle ne lirait rien")
    for ninja in sorted(construit.glob("*/recif/build.ninja")):
        lus |= chez_ninja(ninja.parent, travail / "outils" / "ninja" / "ninja.exe")
    objets = objets_recus(travail, construit / "mpv" / "recif" / "recif.map")
    lus |= sources_recues(objets, construit / "execution")
    for temoin in TEMOINS_GPL:
        if not GPL.search(a_plat(lire(construit / temoin))):
            sys.exit(f"le contrôle ne voit pas la GPL de {temoin} : il ne prouve rien")

    essai = Avis()
    essai.bloc("témoin", "témoin", "Copyright (c) 2026 Personne\nFree for non-commercial use only.")
    if not essai.inconnus:
        sys.exit("le contrôle laisse passer une licence inconnue : il ne prouve rien")

    avis, comptes, muets, tous = Avis(), Counter(), [], []
    for fichier in sorted(lus):
        if not fichier.exists():
            sys.exit(f"{fichier} a servi et n'est plus là")
        chemin = fichier.relative_to(construit if fichier.is_relative_to(construit) else travail).as_posix()
        tous.append(chemin)
        comptes["/".join(chemin.split("/")[:2 if chemin.startswith(("execution/", "outils/")) else 1])] += 1
        if fichier.suffix in BINAIRES:
            if avis.excuser(chemin, "(binaire)") == "(binaire)":
                avis.inconnus.append(f"{chemin} : fichier binaire, sa licence doit s'écrire dans exceptions.tsv")
        elif not avis.lire(chemin, fichier) and "/recif/" not in chemin:
            muets.append(chemin)
    if avis.inconnus:
        sys.exit("\n".join([f"AVIS INCONNUS ({len(avis.inconnus)}) :", *avis.inconnus]))
    ajout = citer(avis)
    complet = " ".join(Mots(licences + ajout).plat.split())
    fautes = [f"exceptions.tsv, inutile : {motif} : {phrase}" for i, (motif, phrase, _) in enumerate(avis.exceptions) if i not in avis.servies]
    for i, (formule, sorte, couvre) in enumerate(avis.formules):
        if i not in avis.employees:
            fautes.append(f"formules.tsv, inutile : {formule.pattern}")
        elif couvre and Mots(couvre).plat not in complet:
            fautes.append(f"aucun texte donné avec la DLL ne porte « {couvre} », que demande : {formule.pattern}")
    fautes += [f"témoin absent des avis cités : {nom}" for nom in TEMOINS_CITES if nom not in ajout]
    if fautes:
        sys.exit("\n".join(fautes))
    return "\n".join([
        f"{len(tous)} fichiers lus un par un : ce que la DLL compile, inclut ou embarque. Aucun sous GPL, aucun avis inconnu.",
        *(f"  {nom} : {nombre}" for nom, nombre in sorted(comptes.items())),
        f"Avis cités dans les licences : {len(avis.cites)}.",
        "",
        "Phrases qui parlent de licence, expliquées une à une :",
        *(f"  {phrase}\n    {raison}\n" + "\n".join(f"    - {chemin}" for chemin in dict.fromkeys(avis.servies[i]))
          for i, (_, phrase, raison) in enumerate(avis.exceptions)),
        "",
        f"Sans en-tête, sous la licence de leur projet ({len(muets)}) :",
        *(f"  {chemin}" for chemin in muets),
        "",
        f"Objets de mingw-w64 et de LLVM dans la DLL ({len(objets)}) :",
        *(f"  {nom}" for nom in sorted(objets)),
        "",
        f"Tous les fichiers lus ({len(tous)}) :",
        *(f"  {chemin}" for chemin in tous),
        "",
    ]), ajout


def citer(avis: Avis) -> str:
    trait = "=" * 80
    morceaux = [f"{trait}\nAvis relevés dans les fichiers compilés : chacun avec ses auteurs\n{trait}\n"]
    for texte, noms, projets in avis.cites.values():
        morceaux.append("\n".join([f"[{', '.join(sorted(projets))}]", *noms, "", texte, "", "-" * 80, ""]))
    morceaux.append(f"{trait}\nReprises dont le fichier ne dit que l'origine : leur licence, BSD ou MIT, est au-dessus\n{trait}\n")
    morceaux += [f"{texte}\n    ({', '.join(chemins)})\n" for texte, chemins in avis.reprises.items()]
    morceaux.append(f"{trait}\nAuteurs nommés dans les fichiers compilés, par projet\n{trait}\n")
    for projet, noms in sorted(avis.auteurs.items()):
        morceaux.append("\n".join([f"[{projet}]", *sorted(noms), ""]))
    return "\n".join(morceaux)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    import compiler
    print(controler(Path(sys.argv[1]), compiler.textes_des_licences(Path(sys.argv[1])))[0])
