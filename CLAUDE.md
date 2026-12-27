# Récif : consignes du projet

Explorateur de fichiers pour Windows 11, en français. Rust et Slint, un seul programme `recif.exe`. Ce que fait l'appli :
`docs/fonctions.md`. Compiler, proposer un changement, ce que sont les « R505 » : `CONTRIBUTING.md`.

## Vérification

```
cargo check -j 1 --workspace --all-targets
just verifier                 mise en forme (--check), clippy (-D warnings), puis tous les essais ; ou .\scripts\verifier.ps1
just chercher                 les essais par règles, d'une graine neuve et avec plus de tirages
```

- Toute compilation passe par `-j 1` : Slint demande beaucoup de mémoire. Une mise en forme refusée se corrige par `cargo fmt --all`.
- Les essais veulent une session de bureau. Aucune fenêtre d'essai ne s'active ni ne prend le premier plan
  (`essais::jamais_au_premier_plan`) ; un essai qui ne peut pas s'en passer est `#[ignore]`, et se lance à la main :
  `cargo test -p recif-sys -j 1 --lib -- --ignored <nom>`.
- Dans la suite ordinaire, simuler le presse-papiers, le registre, le réseau et les programmes que l'utilisateur ouvrirait.
  Ne pas changer le volume du PC. `garde-essais` limite les opérations aux dossiers temporaires. Quelques essais passent par
  la corbeille de Windows et en retirent leurs propres fichiers. Comparer son nombre d'éléments avant et après la suite.
- Lors d'une mise à jour de Slint, vérifier que le moteur utilise toujours `crates/softbuffer` et que les polices de repli de
  `app/src/polices.rs` fonctionnent encore. Elles dépendent de l'option `unstable-fontique-012`. Voir `app/tests/rendu/ecritures.rs`.

## Rendu hors écran

Un changement visible se vérifie sur une image, relue aux échelles 1,0 et 1,5, en sombre et en clair :

```
just rendu simple             outils/rendus/simple.toml → target/rendus/simple-100.png et simple-150.png
just rendu simple clair       la même chose en thème clair
```

- Récif prépare un dossier temporaire par scénario, simule les opérations demandées puis retire ce dossier sans ouvrir de fenêtre.
  Le format d'un scénario figure en tête de `app/src/rendu/scenario.rs`. Prévoir un scénario par état dans `outils/rendus/`.
  Deux rendus du même scénario utilisent le même dossier temporaire. Les lancer l'un après l'autre.
- L'aperçu, la liste et la barre d'adresse écrivent le chemin du dossier d'essai, sous `%TEMP%`. Une image à publier en montre un autre,
  inventé, par la clé `montre` de son scénario. Les images de `docs/images/` viennent des scénarios `vitrine-*`.

## Organisation

```
crates/recif-core/      logique pure : familles, tri, chemins, sélection, session, réglages…
crates/recif-sys/       l'accès à Windows : dossiers, surveillance, icônes, opérations sur les fichiers, fenêtre
crates/recif-apercu/    les lecteurs de l'aperçu, sans Slint
crates/recif-distant/   parler à un serveur (SFTP par ssh.exe) ou à un téléphone (adb)
crates/recif-lien/      tout ce qui s'écrit dans Windows : clés, sauvegarde, retour
crates/recif-porte/     le petit programme que visent ces clés
crates/recif-menu/      la DLL du clic droit de Windows 11
crates/recif-pose/      vérifier, préparer et échanger une version
crates/softbuffer/      une copie corrigée de softbuffer 0.4.8
crates/essais-par-regles/  proptest et ses réglages, pour les essais seulement
app/                    recif.exe : fenêtres, liaison avec Slint, orchestration ; app/ui/ : les .slint
outils/                 rendus, mesures, icône, lecteur vidéo, licences
scripts/                vérifier, rendre, compiler, installer
```

La logique qui s'essaie sans Windows va dans `recif-core`, l'accès au système dans `recif-sys` ; `app` ne fait que les relier.

## Règles

- Tout est en français : code, commentaires, messages, documents. Seuls les noms de Win32 et ceux des paquets restent tels quels.
- Le fil de l'interface ne fait ni disque, ni réseau, ni attente : tout cela va sur un ouvrier.
- Une réponse d'ouvrier, un menu ou une opération va au panneau qui l'a demandé, jamais à celui qui est actif quand elle revient.
- Noms et chemins : `OsString` et `PathBuf` de bout en bout. On n'agit jamais sur un fichier à partir d'un texte affiché.
- Une opération qui efface vérifie l'identité de ses cibles juste avant d'agir, pas leur seul nom.
- Tout ce qui sort de Récif passe par `app/src/exterieur/`, fictif dans les essais et les rendus.
- Rien ne s'écrit dans le registre hors de `recif-lien`, par une `Pose` qui sauvegarde, relit, et défait tout au premier échec.
- Une couleur ne s'écrit que dans `app/ui/theme.slint`, pour les deux thèmes. Un texte atteint Lc 75 (APCA), un pictogramme seul Lc 60 :
  mesurer par `python -I -X utf8 outils/apca.py <texte> <fond>`, et l'ajouter à `app/tests/rendu/contraste/palette.rs`.
- Une touche ne s'écrit jamais en dur : elle vient de `Commande` (`crates/recif-core/src/raccourcis.rs`).
- Le journal ne porte ni nom de fichier, ni chemin, ni nom de serveur.
- Les noms des essais, des scénarios et des images sont inventés.
- Un paquet lié de plus : relancer `scripts/licences.ps1`, qui écrit `LICENCES-TIERCES.md`. Aucun paquet sous GPL : UnRAR l'interdit.
- Aucun secret dans le dépôt, aucun lien de session dans un message de commit.
