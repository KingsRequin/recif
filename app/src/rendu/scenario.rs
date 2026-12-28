//! Le scénario d'un rendu hors écran : la taille de la fenêtre, le thème, les fichiers du
//! dossier d'essai, l'aperçu ouvert ou fermé et les gestes à faire avant l'image. Format :
//!
//! ```toml
//! montre = 'C:\'                 # facultatif : le chemin inventé qui s'écrit à la place de celui du dossier d'essai, dans la
//!                                # barre d'adresse, les onglets, la liste et l'aperçu. Rien n'y est créé
//! largeur = 1920                 # pixels logiques
//! hauteur = 1030
//! echelle = 1.0                  # facultatif (1,0), remplacé par --echelle
//! theme = "sombre"               # facultatif (sombre), remplacé par --theme
//! apercu = false                 # facultatif (ouvert) : l'aperçu fermé au départ
//! animations = false             # facultatif (vrai) : les « Effets d'animation » de Windows
//!                                # coupés : l'image suit le dernier geste, sans la seconde
//!                                # d'horloge qui finit les animations
//! limite_a_plat = 5              # facultatif (100 000) : ce qu'une vue à plat lit au plus
//! everything = true              # facultatif (faux) : une recherche trouve ceux de « fichiers »
//!                                # partout ; sinon, rien hors du dossier montré
//! tailles = { "Photos" = 5242880 } # facultatif, avec « everything » : la taille qu'il sait de ces dossiers
//!                                # de « fichiers » ; les autres montrent leur nombre d'éléments
//! trouves_au_plus = 5            # facultatif : ce que chaque étage d'une recherche rend au plus, son
//!                                # total restant celui de tout ce qu'il trouve
//! recherches_retenues = true     # facultatif (faux) : Everything ne répond pas, et rien ne l'attend
//! sans_everything = "arrete"     # facultatif : il ne répond pas, et « Ici » lit ses sous-dossiers ;
//!                                # "pas_installe", "en_chargement", "hors_index" ou "muet"
//! lien = "allume"                # facultatif : « Ouvrir les dossiers de Windows dans Récif » se montre dans les
//!                                # réglages, dans cet état ; "eteint", "en_partie" ou "sans_porte"
//! lien_en_panne = true           # facultatif (faux) : ni lui, ni les autres réglages ne se changent
//! # facultatif : où en est la mise à jour : « pas_encore », « a_jour », « cherche », « telecharge », « prete », « echange »,
//! # « refusee », « hors_ligne », « sans_ecriture » ou « disque_plein ». Facultatifs : version (« 0.9.0 »), et minutes, celles
//! # de la dernière recherche avant 10 h UTC, le jour du rendu
//! mise_a_jour = { etat = "prete", version = "0.9.0", minutes = 5 }
//! licences = "# Licences"        # facultatif : le Markdown que « À propos » propose de lire
//! # facultatif : le texte d'un `reglages.toml`, lu comme le vrai, mauvaises valeurs comprises, et jamais écrit
//! reglages = """
//! voir_caches = true
//! """
//! origine = true                 # facultatif (faux) : sans les réglages communs (outils/rendus/reglages/communs.toml)
//! depart_absent = true           # facultatif (faux) : le dossier au démarrage des réglages n'existe plus
//! assistants = ["codex"]         # facultatif (les deux) : ceux qui sont allumés dans les réglages
//! installes = ["claude_code"]    # facultatif (les deux) : ceux que ce PC a
//! sans_vscode = true             # facultatif (faux) : VS Code n'est pas sur ce PC
//! sans_terminal = true           # facultatif (faux) : ni Windows Terminal ; « installes » reste à vider
//! soundboard = true              # facultatif (faux) : l'appli de soundboard est sur ce PC
//! relectures_retenues = true     # facultatif (faux) : les résultats qu'un geste relit attendent « relus »
//! disques = 8                    # facultatif (3) : C:, D: et E:, puis d'autres ; 1 : le seul C:
//! sans_adb = true                # facultatif (faux) : ce PC n'a rien pour joindre un téléphone
//! operations = "reelles"         # facultatif (simulees) : le vrai moteur de Windows, dans le seul
//!                                # dossier d'essai ; refusé hors de `cargo test`. "retenues" :
//!                                # simulées, elles restent en cours jusqu'à la fin du rendu
//! # « nom/ » = dossier ; « nom:octets » = fichier de cette taille ; chemins relatifs, « / » permis ;
//! # « nom:octets@30 » : modifié 30 secondes après la date fixe (« @-30 » : avant)
//! fichiers = ["Photos/", "photo.jpg:1153434", "Photos/vacances.jpg:52000"]
//! etiquettes = { "Photos" = "vert" } # l'étiquette de ces éléments du dossier d'essai, par leur chemin
//! series = [{ nom = "img#.jpg:52000", combien = 10000 }] # facultatif : autant de fichiers de plus, « # » étant leur
//!                                # numéro, de 1, aux chiffres alignés
//! caches = ["Photos"]            # ceux de « fichiers » qui sont cachés, par leur seul chemin
//! en_ligne = ["plan.pdf"]        # de même, ceux dont le contenu est encore dans le nuage
//! # de vrais fichiers copiés dans le dossier d'essai (voir `medias.rs`)
//! medias = [{ nom = "photo.jpg", source = "medias/photo.jpg" }]
//! # la première fenêtre, comme dans `etat.json` (sans elle, un onglet sur le dossier d'essai) :
//! # chemins relatifs à lui, « . » pour lui-même ; absents, ils gardent leur onglet
//! session = [{ double = true, second_actif = true, rangees = [
//!   { onglets = ["Photos", "."], actif = 1 }, { onglets = ["Absent"] }] }]
//! # ce que réunissent les pages « projets » et « jeux » : « nom/ » = dossier, « nom » = fichier, depuis le
//! # dossier d'essai, où ils peuvent manquer, ou sur un partage, qui ne répond jamais ; un onglet de
//! # « session » en montre une par { page = "projets" }
//! pages = { projets = ["Photos/", "Parti/", "\\\\nas\\films/"] }
//! # d'autres pages, dans cet ordre ; pictogrammes et couleurs : `recif_core::pages::{Picto, Couleur}`
//! pages_creees = [{ nom = "Musique", picto = "music", couleur = "musique", elements = ["Photos/"] }]
//! # ce que trouve la recherche des jeux ; facultatifs : magasin (« steam », « epic », « xbox », « gog », « ea »,
//! # « ubisoft »), jaquette, programme, a_mettre_a_jour, masque et sauvegardes (leur dossier est choisi)
//! jeux_trouves = [{ nom = "Le phare", dossier = "Jeux/Phare/", jaquette = "Jaquettes/phare.png" }]
//! sauvegardes_choisies = ["Travaux/"] # des jeux de « pages », ajoutés à la main, dont ce dossier est choisi
//! recherche_de_jeux_retenue = true # facultatif (faux) : elle ne finit pas
//! muet = "Photos"            # un dossier dont la lecture ne finit pas avant « repond »
//! # ce qui est à la corbeille, que montre un onglet { page = "corbeille" } ; un disque par lettre. Facultatifs :
//! # octets, minutes (avant la date fixe), media (un de « medias », dont il prend le contenu)
//! corbeille = [{ origine = "C:/Photos/plage.jpg", octets = 52000, minutes = 5 }, { origine = "D:/Vieux/" }]
//! corbeilles_muettes = ["E:/"] # des disques de plus, dont la corbeille ne répond pas
//! # ce que montre un onglet { page = "recents" }, tous présents. Facultatifs : minutes (avant 10 h du jour du rendu),
//! # non_verifie (son disque ne dit rien)
//! recents = [{ chemin = "C:/Photos/plage.jpg", minutes = 5 }, { chemin = "//nas/films/", non_verifie = true }]
//! # les hôtes de la section « Ailleurs », en mémoire : un serveur, ou un téléphone s'il a une « serie ». Facultatifs :
//! # aussi (ses autres alias), fichiers et series (comme plus haut, depuis sa racine), contenus ([chemin, élément du dossier d'essai
//! # qu'il copie]), liens ([chemin, cible]), libre (octets), muet
//! # (il ne répond jamais), panne (il refuse : un nom de `recif_core::distant::Panne`), coupe (sa première liste se coupe
//! # après tant d'éléments). Un onglet de « session » y est par { ailleurs = { serveur = "alpha", chemin = "/srv" } }
//! # conteneurs, docker_panne, action_ratee, actions_retenues, sudo : son Docker (`HoteDuRendu`)
//! hotes = [{ nom = "alpha", aussi = ["atelier"], fichiers = ["srv/jeux/", "srv/notes.md:1200"], libre = 42949672960 },
//!   { nom = "Téléphone d'essai", serie = "SERIE-1", fichiers = ["sdcard/DCIM/"] }]
//! fichier_des_serveurs = "notes.txt" # facultatif : un élément du dossier d'essai, qui tient lieu de ~/.ssh/config
//! gestes = [
//!   { choisir = "photo.jpg" },                      # comme un clic sur la ligne
//!   { ajouter = "notes.txt" },                       # Ctrl+clic
//!   { ajouter = "Photos", aussitot = true },         # dans le même tour de boucle que le geste
//!                                                    # précédent (aussi « choisir »)
//!   { touche = "F2", ctrl = false, maj = false, alt = false },
//!   { touche = "Tab", aussitot = true },             # dans le même tour que le geste précédent
//!   { touche = "Bas", repetitions = 3 },             # tenue : 3 répétitions avant le relâché
//!   { saisie = "nouveau nom" },
//!   { saisie = "rapport", aussitot = true },         # dans le même tour de boucle que le geste
//!                                                    # précédent, sans attendre le repos
//!   { partout = "nouveau" },                         # ce texte cherché sur tous les disques ; ses
//!                                                    # résultats se choisissent par leur chemin
//!                                                    # depuis le dossier d'essai
//!   { clic = [420.0, 210.0], bouton = "droit" },     # pixels logiques de la fenêtre
//!   { clic = [420.0, 210.0], bouton = "droit", maj = true }, # Maj tenue pendant le clic
//!   { survol = [420.0, 240.0] },
//!   { appui = [420.0, 240.0] },                      # bouton gauche enfoncé, pas relâché ;
//!   { appui = [420.0, 240.0], bouton = "droit" },    # un survol ensuite au-delà du seuil
//!                                                    # (4 px) fait glisser la ligne, ou
//!                                                    # l'onglet, qu'il tient, ou tire un
//!                                                    # rectangle depuis le fond
//!   { appui = [420.0, 240.0], maj = true },          # Maj tenue pendant l'appui
//!   { relache = [900.0, 1100.0] },                   # le bouton gauche relâché là, peut-être hors
//!                                                    # de la fenêtre : un onglet s'y pose
//!   { relache = [420.0, 240.0], bouton = "droit" },  # le droit, tenu par un « appui »
//!   { molette = [420.0, 240.0, -120.0] },            # x, y, puis le pas (négatif : vers le bas)
//!   { molette = [420.0, 240.0, -120.0], maj = true }, # Maj tenue : en largeur
//!   { molette = [420.0, 240.0, 60.0], ctrl = true },  # Ctrl tenu, aussi avec appui et survol
//!   { taille = [800.0, 300.0] },                     # la fenêtre (et l'image) changent de taille
//!   { photo = "etroite.png" },                       # l'image du moment, écrite à côté de celle du
//!                                                    # rendu : plusieurs tailles d'un seul rendu
//!   { attendre = 300 },                              # millisecondes de l'horloge du rendu
//!   { presse_papiers = ["photo.jpg"], coupes = true }, # fichiers du dossier d'essai copiés
//!                                                    # (coupés si coupes = true)
//!   { operation = "Copie de 120 éléments", genre = "copie", part = 0.45, autres = 2 },
//!                                  # la ligne d'une opération en cours depuis plus de 400 ms ;
//!                                  # genre : copie, deplacement ou suppression ; autres : facultatif
//!   { doublons_en_cours = 0.4 },   # la boîte des doublons ouverte montre sa recherche à cette part
//!   { comparaison_en_cours = 0.4 }, # « Comparer tout », allumé, se montre à cette part de ses lectures
//!   { apparait = "Nouveau dossier/" }, # un élément créé dans le dossier d'essai (même format que
//!                                  # « fichiers ») ; le rendu attend que la liste le montre
//!   { disparait = "notes.txt" },   # un élément du dossier d'essai supprimé (un nom, sans
//!                                  # dossier) ; le rendu attend que la liste ne le montre plus,
//!                                  # ou que l'onglet dise son dossier parti
//!   { remplace = ["notes.txt", "b.txt"] }, # un fichier réécrit avec le contenu d'un autre
//!   { renomme = ["Captures", "Captures 2026"] }, # un élément du dossier d'essai renommé sur
//!                                  # le disque (des noms, sans dossier) ; le rendu attend que la
//!                                  # liste montre le nouveau nom, s'il y était
//!   { jonction = ["Lien", "Captures"] }, # une jonction « Lien » créée dans le dossier d'essai,
//!                                  # vers son dossier « Captures » ; le rendu attend que la liste
//!                                  # la montre ; « Captures/Lien », dans un sous-dossier, ne s'attend pas
//!   { montre = "Captures 2026" },  # le rendu attend que l'onglet montré soit sur un dossier de
//!                                  # ce nom (le dossier montré renommé, que suit la
//!                                  # surveillance ; une jonction renommée, suivie au retour sur
//!                                  # la fenêtre)
//!   { active = false },            # la fenêtre devient inactive (l'utilisateur est dans une
//!                                  # autre appli) ; true : elle redevient active et reprend le
//!                                  # clavier, comme au `WM_SETFOCUS` de Windows
//!   { souris = "precedent" },      # le bouton Précédent (ou « suivant ») de la souris,
//!                                  # au point du dernier `survol`
//!   { range = ["projets", "Photos/"] }, # un élément s'ajoute à cette page, comme dans « pages »
//!   { fenetre = "autre" },         # une seconde fenêtre s'ouvre sur le dossier d'essai, et les gestes
//!                                  # suivants vont à elle ; « premiere », de nouveau à la première ;
//!                                  # « fermee », la seconde se ferme (« partante » : elle
//!                                  # attend encore sa vidéo) ; « rouverte », celle des
//!                                  # gestes se cache, puis resert sur le dossier d'essai.
//!                                  # Un onglet lâché dehors ouvre aussi « autre »
//!   { office = "echec" },            # ce que l'hôte Office dirait du document (aussi « montre », « retire » ; « aucun » : pas d'Office)
//!   { lecteur = "rien_a_lire" },   # ce que le lecteur de vidéo dirait du fichier : ni image, ni
//!                                  # son ; ou « illisible », « absent »
//!   { position = [2.0, 4.0] },     # où en est ce qu'il lit, et sa durée, en secondes
//!   { video_sans_fenetre = true }, # la fenêtre enfant où la vidéo se dessinerait ne naît pas
//!   { suspendre = true },          # la fenêtre se cache (Ctrl+W du dernier onglet) : ce qu'elle
//!                                  # laisse à sa prochaine ouverture (aussi « aussitot »)
//!   { archive = "mot_de_passe" }, # ce que dira la prochaine archive menée : il lui faut une réponse
//!                                  # (« mot_de_passe », « mot_de_passe_faux », « mot_de_passe_douteux », « taux », « nuage »), ou
//!                                  # « liens » ou « copies » : extraite, mais il en manque, ou
//!                                  # « trop_grande » : créée, mais Récif ne saura pas l'extraire
//!   { action = "extraire" },       # « Extraire ici » sur ce qui est choisi, comme au menu ; ou « compresser » ;
//!                                  # après { touche = "Menu" } sur un conteneur ou un projet : « journaux »,
//!                                  # « demarrer », « arreter » ou « redemarrer »
//!   { avis = "Annulé : le renommage de « \u2068notes.txt\u2069 »." },
//!                                  # un avis dans la barre d'état ; un nom cité entre les
//!                                  # isolats U+2068 et U+2069 (`citation::citer`)
//!   { manque = "1 élément copié…", manquants = [["d/a.txt", "Ce lieu en refuse l'accès."]] },
//!                                  # l'avis gardé d'une copie où il manque quelque chose, et sa liste ; « cartes/ » : tout un dossier
//!   { lancements_en_panne = true }, # les lancements du fictif (F12, Alt+Entrée…) échouent :
//!                                  # leur avis se montre, et la fenêtre d'un onglet lâché
//!                                  # dehors ne naît pas ; false : ils partent de nouveau
//!   { repond = true },             # le dossier « muet » se lit enfin
//!   { ne_repond_plus = "Photos" }, # ce dossier, sur un partage muet, ne se lit plus : F5 le constate
//!   { se_tait = "alpha" },         # ce serveur ne répond plus, et le rendu ne l'attend plus
//!   { docker = "alpha" },          # un clic sur la ligne « Docker » de ce serveur
//!   { theme = "clair" },          # les applis de Windows passent en clair (ou « sombre »)
//!   { relus = true },              # les relectures retenues reviennent ; false : trop tard, sans avoir
//!                                  # rien lu
//!   { everything_lance = true },   # Everything, que « Lancer Everything » lance, répond ; false : il ne
//!                                  # s'est pas lancé
//!   { menu_de_windows = "delete", maj = true },
//!                                  # le prochain menu de Windows du fictif y choisit ce verbe
//!                                  # (rename, delete, cut, copy, paste ; Maj tenue si maj), ou
//!                                  # « rien », « fait » (Windows a exécuté l'entrée), « rate »
//!                                  # (l'entrée « Entrée d'essai » a échoué : panne simulée)
//!   { cible_depot = [420.0, 210.0] }, # un glissé de fichiers survole ce point (pixels logiques)
//!                                  # sans être déposé : ce qui le recevrait prend l'aspect du
//!                                  # dessin E. Un fichier d'un autre disque, sans touche : une
//!                                  # copie ; refusée ou hors de toute cible, le rendu échoue
//!   { depot = [420.0, 210.0] },    # le même glissé, déposé là (le vrai hôte, sans OLE) ;
//!   { depot_droit = [420.0, 210.0] }, # au bouton droit : son menu s'ouvre
//!   { lache = [420.0, 210.0], ctrl = true }, # le prochain glisser parti de la fenêtre y sera
//!                                  # lâché, ces touches tenues (ctrl, maj)
//! ]
//! ```
//!
//! Une clé inconnue, une touche ou un bouton inconnus sont refusés à la lecture.

mod corbeille;
mod elements;
mod hotes;
mod jeux;
mod lecture;
mod mise_a_jour;
mod pages;
mod recents;
mod reglages;
mod session;
#[cfg(test)]
mod tests;
mod touches;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use slint::platform::PointerEventButton;

use recif_apercu::office::EvenementOffice;
use recif_apercu::video::EvenementLecteur;
use recif_core::session::FenetreRetenue;
use recif_sys::chrome::Sens;
use recif_sys::menu_windows::Choix;
use recif_sys::operations::BilanDArchive;
use recif_ui::ActionUi;

use super::medias::MediaLu;
use crate::actions::chantier::{AvisDeManque, GenreOperation};
use crate::liaison::depot::Lache;
use corbeille::JeteDuRendu;
pub use elements::Element;
use elements::element;
pub(super) use elements::relatif;
use hotes::HoteDuRendu;
pub use jeux::JeuDuRendu;
use lecture::GesteLu;
use mise_a_jour::MiseAJourDuRendu;
pub use pages::{PageCreee, element_de, page_de};
use recents::RecentDuRendu;
pub use reglages::{AssistantDuRendu, Lien, OperationsDuRendu, SansEverything, Theme, assistants};
pub use session::dans;

/// Un rendu à faire.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// La taille de la fenêtre, en pixels logiques ; l'image fait `round(taille × échelle)`.
    pub largeur: f32,
    pub hauteur: f32,
    #[serde(default = "echelle_par_defaut")]
    pub echelle: f32,
    #[serde(default)]
    pub theme: Theme,
    /// Les éléments du dossier d'essai (voir [`Scenario::elements`]).
    #[serde(default)]
    pub fichiers: Vec<String>,
    /// D'autres, trop nombreux pour s'écrire un par un.
    #[serde(default)]
    pub series: Vec<Serie>,
    /// Ceux d'entre eux qui sont cachés (sans leur « / » ni leur taille).
    #[serde(default)]
    pub caches: Vec<String>,
    /// De même, ceux dont le contenu est encore dans le nuage.
    #[serde(default)]
    pub en_ligne: Vec<String>,
    /// Le nom de la couleur que portent ces éléments, par leur chemin (voir [`Scenario::etiquetes`]).
    #[serde(default)]
    pub etiquettes: BTreeMap<String, String>,
    /// De vrais fichiers copiés dans le dossier d'essai (`medias`, R288).
    #[serde(default)]
    pub medias: Vec<MediaLu>,
    /// L'aperçu ouvert au départ (vrai par défaut, comme `Etat::default()`) ; les rendus du
    /// plan 2 le ferment pour garder leur mise en page (R263).
    #[serde(default = "vrai")]
    pub apercu: bool,
    /// Windows anime ses fenêtres (R665).
    #[serde(default = "vrai")]
    pub animations: bool,
    /// Ce qu'une vue à plat lit au plus, si c'est moins que la vraie limite.
    pub limite_a_plat: Option<usize>,
    /// Everything connaît les `fichiers`.
    #[serde(default)]
    pub everything: bool,
    /// La taille qu'il connaît de ces dossiers, par leur chemin.
    #[serde(default)]
    pub tailles: BTreeMap<String, u64>,
    /// Ce qu'un étage d'une recherche rend au plus, comme les 10 000 d'Everything.
    pub trouves_au_plus: Option<usize>,
    /// Les recherches restent sans réponse ; le rendu ne les attend pas.
    #[serde(default)]
    pub recherches_retenues: bool,
    /// Everything ne répond pas, jusqu'à [`Geste::EverythingLance`].
    pub sans_everything: Option<SansEverything>,
    /// L'interrupteur « Ouvrir les dossiers de Windows dans Récif », tel que le registre le dirait.
    pub lien: Option<Lien>,
    #[serde(default)]
    pub lien_en_panne: bool,
    /// Où en est la mise à jour ; sans elle, ce Récif n'en a pas.
    pub mise_a_jour: Option<MiseAJourDuRendu>,
    /// Le texte des licences que Récif porterait.
    pub licences: Option<String>,
    /// Les assistants allumés, s'ils ne le sont pas tous.
    pub assistants: Option<Vec<AssistantDuRendu>>,
    /// Ceux que ce PC a, s'il ne les a pas tous.
    pub installes: Option<Vec<AssistantDuRendu>>,
    /// VS Code n'est pas sur ce PC.
    #[serde(default)]
    pub sans_vscode: bool,
    /// Windows Terminal n'est pas sur ce PC.
    #[serde(default)]
    pub sans_terminal: bool,
    /// L'appli de soundboard est sur ce PC.
    #[serde(default)]
    pub soundboard: bool,
    /// Les relectures de résultats attendent [`Geste::Relus`].
    #[serde(default)]
    pub relectures_retenues: bool,
    /// Le texte d'un `reglages.toml`, par-dessus les réglages communs à tous les rendus.
    pub reglages: Option<String>,
    /// Sans les réglages communs : ce que voit qui n'a encore rien réglé.
    #[serde(default)]
    pub origine: bool,
    /// Le dossier au démarrage des réglages n'existe plus ; sinon, il est là, quoi qu'ait ce PC.
    #[serde(default)]
    pub depart_absent: bool,
    /// Le nombre de disques, s'il n'en faut pas les trois de l'extérieur fictif.
    pub disques: Option<usize>,
    /// Ce PC n'a pas `adb.exe`.
    #[serde(default)]
    pub sans_adb: bool,
    /// Les opérations sur les fichiers se font pour de vrai, dans le seul dossier d'essai.
    #[serde(default)]
    pub operations: OperationsDuRendu,
    /// Voir [`Scenario::depart`].
    #[serde(default)]
    pub session: Vec<FenetreRetenue>,
    /// Les éléments des pages, par le nom de celles-ci (voir [`page_de`] et [`element_de`]).
    #[serde(default)]
    pub pages: BTreeMap<String, Vec<String>>,
    /// Celles qui suivent « Projets » et « Jeux » dans la barre.
    #[serde(default)]
    pub pages_creees: Vec<PageCreee>,
    /// Ceux que la recherche des jeux trouve.
    #[serde(default)]
    pub jeux_trouves: Vec<JeuDuRendu>,
    /// Ceux de la page « jeux », ajoutés à la main, dont le dossier des sauvegardes est choisi.
    #[serde(default)]
    pub sauvegardes_choisies: Vec<String>,
    /// Elle ne finit pas ; le rendu ne l'attend pas.
    #[serde(default)]
    pub recherche_de_jeux_retenue: bool,
    pub muet: Option<PathBuf>,
    /// Ce qui est à la corbeille.
    #[serde(default)]
    pub corbeille: Vec<JeteDuRendu>,
    /// Les disques, « E:/ », dont la corbeille ne répond pas ; le rendu ne les attend pas.
    #[serde(default)]
    pub corbeilles_muettes: Vec<String>,
    /// Ce que Récif a ouvert.
    #[serde(default)]
    pub recents: Vec<RecentDuRendu>,
    /// Les serveurs et les téléphones.
    #[serde(default)]
    pub hotes: Vec<HoteDuRendu>,
    /// Chemins UNC des partages fictifs de la section Ailleurs.
    #[serde(default)]
    pub partages: Vec<String>,
    /// Un élément du dossier d'essai, qui tient lieu du fichier où les serveurs se nomment ; sans lui, il n'existe pas.
    pub fichier_des_serveurs: Option<String>,
    /// Le chemin qui s'écrit à la place de celui du dossier d'essai.
    pub montre: Option<PathBuf>,
    #[serde(default)]
    pub gestes: Vec<Geste>,
}

/// Des éléments au même nom, à leur numéro près, mis à la place de « # ».
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Serie {
    pub nom: String,
    pub combien: usize,
}

fn echelle_par_defaut() -> f32 {
    1.0
}

fn vrai() -> bool {
    true
}

impl Scenario {
    /// Lit et vérifie un scénario ; l'erreur dit ce qui ne va pas (clé, touche, taille…).
    pub fn lire(texte: &str) -> Result<Self, String> {
        let scenario: Scenario = toml::from_str(texte).map_err(|e| e.to_string())?;
        scenario.verifier()?;
        Ok(scenario)
    }

    /// Vrai si la taille et l'échelle font une image, et si chaque élément se lit.
    fn verifier(&self) -> Result<(), String> {
        for (nom, valeur) in [
            ("largeur", self.largeur),
            ("hauteur", self.hauteur),
            ("echelle", self.echelle),
        ] {
            if !(valeur.is_finite() && valeur > 0.0) {
                return Err(format!("{nom} = {valeur} : un nombre positif est attendu"));
            }
        }
        self.verifier_la_session()?;
        self.verifier_les_pages()?;
        self.verifier_la_corbeille()?;
        self.verifier_les_recents()?;
        self.verifier_les_hotes()?;
        self.etiquetes()?;
        self.elements().map(drop)
    }

    /// La taille de l'image, en pixels physiques.
    pub fn taille_image(&self) -> (u32, u32) {
        let physique = |l: f32| (l * self.echelle).round().max(1.0) as u32;
        (physique(self.largeur), physique(self.hauteur))
    }
}

/// La fenêtre à qui vont les gestes (voir [`Geste::Fenetre`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Quelle {
    Premiere,
    Autre,
    /// La seconde se ferme ; ils reviennent à la première.
    Fermee,
    /// De même, mais la seconde vit encore, cachée : sa vidéo ou son document la retient.
    Partante,
    /// La même, cachée puis resservie sur le dossier d'essai.
    Rouverte,
}

/// Un bouton de la souris enfoncé à cette place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Appui {
    pub x: f32,
    pub y: f32,
    pub bouton: PointerEventButton,
    pub maj: bool,
    pub ctrl: bool,
}

/// Un geste fait sur la fenêtre hors écran avant l'image.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "GesteLu")]
pub enum Geste {
    /// Comme un clic sur la ligne de ce nom. `aussitot` : sans laisser la boucle tourner depuis
    /// le geste précédent (un choix qui change avant l'ouverture d'un menu de Windows demandé).
    Choisir { nom: String, aussitot: bool },
    /// Comme un Ctrl+clic sur la ligne de ce nom ; `aussitot` comme pour `Choisir`.
    Ajouter { nom: String, aussitot: bool },
    /// Une touche (son texte pour Slint), avec ses modificateurs.
    Touche {
        texte: char,
        ctrl: bool,
        maj: bool,
        alt: bool,
        /// Tenue : autant de répétitions du clavier entre l'appui et le relâché.
        repetitions: u32,
        /// Comme pour `Choisir`.
        aussitot: bool,
    },
    /// Du texte tapé, caractère par caractère. `aussitot` : sans laisser la boucle tourner
    /// depuis le geste précédent, comme une frappe qui suit un clic dans le même tour.
    Saisie { texte: String, aussitot: bool },
    /// Ce texte cherché dans « Partout ».
    Partout(String),
    /// Un clic à cette place (pixels logiques de la fenêtre), Maj tenue ou non.
    Clic {
        x: f32,
        y: f32,
        bouton: PointerEventButton,
        maj: bool,
    },
    /// La souris amenée à cette place, Ctrl tenu ou non.
    Survol { x: f32, y: f32, ctrl: bool },
    /// La souris amenée à cette place, ce bouton (le gauche par défaut) enfoncé et pas relâché
    /// (l'état « appui » d'un bouton ; un `survol` ensuite fait glisser une ligne au-delà du
    /// seuil, ou tire un rectangle), Maj et Ctrl tenues ou non pendant l'appui.
    Appui(Appui),
    /// Le bouton relâché à cette place, qui peut être hors de la fenêtre.
    Relache {
        x: f32,
        y: f32,
        bouton: PointerEventButton,
    },
    /// La molette tournée de `pas` pixels logiques à cette place (négatif : vers le bas), Maj et Ctrl
    /// tenues ou non.
    Molette {
        x: f32,
        y: f32,
        pas: f32,
        maj: bool,
        ctrl: bool,
    },
    /// La fenêtre, et l'image, prennent cette taille (pixels logiques).
    Taille { largeur: f32, hauteur: f32 },
    /// L'image du moment, animations finies, écrite sous ce nom à côté de celle du rendu.
    Photo(String),
    /// L'horloge du rendu avance d'autant.
    Attendre(Duration),
    /// Le presse-papiers (fictif) reçoit ces éléments du dossier d'essai, copiés ou coupés,
    /// comme si une autre appli les y avait posés.
    PressePapiers { chemins: Vec<PathBuf>, coupes: bool },
    /// La ligne d'une opération en cours depuis plus de 400 ms (dessin D), faite de `part`
    /// (0 à 1), suivie de `autres` opérations.
    Operation {
        libelle: String,
        genre: GenreOperation,
        part: f32,
        autres: usize,
    },
    /// Un élément créé dans le dossier d'essai, à la date fixe, comme par un autre programme :
    /// la surveillance l'apporte à la liste. Les opérations du rendu sont simulées et ne créent
    /// rien ; ce geste montre ce qu'une vraie création aurait apporté.
    Apparait(Element),
    /// Un élément du dossier d'essai supprimé, comme par un autre programme : la surveillance
    /// le retire de la liste.
    Disparait(String),
    /// L'élément `nom` du dossier d'essai renommé `en` sur le disque, comme par un autre
    /// programme. S'il est dans la liste, le rendu attend qu'elle montre son nouveau nom. Le
    /// dossier montré lui-même, la surveillance le suit (R242 à R244) ; une jonction montrée,
    /// seule la vérification de son chemin au retour sur la fenêtre (R233, R239) : l'onglet y
    /// prend le chemin réel. [`Geste::Montre`] attend l'un ou l'autre.
    Renomme { nom: String, en: String },
    /// Le fichier `nom` du dossier d'essai réécrit sur le disque avec le contenu de `par`, un
    /// autre de ses fichiers, comme par un autre programme : le rendu attend que la liste montre
    /// sa nouvelle taille.
    Remplace { nom: String, par: String },
    /// La jonction `nom` créée dans le dossier d'essai, vers son dossier `cible`, comme par un
    /// autre programme : le rendu attend que la liste la montre.
    Jonction { nom: String, cible: String },
    /// Le rendu attend que l'onglet montré soit sur un dossier de ce nom.
    Montre(String),
    /// La fenêtre devient inactive (faux) ou le redevient (vrai), comme quand l'utilisateur
    /// passe dans une autre appli puis revient.
    Active(bool),
    /// Le bouton Précédent ou Suivant de la souris, comme la procédure de la fenêtre le rend, au
    /// point du dernier `survol`.
    Souris(Sens),
    /// Les gestes suivants vont à une autre fenêtre.
    Fenetre(Quelle),
    /// L'hôte Office, que le fictif n'a pas, annonce ceci du document montré.
    Office(EvenementOffice),
    /// Le lecteur de vidéo, que le fictif n'a pas, annonce ceci du fichier montré.
    Lecteur(EvenementLecteur),
    /// La fenêtre enfant d'une vidéo ne pourra pas naître (vrai), ou il n'y en a pas besoin (faux).
    VideoSansFenetre(bool),
    /// La fenêtre se cache : ses onglets sont suspendus. `aussitot` comme pour `Choisir`.
    Suspendre { aussitot: bool },
    /// Ce que la prochaine archive menée par le fictif dira d'elle.
    Archive(BilanDArchive),
    /// Cette action, sur ce qui est choisi, sans passer par un menu.
    Action(ActionUi),
    /// Un avis dans la barre d'état, comme une action en dirait un.
    Avis(String),
    /// L'avis gardé d'une copie où il manque quelque chose.
    Manque(AvisDeManque),
    /// La recherche des doublons de la boîte ouverte, finie, se montre au milieu de ses lectures : cette part en est
    /// faite, de 0 à 1.
    DoublonsEnCours(f64),
    /// « Comparer tout », fini, se montre au milieu de ses lectures : cette part en est faite, de 0 à 1.
    ComparaisonEnCours(f64),
    /// Les lancements du fictif (Claude Code, terminal, VS Code, propriétés, Ouvrir avec)
    /// échouent (vrai) ou partent de nouveau (faux) : l'avis d'un lancement raté se montre.
    LancementsEnPanne(bool),
    /// Un élément s'ajoute à une page (voir [`page_de`] et [`element_de`]).
    Range { page: String, element: String },
    /// Le dossier `muet` répond enfin.
    Repond,
    /// Ce dossier ne répond plus : ses prochaines lectures restent sans réponse.
    NeRepondPlus(PathBuf),
    /// L'hôte de ce nom ne répond plus.
    SeTait(String),
    /// Un clic sur la ligne « Docker » de ce serveur, dans la barre latérale.
    Docker(String),
    /// Les applis de Windows passent dans ce thème.
    Theme(Theme),
    /// Les relectures retenues reviennent, faites (vrai) ou leur délai passé (faux).
    Relus(bool),
    /// Le lancement d'Everything demandé finit ; vrai : il répond.
    EverythingLance(bool),
    /// Ce que le prochain menu de Windows du fictif rendra (une fois).
    MenuDeWindows(Choix),
    /// Un glissé de fichiers survole ce point (pixels logiques de la fenêtre), sans dépôt : la
    /// cible prend son aspect par le vrai hôte de la cible OLE, sans OLE.
    CibleDepot { x: f32, y: f32 },
    /// Le même glissé, déposé à ce point, au bouton droit si `droit` (son menu s'ouvre).
    Depot { x: f32, y: f32, droit: bool },
    /// Où le prochain glisser parti de la fenêtre sera lâché (une fois).
    Lache(Lache),
}

impl Geste {
    /// Vrai si le geste suit le précédent dans le même tour de boucle, sans pompe ni dessin
    /// entre eux.
    pub fn aussitot(&self) -> bool {
        matches!(
            self,
            Geste::Touche { aussitot: true, .. }
                | Geste::Saisie { aussitot: true, .. }
                | Geste::Choisir { aussitot: true, .. }
                | Geste::Ajouter { aussitot: true, .. }
                | Geste::Suspendre { aussitot: true }
        )
    }
}
