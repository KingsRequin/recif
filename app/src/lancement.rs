//! La ligne de commande de `recif.exe` (conception, 6.9) :
//!
//! - `recif.exe [chemin]` ouvre une fenêtre sur le chemin ; sans chemin, celles de la session en
//!   attente, sinon une sur le dossier de démarrage ;
//! - `recif.exe --fond` démarre l'instance sans rien montrer (clé `Run` de la session) ;
//! - `recif.exe --quit` arrête l'instance qui tourne ;
//! - `recif.exe --essai-defilement <dossier> [--vue details|miniatures|compacte] [--taille <px>]
//!   [--place x,y,largeur,hauteur]` mesure la fluidité du défilement et les changements de vue
//!   (`essai`) hors de l'instance unique, puis sort ;
//! - `recif.exe --essai-recherche <dossier> <texte> [--place x,y,largeur,hauteur]` mesure la recherche
//!   de ce texte, tapé lettre par lettre (`essai::recherche`), de même ;
//! - `recif.exe --essai-lot <dossier> [--place x,y,largeur,hauteur] [--masquee]` déplace 10 000 fichiers
//!   fabriqués dans ce dossier, annule, et dit chaque arrêt de l'interface (`essai::lot`), de même ;
//! - `recif.exe --essai-page <projets|jeux> [--place x,y,largeur,hauteur]` mesure cette page (`essai::page`),
//!   de même ;
//! - `recif.exe --essai-outils <lot|archives|doublons|etiquettes>` mesure le moteur de cet outil sur des fichiers
//!   fabriqués dans le dossier temporaire (`essai::outils`), sans fenêtre et hors de l'instance unique, puis sort ;
//! - `recif.exe --essai-win-e` écoute Win+E pendant une minute et mesure ce qu'il ouvre (`essai::win_e`), hors de
//!   l'instance unique, sans rien écrire au registre, puis sort ;
//! - `recif.exe --rendu <scénario.toml> --sortie <image.png> [--echelle 1|1.5]
//!   [--theme sombre|clair]` rend l'interface dans une image, sans fenêtre (`rendu`), hors de
//!   l'instance unique, puis sort ;
//! - `recif.exe --essai-fenetre --place x,y,largeur,hauteur [--dossier <chemin>]
//!   [--second <chemin>] [--choisir <nom>] [--apercu oui|non] [--instance <nom>]
//!   [--rafale <nombre> [--cadence <ms>]] [--regle <secondes>]` montre une fenêtre d'essai, hors de
//!   l'instance unique, jamais activée, pour les captures ([`essai_fenetre`]).
//!
//! - `recif.exe --poser …` pose une autre version de Récif, ou remet celle d'avant (`maj::Travail`), et
//!   `recif.exe --sait-poser` sort aussitôt, content : il démarre.
//!
//! Une autre option (`--help`, `-h`, `/?`) sort en erreur sans rien ouvrir (R2732) : un chemin qui commence par un tiret s'écrit
//! avec son dossier (`.\-notes`).
//!
//! Ce qu'en fait l'instance : `vie`.

mod essai_defilement;
mod essai_fenetre;

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use recif_core::chemin::normaliser_saisie;
use recif_core::pages::IdPage;
use recif_core::place::Rect;
use recif_core::vues::Vue;

use crate::essai::outils::Outil;
use crate::maj::{POSER, Travail};
use crate::rendu::Theme;
use crate::vie::nom::fichier_du_journal;
use essai_defilement::OptionsEssaiDefilement;
pub use essai_fenetre::EssaiFenetre;
use essai_fenetre::{OptionsEssaiFenetre, place_donnee};

/// Ce que demande la ligne de commande.
#[derive(Debug, Clone, PartialEq)]
pub enum Lancement {
    /// `--fond` : l'instance, sans fenêtre.
    Fond,
    /// `--quit` : arrêter l'instance qui tourne.
    Quitter,
    /// `--essai-defilement <dossier>` : l'essai de fluidité sur ce dossier (chemin absolu). Il ne
    /// prend pas la main de l'instance unique : l'instance installée, qui tourne en fond,
    /// n'en sait rien. Avec `place` (`--place`, en pixels physiques du bureau virtuel), sa fenêtre
    /// s'y pose et ne s'active jamais, comme la fenêtre d'essai. Avec `vue`, le dossier s'y montre.
    EssaiDefilement {
        dossier: PathBuf,
        place: Option<Rect>,
        vue: Option<Vue>,
    },
    /// `--essai-recherche <dossier> <texte>` : l'essai de recherche, avec les mêmes règles.
    EssaiRecherche {
        dossier: PathBuf,
        texte: String,
        place: Option<Rect>,
    },
    /// `--essai-lot <dossier>` : l'essai d'un gros lot dans un dossier qu'il fabrique là, avec les mêmes
    /// règles. `masquee` (`--masquee`) : rien n'en paraît à l'écran.
    EssaiLot {
        dossier: PathBuf,
        place: Option<Rect>,
        masquee: bool,
    },
    /// `--essai-page <projets|jeux>` : l'essai de cette page, avec les mêmes règles.
    EssaiPage { page: IdPage, place: Option<Rect> },
    /// `--essai-outils <outil>` : la mesure de cet outil, sans fenêtre.
    EssaiOutils(Outil),
    /// `--essai-win-e` : l'essai de Win+E avec le vrai clavier. Ses fenêtres prennent le premier plan : c'est ce
    /// qu'il mesure.
    EssaiWinE,
    /// `--rendu` : le scénario rendu dans l'image `sortie` (chemins absolus), sans fenêtre et
    /// hors de l'instance unique ; l'échelle et le thème remplacent ceux du scénario.
    Rendu {
        scenario: PathBuf,
        sortie: PathBuf,
        echelle: Option<f32>,
        theme: Option<Theme>,
    },
    /// `--rendu` mal écrit (fichier ou valeur manquants ou illisibles) : il sort en erreur, pour
    /// la raison donnée, sans rien ouvrir. Retombé sur une fenêtre, il la montrerait à l'écran.
    RenduImpossible(String),
    /// `--essai-fenetre` : la fenêtre d'essai, hors de l'instance unique (R325).
    EssaiFenetre(EssaiFenetre),
    /// `--essai-fenetre`, `--essai-recherche`, `--essai-lot`, `--essai-page` ou `--essai-outils` mal écrit : il sort en erreur,
    /// pour la raison donnée, sans fenêtre.
    /// Retombé sur une fenêtre ordinaire, il passerait sa demande à l'instance installée.
    EssaiFenetreImpossible(String),
    /// `--poser` : le veilleur d'une mise à jour, hors de l'instance unique et sans fenêtre.
    Poser(Travail),
    /// Une option que Récif n'a pas : il sort en erreur, sans rien ouvrir ni rien demander à l'instance qui tourne.
    OptionInconnue(String),
    /// Une fenêtre sur ce chemin absolu ; sans chemin, la session en attente, sinon le dossier de
    /// démarrage.
    Ouvrir(Option<PathBuf>),
}

impl Lancement {
    /// Le journal du lancement, dans `%APPDATA%\Recif` : les essais, le rendu et une instance d'un
    /// autre nom que l'installée ont le leur, pour ne pas faire tourner le sien, qu'elle écrit en même
    /// temps.
    pub fn nom_du_journal(&self, instance: &str) -> String {
        match self {
            Self::EssaiDefilement { .. }
            | Self::EssaiRecherche { .. }
            | Self::EssaiLot { .. }
            | Self::EssaiPage { .. }
            | Self::EssaiOutils(_)
            | Self::EssaiWinE
            | Self::OptionInconnue(_) => "recif-essai.log".to_owned(),
            Self::EssaiFenetre(_) | Self::EssaiFenetreImpossible(_) => {
                "recif-essai-fenetre.log".to_owned()
            }
            Self::Poser(_) => "recif-pose.log".to_owned(),
            Self::Rendu { .. } | Self::RenduImpossible(_) => "recif-rendu.log".to_owned(),
            Self::Fond | Self::Quitter | Self::Ouvrir(_) => fichier_du_journal(instance),
        }
    }
}

/// Les options du rendu, lues telles quelles avant d'être vérifiées.
#[derive(Default)]
struct OptionsRendu {
    /// `Some` dès que `--rendu` est là, avec ou sans son fichier.
    scenario: Option<Option<OsString>>,
    sortie: Option<Option<OsString>>,
    echelle: Option<Option<OsString>>,
    theme: Option<Option<OsString>>,
}

impl OptionsRendu {
    /// Le rendu demandé, ou, s'il ne peut pas se faire, [`Lancement::RenduImpossible`] et sa
    /// raison.
    fn lancement(self) -> Lancement {
        self.verifier().unwrap_or_else(Lancement::RenduImpossible)
    }

    fn verifier(self) -> Result<Lancement, String> {
        let echelle = valeur("--echelle", self.echelle)?
            .map(|texte| {
                texte
                    .replace(',', ".")
                    .parse::<f32>()
                    .ok()
                    .filter(|e| e.is_finite() && *e > 0.0)
                    .ok_or_else(|| format!("--echelle {texte} : un nombre positif est attendu"))
            })
            .transpose()?;
        let theme = valeur("--theme", self.theme)?
            .map(|texte| {
                Theme::nomme(&texte)
                    .ok_or_else(|| format!("--theme {texte} : sombre ou clair est attendu"))
            })
            .transpose()?;
        Ok(Lancement::Rendu {
            scenario: fichier("--rendu", self.scenario.flatten())?,
            sortie: fichier("--sortie", self.sortie.flatten())?,
            echelle,
            theme,
        })
    }

    /// Les options du rendu données sans `--rendu`.
    fn orphelines(&self) -> impl Iterator<Item = &'static str> {
        [
            ("--sortie", self.sortie.is_some()),
            ("--echelle", self.echelle.is_some()),
            ("--theme", self.theme.is_some()),
        ]
        .into_iter()
        .filter_map(|(option, donnee)| donnee.then_some(option))
    }
}

/// Lit les arguments (sans le nom de l'exe), et rend aussi les avertissements à écrire au
/// journal, qui n'est pas encore ouvert (son nom dépend du lancement). La première option inconnue, ou `--quit`, l'emporte, puis
/// `--rendu`, puis `--essai-win-e`, `--essai-outils`, `--essai-fenetre`, `--essai-page`, `--essai-lot`,
/// `--essai-recherche`, `--essai-defilement`, `--fond`, puis le premier chemin. Le chemin est
/// normalisé comme une saisie, sans développer ses `%VAR%` (le shell l'a fait : un `%` y est
/// celui d'un nom), puis rendu absolu ici, depuis le dossier du lancement : l'instance qui le
/// reçoit a son propre dossier courant, et ne le retouche plus.
pub fn lire_lancement(arguments: impl IntoIterator<Item = OsString>) -> (Lancement, Vec<String>) {
    let mut avertissements = Vec::new();
    let mut fond = false;
    let mut win_e = false;
    let mut chemin = None;
    let mut essai = None;
    let mut recherche = None;
    let mut lot = None;
    let mut page = None;
    let mut outil = None;
    let mut masquee = false;
    let mut rendu = OptionsRendu::default();
    let mut fenetre = OptionsEssaiFenetre::default();
    let mut defilement = OptionsEssaiDefilement::default();
    let mut arguments = arguments.into_iter().peekable();
    while let Some(argument) = arguments.next() {
        // Le texte ne sert qu'à reconnaître une option : un chemin garde ses unités UTF-16.
        let texte = argument.to_string_lossy().into_owned();
        // La valeur d'une option : l'argument suivant, sauf s'il est lui-même une option
        // (`--rendu --sortie x.png` : le scénario manque, `--sortie` reste une option).
        let mut valeur = || arguments.next_if(|suivant| !est_une_option(suivant));
        match texte.as_str() {
            "--quit" => return (Lancement::Quitter, avertissements),
            POSER => {
                let travail = Travail::lire(arguments);
                let lancement = travail.map_or_else(Lancement::OptionInconnue, Lancement::Poser);
                return (lancement, avertissements);
            }
            "--fond" => fond = true,
            "--essai-win-e" => win_e = true,
            "--essai-defilement" => match valeur().and_then(|d| absolu(&d)) {
                Some(dossier) => essai = Some(dossier),
                None => avertissements.push("--essai-defilement sans dossier : ignoré".into()),
            },
            "--essai-recherche" => {
                let dossier = valeur().and_then(|d| absolu(&d));
                let texte = valeur().map(|t| t.to_string_lossy().into_owned());
                recherche = Some(dossier.zip(texte.filter(|t| !t.trim().is_empty())));
            }
            "--essai-lot" => lot = Some(valeur().and_then(|d| absolu(&d))),
            "--essai-page" => page = Some(valeur().and_then(|nom| page_mesuree(&nom))),
            "--essai-outils" => outil = Some(valeur().and_then(|nom| Outil::nomme(&nom))),
            "--masquee" => masquee = true,
            "--vue" => defilement.vue = Some(valeur()),
            "--taille" => defilement.taille = Some(valeur()),
            "--rendu" => rendu.scenario = Some(valeur()),
            "--sortie" => rendu.sortie = Some(valeur()),
            "--echelle" => rendu.echelle = Some(valeur()),
            "--theme" => rendu.theme = Some(valeur()),
            "--essai-fenetre" => fenetre.demandee = true,
            "--place" => fenetre.place = Some(valeur()),
            "--dossier" => fenetre.dossier = Some(valeur()),
            "--second" => fenetre.second = Some(valeur()),
            "--choisir" => fenetre.choisir = Some(valeur()),
            "--apercu" => fenetre.apercu = Some(valeur()),
            "--instance" => fenetre.instance = Some(valeur()),
            "--rafale" => fenetre.rafale = Some(valeur()),
            "--cadence" => fenetre.cadence = Some(valeur()),
            "--regle" => fenetre.regle = Some(valeur()),
            inconnue if inconnue.starts_with('-') || inconnue.starts_with("/?") => {
                let raison = format!("option inconnue : {inconnue}");
                return (Lancement::OptionInconnue(raison), avertissements);
            }
            _ if chemin.is_none() => chemin = Some(argument),
            _ => {}
        }
    }
    if rendu.scenario.is_some() {
        return (rendu.lancement(), avertissements);
    }
    if win_e {
        return (Lancement::EssaiWinE, avertissements);
    }
    if let Some(outil) = outil {
        let lancement = outil.map_or_else(
            || {
                Lancement::EssaiFenetreImpossible(
                    "--essai-outils : lot, archives, doublons ou etiquettes est attendu".into(),
                )
            },
            Lancement::EssaiOutils,
        );
        return (lancement, avertissements);
    }
    avertissements.extend(
        rendu
            .orphelines()
            .map(|option| format!("{option} sans --rendu : ignorée")),
    );
    if fenetre.demandee || essai.is_none() {
        avertissements.extend(
            defilement
                .orphelines()
                .map(|option| format!("{option} sans --essai-defilement : ignorée")),
        );
    }
    if fenetre.demandee {
        if chemin.is_some() {
            avertissements.push(
                "Chemin ignoré avec --essai-fenetre : le dossier se donne par --dossier".into(),
            );
        }
        return (fenetre.lancement(), avertissements);
    }
    // La place vaut aussi pour les autres essais ; mal écrite, ils sortent en erreur plutôt que d'ouvrir une
    // fenêtre qui s'activerait.
    let mesure = essai.is_some() || recherche.is_some() || lot.is_some() || page.is_some();
    let place = match mesure.then(|| place_donnee(fenetre.place.take())) {
        Some(Err(raison)) => return (Lancement::EssaiFenetreImpossible(raison), avertissements),
        Some(Ok(place)) => place,
        None => None,
    };
    avertissements.extend(
        fenetre
            .orphelines()
            .map(|option| format!("{option} sans --essai-fenetre : ignorée")),
    );
    if masquee && lot.is_none() {
        avertissements.push("--masquee sans --essai-lot : ignorée".into());
    }
    let lancement = if let Some(page) = page {
        match page {
            Some(page) => Lancement::EssaiPage { page, place },
            None => Lancement::EssaiFenetreImpossible(
                "--essai-page : projets ou jeux est attendu".into(),
            ),
        }
    } else if let Some(dossier) = lot {
        match dossier {
            Some(dossier) => Lancement::EssaiLot {
                dossier,
                place,
                masquee,
            },
            None => Lancement::EssaiFenetreImpossible("--essai-lot sans dossier".into()),
        }
    } else if let Some(demande) = recherche {
        match demande {
            Some((dossier, texte)) => Lancement::EssaiRecherche {
                dossier,
                texte,
                place,
            },
            None => Lancement::EssaiFenetreImpossible(
                "--essai-recherche <dossier> <texte> : les deux sont attendus".into(),
            ),
        }
    } else if let Some(dossier) = essai {
        match defilement.vue() {
            Ok(vue) => Lancement::EssaiDefilement {
                dossier,
                place,
                vue,
            },
            Err(raison) => Lancement::EssaiFenetreImpossible(raison),
        }
    } else if fond {
        Lancement::Fond
    } else {
        Lancement::Ouvrir(chemin.and_then(|c| absolu(&c)))
    };
    (lancement, avertissements)
}

/// La page que `--essai-page` nomme.
fn page_mesuree(nom: &OsStr) -> Option<IdPage> {
    match nom.to_str()?.to_lowercase().as_str() {
        "projets" => Some(IdPage::projets()),
        "jeux" => Some(IdPage::jeux()),
        _ => None,
    }
}

/// Vrai si `argument` est une option (`--…`) : il n'est jamais pris pour la valeur de celle qui
/// le précède. Un fichier dont le nom commence par `--` s'écrit `.\--nom`.
fn est_une_option(argument: &OsString) -> bool {
    argument.to_string_lossy().starts_with("--")
}

/// Le fichier d'une option du rendu, rendu absolu depuis le dossier du lancement.
fn fichier(option: &str, valeur: Option<OsString>) -> Result<PathBuf, String> {
    let valeur = valeur
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("{option} sans fichier"))?;
    Ok(std::path::absolute(&valeur).unwrap_or_else(|_| valeur.into()))
}

/// La valeur d'une option facultative : absente, `None` ; donnée sans valeur, une erreur.
fn valeur(option: &str, valeur: Option<Option<OsString>>) -> Result<Option<String>, String> {
    match valeur {
        None => Ok(None),
        Some(None) => Err(format!("{option} sans valeur")),
        Some(Some(v)) => Ok(Some(v.to_string_lossy().into_owned())),
    }
}

/// L'argument `brut` rendu absolu depuis le dossier courant ; `None` s'il est vide.
///
/// Un texte Unicode valide est d'abord normalisé comme une saisie (guillemets, `/`, lettre de
/// disque ; aucune variable développée). Un argument qui n'est pas de l'Unicode valide n'est pas
/// une saisie : il est seulement rendu absolu, ses unités UTF-16 intactes.
pub(crate) fn absolu(brut: &OsStr) -> Option<PathBuf> {
    if brut.is_empty() {
        return None;
    }
    let chemin = match brut.to_str() {
        Some(texte) => {
            let normalise = normaliser_saisie(texte, &|_| None);
            if normalise.is_empty() {
                return None;
            }
            PathBuf::from(normalise)
        }
        None => PathBuf::from(brut),
    };
    Some(std::path::absolute(&chemin).unwrap_or(chemin))
}

#[cfg(test)]
mod tests;
