# Ce que fait Récif

Les touches citées sont celles d'origine ; presque toutes se changent dans les réglages.

## La fenêtre

- La liste au centre, l'aperçu à droite (Alt+P), la barre latérale à gauche : favoris, pages, disques et leur espace libre, serveurs et
  téléphone, Récents, Corbeille. Étroite, ou avec Ctrl+B, elle devient une colonne d'icônes.
- **Onglets** : Ctrl+T, Ctrl+W, et Ctrl+Maj+T pour rouvrir le dernier fermé. Un onglet glissé hors de la fenêtre en ouvre une autre. Les
  fenêtres et les onglets se retrouvent au lancement suivant.
- **Double panneau** (F10) : deux dossiers côte à côte, ou l'un sur l'autre (Ctrl+F10), chacun avec ses onglets. Tab passe de l'un à
  l'autre ; F7 copie en face, F8 déplace en face.
- **Barre d'adresse** : chaque morceau se clique, sa flèche mène à un sous-dossier, Ctrl+L permet de taper un chemin. On peut y déposer des
  fichiers.
- Précédent et suivant : Alt+← et Alt+→, ou les boutons de la souris. Dossier parent : Alt+↑.

## La liste

- Trois vues : détails (Ctrl+Maj+6), miniatures (Ctrl+Maj+2, taille par Ctrl+molette), liste compacte (Ctrl+Maj+5). Chaque dossier garde la
  sienne, et son tri.
- Tri par colonne, dossiers d'abord, « fichier 2 » avant « fichier 10 ». Groupes par type ou par date.
- **Taper filtre le dossier** ; Échap le rend entier.
- **Vue à plat** : les fichiers de tous les sous-dossiers dans une seule liste.
- Les fichiers cachés se montrent ou non. Les fichiers protégés de Windows ne s'affichent jamais.
- La taille des dossiers s'affiche si Everything est là et l'indexe ; sinon, le nombre de leurs éléments.
- Sélection au clic, avec Ctrl ou Maj, au clavier, ou par un rectangle à la souris.

## L'aperçu

| Genre | Ce qui se montre |
|---|---|
| Images | les formats que Windows sait lire, SVG et GIF animés compris ; zoom, dimensions, appareil, date de prise |
| Vidéos | lecture dès qu'on choisit le fichier, son coupé jusqu'au clic |
| Sons | forme d'onde, pochette, titre, artiste |
| PDF | les pages, qui défilent |
| Texte et code | couleurs selon le langage, Markdown mis en page ; le texte se choisit et se copie |
| Archives | leur contenu, sans les extraire : zip, 7z, RAR, tar et ceux qui leur ressemblent |
| Polices | un échantillon |
| Modèles 3D | STL, OBJ, 3MF, glTF ; on les fait tourner |
| Office | par l'aperçu d'Office, s'il est installé |
| Programmes et raccourcis | icône, version, éditeur, cible |
| Dossier, ou plusieurs fichiers | nombre, taille, vignettes |

**Espace** montre l'aperçu en grand ; ← et → passent au voisin. Un fichier resté dans le nuage n'est pas lu : cela le téléchargerait.

## La recherche

- Ctrl+F cherche dans le dossier et ses sous-dossiers, Ctrl+Maj+F sur tous les disques. Filtres : images, vidéos, sons, documents, dossiers.
- Elle passe par Everything. Sans lui, la recherche dans un dossier marche, plus lentement ; celle sur tous les disques, non.
- Les résultats sont une liste comme une autre : mêmes vues, même aperçu, mêmes actions. Ctrl+Entrée ouvre leur emplacement.

## Les actions

- Copier, couper, coller, supprimer et glisser passent par Windows : sa fenêtre de progression, ses conflits, sa corbeille, sa demande
  d'administrateur. Ctrl+Z annule. Les échanges marchent avec l'Explorateur et les autres applis.
- **Renommer** : F2. Sur plusieurs éléments : numéroter, remplacer un morceau, changer les majuscules, en voyant le résultat avant.
- **Compresser** en zip ; **extraire ici** un zip, un 7z, un RAR ou un tar, avec mot de passe s'il le faut.
- **Comparer** les deux panneaux : ce qui manque ou diffère est marqué. « Comparer tout » descend dans les sous-dossiers. Une même
  taille et une même date donnent « supposés pareils » ; « Tout lire » compare le contenu. Ce qui n'a pas pu être vu est « pas
  comparé », jamais pareil.
- **Trouver les doublons** : par contenu. Rien n'est coché d'avance, un fichier de chaque groupe reste toujours, et ce qui est coché est relu
  avant de partir à la corbeille.
- **Étiquettes de couleur** : gardées par Récif, elles ne modifient pas le fichier.
- La **Corbeille** se parcourt comme un dossier, tous disques réunis : restaurer, effacer, vider.
- Les **Récents** : les fichiers ouverts et les dossiers visités dans Récif. « Tout effacer… » les oublie, sans toucher aux fichiers.
- « Plus d'options » ouvre le menu complet de Windows, avec les entrées des autres logiciels.
- « Ajouter à la soundboard », facultatif et caché : la ligne ne se montre que si une appli de soundboard que Récif connaît est installée.

## Les pages

Une page réunit des dossiers et des fichiers sans les déplacer. On y ajoute par le clic droit ou en glissant ; en retirer un ne touche pas au
vrai. Un clic droit sur une page, y compris Projets ou Jeux, permet de modifier son nom, son pictogramme et sa couleur
ou de la supprimer. Ctrl+Z restaure la page avec ses fiches. Vous pouvez aussi créer vos propres pages.

- **Projets** : une fiche par dossier ajouté, avec sa sorte (Rust, Python, Godot…) et sa branche git.
- **Jeux** : les jeux installés par Steam, Epic, Xbox, GOG, EA et Ubisoft se trouvent seuls ; on ajoute les autres. Une fiche porte la jaquette
  que le magasin garde sur le disque, lance le jeu, et mène à son dossier ou à celui des sauvegardes qu'on lui a choisi.

## Serveurs, Docker, téléphone, réseau

- **Serveurs** : les hôtes de `~/.ssh/config` se parcourent comme des dossiers, par le client OpenSSH de Windows.
- **Téléphone Android** — Dans « Ailleurs », choisissez « Ajouter un téléphone » ou le bouton +. Récif propose d’installer les outils Android de Google (ADB) avec WinGet si nécessaire. Pour le Wi-Fi, utilisez Android 11 ou plus récent et un PC de confiance sur le même réseau.
  1. Sur le téléphone, dans les options pour les développeurs, activez « Débogage sans fil » et touchez son nom.
  2. Choisissez l’association par code. Gardez cette fenêtre ouverte et recopiez dans Récif l’adresse IP avec son port et le code à six chiffres. Choisissez « Associer ».
  3. La mémoire partagée s’ouvre automatiquement. Si le réseau empêche la détection, recopiez l’adresse et le **port de connexion** de l’écran principal du débogage sans fil. Pour un appareil déjà associé, choisissez « Déjà associé à ce PC ? ».
  Le débogage donne au PC un accès étendu. Pour le retirer, oubliez le PC dans les appareils associés du téléphone. Le câble USB reste utilisable.
- Chez l'un comme chez l'autre : copier dans les deux sens, créer, renommer, déplacer, comparer. **Supprimer y est définitif**, et la question le
  dit. Un fichier s'ouvre depuis une copie ; changé, il se renvoie sur un clic.
- D'un serveur, l'aperçu attend qu'on clique « Voir », et il n'y a pas de miniatures : rien ne se lit sans un geste.
- Un terminal, Claude Code ou Codex s'ouvrent dans un dossier du serveur.
- **Docker** : les conteneurs d'un serveur, par projet, avec leur état. Les démarrer, les arrêter, les redémarrer, lire leurs journaux, y ouvrir
  un terminal. Récif n'a pas de commande pour en supprimer ; un conteneur lancé avec `--rm`, que Docker efface à l'arrêt, le dit
  avant.
- **Freebox et serveurs multimédias** — Dans « Ailleurs », cliquez sur **Freebox Server** (icône de disque), puis ouvrez **Fichiers** et le disque de votre choix.
  Cette vue reprend les dossiers de « Ce PC ». Vous pouvez les parcourir et copier les fichiers vers votre PC. Le serveur multimédia est en lecture seule.
- **Partages Windows** — « Ailleurs » affiche aussi les ordinateurs et les box du réseau ainsi que les raccourcis vers des dossiers partagés.
  Cliquez sur le nom d’une machine pour déplier ses partages, puis sur un disque pour l’ouvrir. Le clic du milieu ouvre un nouvel onglet.
  F5 relance la détection. Vous pouvez aussi saisir `\\machine\partage` dans la barre d’adresse ou ouvrir un lecteur réseau.

## Avec Windows

- **Win+E** ouvre Récif tant qu'il tourne ; cela s'éteint.
- **« Ouvrir les dossiers de Windows dans Récif »**, éteint d'origine : les dossiers que d'autres applis demandent s'ouvrent dans Récif.
  L'éteindre remet tout comme avant.
- **Claude Code et Codex** : « Ouvrir dans… », dans Récif (F12, Maj+F12) et au clic droit de Windows. Chacun s'allume ou s'éteint. D'origine,
  ils demandent leurs permissions ; « sans demande » est un choix à faire exprès.
- Restent ceux de Windows : le Bureau, les fenêtres « Ouvrir » et « Enregistrer », le Panneau de configuration.
- Récif démarre avec la session et attend en fond. Fermer sa dernière fenêtre ne l'arrête pas.

## Les réglages

Ctrl+virgule, ou « Réglages » au bas de la barre latérale. Un changement vaut aussitôt, dans toutes les fenêtres.

- **Général** : dossier au démarrage, vue des dossiers jamais réglés, thème (celui de Windows, sombre ou clair), fichiers cachés.
- **Barre latérale** : favoris, pages, serveurs et téléphone.
- **Disques** : un nom et une couleur pour chacun.
- **Raccourcis** : chaque commande et sa touche.
- **Assistants** et **Windows** : ci-dessus.
- **À propos** : la version, la mise à jour, les licences.

Les quatre premières rubriques, sauf les pages, sont dans `%APPDATA%\Recif\reglages.toml`, qui se modifie aussi à la main. Récif n'y change que ce
qu'on règle et garde les commentaires. Mal écrit, le fichier n'est pas réécrit : la page dit où est la faute.

## Les mises à jour

Récif cherche une version deux fois par jour, sur GitHub, et la télécharge. Il ne l'accepte que signée par la clé de son auteur. Il
l'installe seul quand toutes ses fenêtres sont fermées depuis une demi-heure et que rien n'est en cours, ou au départ de la session ;
« Redémarrer Récif » le fait tout de suite, et les fenêtres reviennent telles quelles. Si la nouvelle version ne tient pas, la précédente revient.
