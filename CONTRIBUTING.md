# Contribuer à Récif

Récif est fait par une seule personne, pour son propre usage, puis partagé. **Aucun support n'est promis** : un ticket ou une
proposition peut attendre longtemps, ou rester sans suite. La licence MIT permet d'en faire sa propre version.

## Signaler un défaut

Dire la version (Réglages, « À propos »), ce qui a été fait, ce qui était attendu, ce qui s'est passé. Le journal est dans
`%APPDATA%\Recif\recif.log`. Il est écrit pour ne nommer aucun fichier, mais il faut le relire avant de le coller : un ticket est public.

Pour signaler un défaut de sécurité en privé, choisissez « Report a vulnerability » dans l’onglet Security du dépôt.
Si cette option manque, demandez son activation dans un ticket public sans décrire le défaut.

## Proposer un changement

Pour plus qu'une petite correction, ouvrir d'abord un ticket : cela évite un travail qui ne serait pas repris. Une proposition :

- fait une seule chose ;
- vient avec un essai qui échoue sans elle, quand cela se peut ;
- passe la vérification entière (plus bas) ;
- est écrite en français, comme tout le reste : code, commentaires, messages.

Elle est publiée sous la licence MIT, comme Récif.

## Compiler

Il faut Windows 11, [Rust](https://rustup.rs) (la version exacte est dans `rust-toolchain.toml`, que rustup installe seul), les outils
C++ de Visual Studio avec le SDK de Windows, PowerShell 7, git, et Python 3, dont se servent quelques essais. [`just`](https://just.systems) est commode, sans être obligatoire.

```
cargo build -p recif -j 1     compile ; le premier passage est long, et l'interface demande beaucoup de mémoire
just verifier                 mise en forme, clippy, puis tous les essais (sans just : .\scripts\verifier.ps1)
just mpv                      pose la bibliothèque du lecteur vidéo ; sans elle, tout marche, sauf la vidéo
just installer                compile et installe à la place du Récif de ce PC
```

`-j 1` évite de manquer de mémoire. Les essais ouvrent des fenêtres : il leur faut une session de bureau. Ils ne prennent pas le premier
plan et travaillent dans des dossiers temporaires. Quelques-uns passent par la corbeille de Windows et en retirent leurs fichiers.
Ceux marqués `#[ignore]` se lancent à la main ; leur commentaire dit pourquoi.

Un Récif compilé ici ne cherche pas de mise à jour.

## Les « R505 » des commentaires

Un numéro comme R505 désigne une décision prise pendant la fabrication, notée dans un carnet qui n'est pas publié. Le commentaire
doit se comprendre sans lui. Si ce n'est pas le cas, c'est un défaut du commentaire. Ne pas en ajouter dans une proposition.
« Plan 3 » ou « tâche 12 » viennent du même carnet.

Les règles du code et l'organisation des paquets sont dans [CLAUDE.md](CLAUDE.md), écrit pour l'assistant avec lequel Récif est
fait, et utile à tout le monde.
