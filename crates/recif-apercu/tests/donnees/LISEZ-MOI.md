# Fichiers d'essai des lecteurs

| Fichier | Origine | Licence |
| --- | --- | --- |
| `version.rar`, `comment-hpw-password.rar`, `archive.part1.rar` | dossier `data/` du paquet `unrar` 0.5.8 (rien ici ne sait écrire un RAR) | MIT ou Apache-2.0 |
| `protege.pdf`, `protege-r6.pdf`, `verrouille.pdf` | `bilan.pdf` des rendus, chiffré une fois par `pypdf` (clés au hasard : pas refaits à l'identique) | — |
| `cff.otf`, `symboles.ttf` | faits par `fabriquer.py`, tirés de KingsRequin (`app/polices/`) | OFL 1.1 |

- `comment-hpw-password.rar` a un sommaire chiffré.
- `archive.part1.rar` est le premier volume d'une archive dont la suite manque.
- `protege.pdf` demande un mot de passe (AES-128) ; `protege-r6.pdf` aussi, d'un chiffrement que Windows
  ne connaît pas (AES-256, PDF 2.0). `verrouille.pdf` s'ouvre sans, la copie seule y est protégée.

Les mots de passe d’essai sont publics. Les deux premiers PDF s’ouvrent avec `lecture`.
Les trois ont pour propriétaire `proprietaire`. Pour comparer leurs pages et leurs métadonnées à celles de
`bilan.pdf`, lancer depuis ce dossier `uv run --no-project --with "pypdf[crypto]==7.4.2" python -I pdf.py`.
Avec `--refaire`, les trois fichiers sont recréés. Leur empreinte change à chaque chiffrement.
