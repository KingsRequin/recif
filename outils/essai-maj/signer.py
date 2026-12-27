"""Prépare une fausse Release de Récif, signée par la paire D'ESSAI.

Les clés privées ci-dessous sont publiques exprès : une version publiée de Récif les refuse (crates/recif-pose/src/cles.rs).
Elles ne servent qu'aux essais et à la répétition générale. La vraie clé ne passe jamais par ce script.

    python -I signer.py <dossier> <version> [usuelle|secours|etrangere|suivante [une seconde]]

Écrit dans <dossier> chacun de ses fichiers comprimé (`<nom>.xz`), `recif.json`, qui les décrit, et `recif.json.minisig` : la
signature, et la seconde à sa suite si deux clés sont nommées, comme à un changement de clé.

    python -I signer.py --signer <recif.json> <clé>

écrit la seule signature de ce fichier sur la sortie : ce que scripts/publier.ps1 demande à son signeur.

    python -I signer.py --cles

dit les quatre clés publiques. Ed25519 (RFC 8032) est écrit ici, sans aucun paquet : lent, et sans protection contre la
mesure du temps, ce qui ne compte pas pour une clé que tout le monde connaît.
"""

import base64
import hashlib
import pathlib
import runpy
import sys

MANIFESTE = runpy.run_path(str(pathlib.Path(__file__).resolve().parents[1] / "manifeste.py"))

P = 2**255 - 19
L = 2**252 + 27742317777372353535851937790883648493
D = -121665 * pow(121666, P - 2, P) % P
RACINE = pow(2, (P - 1) // 4, P)

GRAINES = {
    nom: hashlib.sha256(f"Récif, clé d'essai : {nom}".encode()).digest()
    for nom in ("usuelle", "secours", "etrangere", "suivante")
}


def ajouter(a, b):
    m = (a[1] - a[0]) * (b[1] - b[0]) % P
    n = (a[1] + a[0]) * (b[1] + b[0]) % P
    c = 2 * a[3] * b[3] * D % P
    d = 2 * a[2] * b[2] % P
    e, f, g, h = n - m, d - c, d + c, n + m
    return (e * f % P, g * h % P, f * g % P, e * h % P)


def multiplier(s, point):
    somme = (0, 1, 1, 0)
    while s:
        if s & 1:
            somme = ajouter(somme, point)
        point = ajouter(point, point)
        s >>= 1
    return somme


def base():
    y = 4 * pow(5, P - 2, P) % P
    x2 = (y * y - 1) * pow(D * y * y + 1, P - 2, P) % P
    x = pow(x2, (P + 3) // 8, P)
    if (x * x - x2) % P:
        x = x * RACINE % P
    if x & 1:
        x = P - x
    return (x, y, 1, x * y % P)


B = base()


def ecrire(point):
    inverse = pow(point[2], P - 2, P)
    x, y = point[0] * inverse % P, point[1] * inverse % P
    return (y | ((x & 1) << 255)).to_bytes(32, "little")


def secret(graine):
    h = hashlib.sha512(graine).digest()
    a = int.from_bytes(h[:32], "little") & ((1 << 254) - 8) | (1 << 254)
    return a, h[32:]


def publique(graine):
    return ecrire(multiplier(secret(graine)[0], B))


def signer(graine, message):
    a, prefixe = secret(graine)
    pub = publique(graine)
    r = int.from_bytes(hashlib.sha512(prefixe + message).digest(), "little") % L
    grand_r = ecrire(multiplier(r, B))
    h = int.from_bytes(hashlib.sha512(grand_r + pub + message).digest(), "little") % L
    return grand_r + ((r + h * a) % L).to_bytes(32, "little")


def numero(graine):
    return hashlib.sha256(graine).digest()[:8]


def cle_publique(graine):
    return base64.b64encode(b"Ed" + numero(graine) + publique(graine)).decode()


def minisig(graine, octets, dit):
    signature = signer(graine, hashlib.blake2b(octets).digest())
    globale = signer(graine, signature + dit.encode())
    return (
        "untrusted comment: signature d'essai\n"
        + base64.b64encode(b"ED" + numero(graine) + signature).decode()
        + f"\ntrusted comment: {dit}\n"
        + base64.b64encode(globale).decode()
        + "\n"
    )


def main():
    if sys.argv[1:] == ["--cles"]:
        for nom, graine in GRAINES.items():
            print(nom, cle_publique(graine))
        return
    if sys.argv[1] == "--signer":
        signature = minisig(GRAINES[sys.argv[3]], pathlib.Path(sys.argv[2]).read_bytes(), "version d'essai")
        sys.stdout.buffer.write(signature.encode())
        return
    dossier, version = pathlib.Path(sys.argv[1]), sys.argv[2]
    graines = [GRAINES[nom] for nom in sys.argv[3:5] or ["usuelle"]]
    fichiers = [
        f
        for f in sorted(dossier.iterdir())
        if f.is_file() and f.suffix not in (".xz", ".minisig") and f.name != "recif.json"
    ]
    octets = MANIFESTE["ecrire"](dossier, version, fichiers)
    signatures = "".join(minisig(graine, octets, f"version {version}") for graine in graines)
    (dossier / "recif.json.minisig").write_bytes(signatures.encode())


if __name__ == "__main__":
    main()
