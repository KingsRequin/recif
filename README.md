# Récif

Un explorateur de fichiers pour Windows 11, avec l'aperçu du fichier choisi à côté de la liste.

*Récif is a file manager for Windows 11. The app and its documentation are in French only.*

![La fenêtre de Récif : une liste de fichiers, et une photo dans l'aperçu](docs/images/accueil.png)

Récif est le projet d'une seule personne, qui s'en sert tous les jours. Il est tout en français. Les fichiers, les
photos et leurs détails, les jeux et les serveurs des images de cette page sont inventés.

## Ce qu'il fait

- **Aperçu** : images, vidéos, sons, PDF, texte et code, archives, polices, modèles 3D, documents Office. Espace le montre en grand.
- **Onglets et double panneau** : deux dossiers côte à côte, à copier de l'un à l'autre ou à comparer.
- **Trois vues** : détails, miniatures, liste compacte. Chaque dossier garde la sienne.
- **Recherche** dans le dossier ou sur tous les disques, filtre en tapant.
- **Actions** : copier, déplacer, supprimer par le moteur de Windows, avec la corbeille et Ctrl+Z ; renommer plusieurs éléments,
  compresser, extraire, trouver les doublons, étiqueter en couleur.
- **Pages** : des dossiers réunis sans les déplacer. Créez vos pages, personnalisez ou supprimez celles fournies au départ, Projets et Jeux.
- **Ailleurs** : les serveurs de `~/.ssh/config`, leurs conteneurs Docker, un téléphone Android, les serveurs multimédias de « Ce PC » et les partages Windows.
- **Thème** clair ou sombre, raccourcis à changer, réglages dans un fichier texte.

Le détail est dans [docs/fonctions.md](docs/fonctions.md).

| | |
|---|---|
| ![Miniatures, thème clair, étiquettes de couleur](docs/images/miniatures.png) | ![Deux dossiers comparés](docs/images/double.png) |
| ![Une recherche sur tous les disques](docs/images/recherche.png) | ![La page Projets](docs/images/projets.png) |
| ![La page Jeux](docs/images/jeux.png) | ![Les conteneurs d'un serveur](docs/images/docker.png) |

<details>
<summary>Voir des noms de fichiers en chinois, en japonais et en coréen</summary>

![Les onglets, la liste et l'aperçu du dossier Voyages en thème clair](docs/images/noms-d-asie.png)

</details>

## Installer

Il faut **Windows 11**, 64 bits (x64). Windows 10 et ARM ne sont pas essayés.

1. Ouvrir la page de la [dernière version](https://github.com/KingsRequin/recif/releases/latest).
2. Sous « Assets », cliquer sur le fichier `Recif-Setup-….exe` : son nom commence par `Recif-Setup` et finit par `.exe`.
3. Vérifier la provenance du fichier et, en cas de doute, [son empreinte](#vérifier-le-téléchargement).
4. Ouvrir le fichier téléchargé, dans le dossier Téléchargements.
5. Si Windows affiche « Windows a protégé votre ordinateur », cliquer sur **Informations complémentaires**.
   Choisir **Exécuter quand même** uniquement si vous avez vérifié le fichier et faites confiance à sa source.
6. Suivre l'installeur. Il installe Récif pour votre compte seulement, sans droits d'administrateur.

Ce que l'installation change dans Windows :

- Récif s'ajoute au menu Démarrer ;
- il démarre avec la session et reste en fond, pour s'ouvrir vite ;
- **Win+E ouvre Récif** au lieu de l'Explorateur, tant que Récif tourne ;
- si Claude Code ou Codex est déjà sur le PC, « Ouvrir dans… » s'ajoute au clic droit de Windows, sous « Afficher
  plus d'options » si le mode développeur de Windows est éteint.

Win+E et les deux assistants s'éteignent dans les réglages (Ctrl+virgule). Les dossiers que les autres applis ouvrent restent à
l'Explorateur, sauf si on allume « Ouvrir les dossiers de Windows dans Récif ». L'Explorateur n'est jamais retiré.

### L'avertissement de Windows

L’installeur de Récif ne porte pas de signature Windows. Windows peut afficher « Windows a protégé votre ordinateur ».
[Microsoft explique comment fonctionne cet avertissement](https://learn.microsoft.com/fr-fr/windows/apps/package-and-deploy/smartscreen-reputation).
Les mots peuvent changer un peu d'une version de Windows à l'autre. L'important est d'avoir pris le fichier sur
`https://github.com/KingsRequin/recif/`, et nulle part ailleurs.

Si Windows bloque Récif sans montrer « Exécuter quand même », le **Contrôle intelligent des applications** (Smart App Control) est
sans doute allumé. Pour le savoir : Sécurité Windows, « Contrôle des applications et du navigateur ». Il n'accepte pas d'exception pour
une seule appli : il faudrait l'éteindre pour tout le PC, et ce n'est pas conseillé pour Récif seul. Un antivirus peut aussi se méfier
d'un programme neuf qui écoute Win+E.

### Vérifier le téléchargement

Chaque version donne l'empreinte de ses fichiers, qui change si un seul octet change.

1. Sur la page de la version, ouvrir aussi le fichier `SHA256SUMS`.
2. Dans le dossier Téléchargements, faire un clic droit sur le fond, puis « Ouvrir dans le Terminal ».
3. Y coller cette ligne, puis Entrée :

   ```powershell
   Get-FileHash .\Recif-Setup-*.exe
   ```

4. La suite de lettres et de chiffres doit être celle de `SHA256SUMS` pour ce fichier ; les majuscules ne comptent pas.

## Ce qui est facultatif

Récif marche sans rien de tout cela ; la fonction manquante se cache ou le dit.

| Pour | Il faut |
|---|---|
| chercher sur tous les disques, voir la taille des dossiers | [Everything](https://www.voidtools.com/) 1.4, ouvert ; sans lui, la recherche dans un dossier marche, plus lentement |
| ouvrir un terminal, Claude Code ou Codex dans un dossier | Windows Terminal, et l'assistant voulu ; d'origine, il demande ses permissions |
| voir un document Office dans l'aperçu | Microsoft Office |
| voir les photos HEIC, AVIF ou RAW | les extensions d'image du Microsoft Store |
| ouvrir dans VS Code | VS Code |
| parcourir un serveur | un hôte dans `~/.ssh/config`, joignable par clé avec le client OpenSSH de Windows, et déjà accepté une fois par `ssh` |
| parcourir un téléphone Android | débogage USB ou sans fil (Android 11 ou plus récent pour le Wi-Fi), outils Android installables depuis Récif |

## Ce que Récif demande au réseau

- **GitHub seul**, une minute après son départ puis toutes les douze heures : y a-t-il une version plus récente ? S'il y en a une,
  il la télécharge, vérifie sa signature et l'installe quand ses fenêtres sont fermées depuis une demi-heure, ou quand on le demande. Cela ne s'éteint pas.
- La demande porte « Recif » et son numéro de version, rien sur vous ni sur vos fichiers. Comme pour tout site, GitHub voit
  l'adresse IP d'où elle vient.
- Récif se connecte à un serveur SSH quand vous demandez à y accéder.
- Récif interroge les lecteurs réseau reliés à Windows (Z:, par exemple) pour afficher leur nom et leur place libre.
  Il peut aussi contacter un partage réseau quand vous ouvrez un dossier, quand il restaure un onglet visible ou quand il vérifie
  les fichiers et dossiers d'une page affichée.
- Pas de statistiques, pas de compte, pas de rapport d'erreur envoyé.

Tout reste sur le PC : les réglages, la session et le journal dans `%APPDATA%\Recif` ; les copies des fichiers ouverts depuis un
serveur ou un téléphone dans `%LOCALAPPDATA%\Recif\ailleurs` ; le choix des assistants et de Win+E au registre, dans
`HKEY_CURRENT_USER\Software\Recif`.

## Désinstaller

Paramètres de Windows, Applications, Applications installées, Récif, Désinstaller. Windows retrouve son Explorateur, son clic
droit et Win+E.

- Les réglages, la session et le journal restent, sauf si on demande de les effacer.
- Le choix des assistants et de Win+E s'efface toujours.
- Les copies de fichiers ouverts depuis un serveur ou un téléphone s'effacent, sauf celles que vous avez changées sans les renvoyer,
  ou qu'une autre appli tient encore : elles restent dans `%LOCALAPPDATA%\Recif\ailleurs`, et la désinstallation le dit.

### Si ouvrir un dossier ne fait plus rien

Si « Ouvrir les dossiers de Windows dans Récif » est activé, désactivez cette option dans les réglages de Récif.
Si Récif ne démarre plus, ouvrez PowerShell depuis le menu Démarrer et lancez la commande suivante.

```powershell
& "$env:LOCALAPPDATA\Recif\porte\recif-porte.exe" --rendre
```

Si ce programme manque ou échoue, le script de secours retire aussi les entrées de Récif pour Claude Code et Codex
du clic droit et désactive la prise en charge de Win+E. Il ne restaure pas les anciennes commandes d’un autre logiciel.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Recif\rendre-windows.ps1"
```

Si le script manque, récupérez [le script de secours du dépôt](scripts/rendre-windows.ps1) et indiquez son chemin
dans la commande. Ne supprimez aucune clé du registre à la main.

## Limites connues

- L'appli n'existe qu'en français.
- Le Bureau, les fenêtres « Ouvrir » et « Enregistrer » et le Panneau de configuration restent ceux de Windows.
- Un serveur s'ouvre par clé seulement : Récif ne demande aucun mot de passe. Il n'écrit pas dans `~/.ssh/config`.
- Supprimer sur un serveur ou un téléphone est définitif ; la question le rappelle.
- Une archive se crée en zip seulement. Zip, 7z, RAR et tar se lisent et s'extraient.
- Ctrl+Z et les onglets fermés s'oublient quand Récif redémarre, donc à chaque mise à jour.
- Ceci n'a pas été essayé en vrai :
  - les dossiers de OneDrive ;
  - deux partages d'un même serveur Samba, ou un partage qui s'éteint pendant qu'on le parcourt ;
  - une archive RAR dont des fichiers renvoient à d'autres (l'option « références » de WinRAR) ;
  - vider une corbeille bien remplie, ou limitée à une taille minuscule ;
  - « Ouvrir les dossiers de Windows dans Récif » pendant des journées entières.

Un défaut se signale dans les [tickets](https://github.com/KingsRequin/recif/issues), sans promesse de réponse : voir
[CONTRIBUTING.md](CONTRIBUTING.md), qui dit aussi comment compiler.

## Licences

Le code de Récif est sous [licence MIT](LICENSE). Le programme contient aussi le travail d'autres auteurs, chacun sous sa licence :
[LICENCES-TIERCES.md](LICENCES-TIERCES.md) les cite toutes. Deux ne sont pas des licences libres au sens habituel :

- UnRAR sert à lire les archives RAR ; son code ne peut pas servir à refaire le programme RAR ni sa compression ;
- Slint, qui dessine l'interface, est pris ici sous sa licence « Royalty-free 2.0 ».

Le lecteur vidéo est une bibliothèque à part, `libmpv`, sous LGPL : on peut la remplacer par la sienne.

<a href="https://slint.dev">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-dark.svg">
    <img alt="Made with Slint" height="80" src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg">
  </picture>
</a>

Récif n'est lié à aucune des sociétés ni à aucun des projets cités ici, Microsoft, GitHub et Slint compris, et aucun ne l'a approuvé.
Windows, Office, Android, Docker, Claude, Codex, Everything et les autres noms appartiennent à leurs propriétaires.
