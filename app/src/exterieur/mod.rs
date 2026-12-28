//! L'extérieur : tout ce que Récif demande hors de lui-même passe par ici, pour que les tests
//! et le rendu hors écran n'y touchent jamais (décision R72) : les disques montrés (liste et
//! espace libre), les variables des favoris, le presse-papiers, les opérations sur les
//! fichiers, les programmes lancés, le menu de Windows, le glisser sortant (et son seuil) le
//! lecteur de vidéo et de son, les documents Office de l'aperçu, et les jeux des magasins.
//!
//! L'extérieur se pose par fil. Sans rien de posé, il est **fictif** : des disques et des
//! variables fixes, un presse-papiers en mémoire, des opérations simulées, et des programmes,
//! des menus de Windows et des glisser notés sans être lancés, montrés ni partis, pour que deux
//! rendus du même scénario soient identiques (R73) et qu'un test ne touche ni au presse-papiers
//! ni aux fichiers de l'utilisateur. Seul `vie::tourner`, l'exe lancé pour de bon, pose le réel.
//! Le fictif est dans `fictif.rs`, les programmes réels dans `programmes.rs`, les ordres du
//! lecteur dans `lecteur.rs`, ceux d'Office dans `office.rs`, la place d'une
//! fenêtre neuve dans `place.rs`, la recherche des jeux dans `jeux.rs`, les boîtes où choisir un
//! fichier dans `boites.rs`, la corbeille dans `corbeille.rs`, ce qui se fait chez un hôte distant dans `distants.rs`,
//! ce qui s'y copie et la lecture du presse-papiers dans `collage.rs`.

pub mod archives;
mod boites;
mod collage;
mod corbeille;
mod distants;
mod fictif;
mod jeux;
mod lecteur;
mod muet;
mod office;
mod place;
mod programmes;
mod recherche;
mod relecture;
pub mod telephone;
mod temoins;

use std::borrow::Cow;
use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use recif_apercu::office::un_fichier_s_ouvre;
use recif_core::depot::EffetsDepot;
use recif_core::glisser::{dpi_de_l_echelle, seuil_logique};
use recif_core::noms::raison_du_nom_change;
use recif_distant::{Annuaire, Faux, Vrais};
use recif_sys::chrome::ModeDesApplis;
use recif_sys::donnees::{
    ErreurPressePapiers, Fichiers, donnees_de_fichiers, donnees_de_texte, nommees,
};
use recif_sys::dossiers;
use recif_sys::glisser::{self, Depart, IssueDuGlisser};
use recif_sys::menu_windows::{self, Choix};
use recif_sys::operations::{self, Annulation, Avancee, Demande, Options};
use recif_sys::presse_papiers;
use slint::Timer;

use crate::incidents::signaler;
use crate::liaison::depot::lacher;
use crate::ouvriers::{Retour, lancer};
use crate::{choix, journal, licences, lien, maj, vie};

pub use archives::Accords;
pub use collage::{LectureDAilleurs, Relues};
pub use corbeille::{Corbeille, FausseCorbeille};
pub use fictif::{Fictif, Operations};
#[cfg(test)]
pub use fictif::{Ramasseur, RechercheRetenue, TaillesRetenues};
pub use jeux::{JeuALancer, Reponse};
pub use lecteur::OrdreLecteur;
pub use muet::Muet;
pub use office::OrdreOffice;
pub use programmes::{Issue, Programme, SiEchec};
pub(crate) use programmes::{noter_l_echec, noter_l_entree_ratee};
pub use recherche::{avis_sans_everything, se_passer_d_everything};
pub use relecture::Relu;
pub use temoins::Temoins;

/// Au-delà, la lecture du presse-papiers est abandonnée et dite « occupé » : l'appli qui le
/// tient, ou qui a posé les fichiers, ne répond pas. Sa réponse tardive est jetée.
const DELAI_PRESSE_PAPIERS: Duration = Duration::from_secs(5);

/// Le seuil du glisser du fictif, en pixels logiques : celui de Windows tant qu'on n'y touche
/// pas (`SM_CXDRAG` à 96 ppp).
const SEUIL_FICTIF: f32 = 4.0;

/// Le glisseur réel : `SHDoDragDrop`, modal, part hors de tout emprunt de l'appli. La cible de
/// Récif même (`liaison::depot`) prend alors sa fenêtre.
fn glisser_pour_de_bon(hwnd: isize, depart: &Depart) -> IssueDuGlisser {
    debug_assert!(
        crate::liaison::rien_d_emprunte(),
        "le glisser, modal, partirait pendant un emprunt"
    );
    glisser::glisser(hwnd, depart)
}

/// Ce que rend une lecture des fichiers du presse-papiers.
pub type LectureDuPressePapiers = Result<Option<Fichiers>, ErreurPressePapiers>;

/// D'où viennent les réponses du dehors.
#[derive(Debug, Clone)]
pub enum Exterieur {
    /// Windows : les ouvriers des disques et de l'espace, les variables d'environnement, le vrai
    /// presse-papiers, le moteur des opérations.
    Reel,
    /// Des réponses fixes, sans rien demander à Windows.
    Fictif(Rc<Fictif>),
}

impl Exterieur {
    /// Le fictif, s'il est posé.
    pub fn fictif(&self) -> Option<Rc<Fictif>> {
        match self {
            Exterieur::Reel => None,
            Exterieur::Fictif(fictif) => Some(fictif.clone()),
        }
    }

    pub fn hotes_reels(&self) -> bool {
        matches!(self, Self::Reel) && HOTES_D_ESSAI.with_borrow(Option::is_none)
    }

    /// Les serveurs et les téléphones. Les joindre bloque : jamais sur le fil de l'interface.
    pub fn lieux(&self) -> Arc<dyn Annuaire> {
        match self {
            Exterieur::Reel => HOTES_D_ESSAI
                .with_borrow(Clone::clone)
                .unwrap_or_else(|| Arc::new(Vrais)),
            Exterieur::Fictif(fictif) => Arc::new(fictif.lieux.clone()),
        }
    }

    /// Le fichier où l'utilisateur nomme ses serveurs, qu'il soit là ou non : Récif le lit et l'ouvre, sans jamais
    /// l'écrire (R2814).
    pub fn fichier_des_serveurs(&self) -> Option<PathBuf> {
        match self {
            Exterieur::Reel if HOTES_D_ESSAI.with_borrow(Option::is_some) => None,
            Exterieur::Reel => Some(dossiers::profil()?.join(".ssh").join("config")),
            Exterieur::Fictif(fictif) => fictif.fichier_des_serveurs.borrow().clone(),
        }
    }

    /// Le chemin à écrire à l'écran pour `chemin`, jamais pour agir : lui-même, sauf dans une image rendue pour être publiée.
    pub fn chemin_montre<'a>(&self, chemin: &'a Path) -> Cow<'a, Path> {
        let autre = match self {
            Exterieur::Reel => None,
            Exterieur::Fictif(fictif) => fictif.chemin_montre(chemin),
        };
        autre.map_or(Cow::Borrowed(chemin), Cow::Owned)
    }

    /// La valeur de la variable d'environnement `nom`.
    pub fn variable(&self, nom: &str) -> Option<String> {
        match self {
            Exterieur::Reel => std::env::var(nom).ok(),
            Exterieur::Fictif(fictif) => fictif.variable(nom),
        }
    }

    /// Lance l'opération `demande` ; `rappel` reçoit son avancée, puis sa fin. Le réel passe par
    /// le moteur de Windows (`operations::lancer`, sans racine), ou par `archives` pour une archive, seule à lire les
    /// `accords`, ou par `distants` si un hôte y a sa part ; le fictif la fait dans le
    /// dossier de son test et chez ses faux hôtes, ou la simule. Rend une erreur, sans appeler `rappel`, si l'opération
    /// n'a pas pu commencer (son fil n'a pas pu naître).
    pub fn operer(
        &self,
        demande: Demande,
        options: Options,
        accords: Accords,
        annulation: Annulation,
        rappel: Box<dyn Fn(Avancee) + Send>,
    ) -> io::Result<()> {
        match self {
            Exterieur::Reel if demande.est_distante() => {
                distants::operer(self.lieux(), demande, options, annulation, rappel)
            }
            Exterieur::Reel if archives::mene(&demande) => {
                let lecteur = archives::lecteur(std::env::current_exe);
                archives::operer(demande, options, accords, annulation, lecteur, rappel)
            }
            Exterieur::Reel => operations::lancer(demande, options, annulation, rappel),
            Exterieur::Fictif(fictif) => {
                fictif.operer(demande, options, accords, annulation, rappel)
            }
        }
    }

    /// Lance `quoi` ; la fenêtre Windows `proprietaire` porte les boîtes de Windows (R174). Un
    /// échec rend son avis, en français, à son `issue`, depuis n'importe quel fil (R169). Le réel
    /// lance hors du fil de l'interface, sur un ouvrier ou par la coquille (`programmes`) ; le
    /// fictif note sans rien lancer, et échoue tant que ses lancements sont en panne.
    pub fn lancer(&self, quoi: Programme, proprietaire: Option<isize>, issue: Issue) {
        match self {
            Exterieur::Reel => programmes::lancer_pour_de_bon(quoi, proprietaire, issue),
            Exterieur::Fictif(fictif) => fictif.lancer(quoi, &issue),
        }
    }

    /// Le menu de Windows (« Plus d'options ») des éléments `chemins`, ou du fond du dossier
    /// `chemins[0]` si `fond`, avec les verbes étendus de Maj+clic droit si `etendu`, au point
    /// `ecran` (pixels de l'écran), porté par la fenêtre `proprietaire`. Modal : la réponse
    /// vient à sa fermeture. Le réel prépare, remplit et montre le menu sur le fil appelant (le
    /// fil de l'interface, exception de R78) ; ses menus ont la teinte de Récif
    /// (R2826). `tout_garder` : les éléments sont les fiches d'une page, aucun verbe ne doit les enlever de
    /// leur place (`menu_windows::repris`). Le fictif le note (`Programme::MenuWindows`) sans rien montrer, et rend le choix
    /// qu'on lui a posé (`Fictif::choix_du_menu`), sinon rien ; ses lancements en panne, il
    /// échoue.
    pub fn menu_windows(
        &self,
        chemins: &[PathBuf],
        fond: bool,
        etendu: bool,
        ecran: (i32, i32),
        proprietaire: Option<isize>,
        tout_garder: bool,
    ) -> io::Result<Choix> {
        match self {
            Exterieur::Reel => {
                if let Some(manque) = menu_windows::preparer_la_teinte() {
                    journal::avertissement(manque);
                }
                let fenetre = proprietaire.ok_or_else(|| {
                    io::Error::other("aucune fenêtre pour porter le menu de Windows")
                })?;
                let menu = match (fond, chemins) {
                    (true, [dossier]) => menu_windows::preparer_fond(dossier, Some(fenetre))?,
                    (true, _) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "le menu du fond vise un seul dossier",
                        ));
                    }
                    (false, _) => menu_windows::preparer(chemins)?,
                };
                menu.remplir(etendu)?;
                // « Ouvrir », « Modifier » ou « Imprimer » en sont peut-être. Dit avant, car le programme part
                // pendant l'appel ; et après, car le menu a pu rester ouvert longtemps.
                let dire_l_ouverture = || chemins.iter().for_each(|c| un_fichier_s_ouvre(c));
                dire_l_ouverture();
                let choix = menu_windows::montrer(&menu, fenetre, ecran, tout_garder);
                dire_l_ouverture();
                choix
            }
            Exterieur::Fictif(fictif) => fictif.menu_windows(chemins, tout_garder),
        }
    }

    /// Glisse `depart` hors de la fenêtre `numero` (glisser sortant, tâche 13) ; `apres` reçoit son issue, une fois, sur le fil de
    /// l'interface : l'effet annoncé par la cible, que Récif n'applique jamais (R224), ou rien
    /// si le bouton n'est plus tenu (R228). Le réel part hors de tout rappel de winit, par un
    /// message posté à la fenêtre (R222), avec le battement des minuteries de Slint (R223) ;
    /// sans fenêtre née, il rend une erreur. Le fictif le note sans rien glisser (ses lancements
    /// en panne, il échoue), et rend l'issue aussitôt, sans effet ; ou le lâche dans la fenêtre, là
    /// où [`Fictif::lache`] le dit.
    pub fn glisser(&self, numero: u64, depart: Depart, apres: Box<dyn FnOnce(IssueDuGlisser)>) {
        match self {
            Exterieur::Reel => match vie::barre_de(numero) {
                Some(barre) => glisser::partir(
                    &barre,
                    depart,
                    glisser_pour_de_bon,
                    glisser::Horloge {
                        avancer: Box::new(slint::platform::update_timers_and_animations),
                        prochaine: Box::new(slint::platform::duration_until_next_timer_update),
                    },
                    apres,
                ),
                None => apres(Err(io::Error::other(
                    "la fenêtre n'est pas encore née, ou plus là",
                ))),
            },
            Exterieur::Fictif(fictif) => {
                let issue = fictif.glisser(depart.clone());
                match fictif.lache.take() {
                    // Hors de tout emprunt, comme le réel.
                    Some(lache) if issue.is_ok() => Timer::single_shot(Duration::ZERO, move || {
                        apres(Ok(Some(lacher(numero, &depart, lache))));
                    }),
                    _ => apres(issue),
                }
            }
        }
    }

    /// Le seuil du glisser d'une fenêtre à l'échelle `echelle`, en pixels logiques : le pointeur
    /// qui s'éloigne de son appui de plus que lui, bouton tenu, fait partir le glisser. Le réel
    /// prend le réglage de Windows au DPI de l'écran (R225) ; le fictif, sa valeur d'origine
    /// (4 pixels à 96 ppp), pour que deux rendus soient identiques.
    pub fn seuil_de_glisser(&self, echelle: f32) -> f32 {
        match self {
            Exterieur::Reel => seuil_logique(
                glisser::seuil_de_glisser(dpi_de_l_echelle(echelle)),
                echelle,
            ),
            Exterieur::Fictif(_) => SEUIL_FICTIF,
        }
    }

    /// Vrai si Windows anime ses fenêtres (le fictif : oui, sauf réglé autrement).
    pub fn animations_voulues(&self) -> bool {
        match self {
            Exterieur::Reel => recif_sys::systeme::animations_voulues(),
            Exterieur::Fictif(fictif) => fictif.animations.get(),
        }
    }

    /// Vrai si les applis de Windows sont en clair (le fictif : en sombre, sauf réglé autrement).
    pub fn applis_en_clair(&self) -> bool {
        match self {
            Exterieur::Reel => ModeDesApplis::lire().clair,
            Exterieur::Fictif(fictif) => fictif.applis_en_clair.get(),
        }
    }

    /// Les menus de Windows, et ce qu'il teint comme eux, sont sombres ou clairs (le fictif le note).
    pub fn teindre_les_menus(&self, sombre: bool) {
        match self {
            Exterieur::Reel => {
                if let Some(manque) = menu_windows::teindre(sombre) {
                    journal::avertissement(manque);
                }
            }
            Exterieur::Fictif(fictif) => fictif.menus_sombres.set(Some(sombre)),
        }
    }

    /// Vrai si une autre appli occupe tout l'écran, ou si personne n'est devant.
    pub fn ecran_pris(&self) -> bool {
        match self {
            Exterieur::Reel => recif_sys::systeme::ecran_pris(),
            Exterieur::Fictif(fictif) => fictif.ecran_pris(),
        }
    }

    /// Ce que l'utilisateur demande à la mise à jour ; le fictif le note.
    pub fn mettre_a_jour(&self, quoi: maj::Demande) {
        match self {
            Exterieur::Reel => maj::faire(quoi),
            Exterieur::Fictif(fictif) => fictif.mises_a_jour.borrow_mut().push(quoi),
        }
    }

    /// Le texte des licences, tel que Récif le porte ; aucun si on l'a compilé sans lui.
    pub fn licences(&self) -> Option<&'static str> {
        match self {
            Exterieur::Reel => licences::TEXTE,
            Exterieur::Fictif(fictif) => fictif.licences.get(),
        }
    }

    /// Vrai si cette instance peut remplacer l'Explorateur de Windows : l'installée. Une instance d'essai n'écrit rien
    /// dans Windows.
    pub fn a_le_lien(&self) -> bool {
        match self {
            Exterieur::Reel => lien::permis(),
            Exterieur::Fictif(fictif) => fictif.lien.get().is_some(),
        }
    }

    /// Allume ou éteint l'interrupteur, ou ne fait que le relire. Le réel, sur un ouvrier ; le fictif, aussitôt.
    pub fn demander_au_lien(&self, quoi: lien::Demande, retour: Retour<lien::Reponse>) {
        match self {
            Exterieur::Reel => lien::demander_a_windows(quoi, retour),
            Exterieur::Fictif(fictif) => fictif.demander_au_lien(quoi, retour),
        }
    }

    /// Relit les choix de la page de réglages, ou en change un. Le réel, sur un ouvrier ; le fictif, aussitôt.
    pub fn demander_aux_reglages(&self, quoi: choix::Demande, retour: Retour<choix::Reponse>) {
        match self {
            Exterieur::Reel => choix::demander_a_windows(quoi, retour),
            Exterieur::Fictif(fictif) => fictif.reglages.demander(quoi, retour),
        }
    }

    /// Vrai si Alt, ou AltGr, est tenue pendant la touche en cours.
    pub fn alt_tenu(&self) -> bool {
        match self {
            Exterieur::Reel => recif_sys::clavier::alt_tenu(),
            Exterieur::Fictif(fictif) => fictif.alt_tenu.get(),
        }
    }

    /// Vrai si les fichiers que Récif a posés sur le presse-papiers y sont encore (le réel :
    /// `presse_papiers::le_notre_y_est`).
    pub fn coupe_a_nous(&self) -> bool {
        match self {
            Exterieur::Reel => presse_papiers::le_notre_y_est(),
            Exterieur::Fictif(fictif) => fictif.coupe_a_nous(),
        }
    }

    /// Après le collage des fichiers `chemins` (la liste lue au collage, telle quelle : R107), le
    /// dit à leur source ; après un couper-coller, vide le presse-papiers s'il les porte encore.
    /// Le réel le fait sur un ouvrier dont personne n'attend la fin : une source figée ne retient
    /// que lui.
    pub fn collage_fait(&self, chemins: &[PathBuf], coupes: bool) {
        match self {
            Exterieur::Reel => {
                let chemins = chemins.to_vec();
                let lancement = lancer("recif-collage-fait", move || {
                    if let Err(e) = presse_papiers::collage_fait(&chemins, coupes) {
                        signaler(format_args!(
                            "Presse-papiers : le collage n'a pas pu être dit à la source : {e}"
                        ));
                    }
                });
                if let Err(e) = lancement {
                    signaler(format_args!(
                        "Presse-papiers : le collage n'a pas pu être dit à la source : {e}"
                    ));
                }
            }
            Exterieur::Fictif(fictif) => fictif.collage_fait(chemins, coupes),
        }
    }
}

impl Exterieur {
    /// Pose les fichiers `chemins` sur le presse-papiers, copiés ou coupés (le réel : un objet en
    /// mémoire, sur le fil de l'interface, R50). `noms` : voir [`nommees`]. Rien n'est posé si un autre
    /// programme y lirait un autre élément.
    pub fn copier_fichiers(
        &self,
        chemins: &[PathBuf],
        noms: &[OsString],
        coupes: bool,
    ) -> Result<(), ErreurPressePapiers> {
        if let Some(raison) = (chemins.iter()).find_map(|chemin| raison_du_nom_change(chemin)) {
            let geste = if coupes { "coupé" } else { "copié" };
            let avis = format!("Rien n'a été {geste} : {raison}.");
            return Err(ErreurPressePapiers::NomChange(avis));
        }
        match self {
            Exterieur::Reel => {
                let effet = if coupes {
                    EffetsDepot::DEPLACEMENT
                } else {
                    EffetsDepot::COPIE
                };
                let donnees = nommees(donnees_de_fichiers(chemins, effet), noms)
                    .map_err(|e| ErreurPressePapiers::Autre(e.to_string()))?;
                presse_papiers::poser(donnees)
            }
            Exterieur::Fictif(fictif) => {
                fictif.noms_poses.replace(noms.to_vec());
                fictif.ecrire(
                    Some(Fichiers {
                        chemins: chemins.to_vec(),
                        coupes,
                        d_ailleurs: false,
                    }),
                    None,
                )
            }
        }
    }

    /// Pose du texte sur le presse-papiers (copier le chemin).
    pub fn copier_texte(&self, texte: &OsStr) -> Result<(), ErreurPressePapiers> {
        match self {
            Exterieur::Reel => presse_papiers::poser(donnees_de_texte(texte)),
            Exterieur::Fictif(fictif) => fictif.ecrire(None, Some(texte.to_os_string())),
        }
    }

    /// Vrai si le presse-papiers annonce des fichiers, sans rien y lire (« Coller » possible).
    pub fn a_des_fichiers(&self) -> bool {
        match self {
            Exterieur::Reel => presse_papiers::a_des_fichiers(),
            Exterieur::Fictif(fictif) => fictif.presse_papiers.borrow().is_some(),
        }
    }

    /// Lit les fichiers du presse-papiers et rend la lecture par `retour`. Le réel lit sur un
    /// ouvrier (la source peut être lente ou figée) et abandonne au bout de
    /// [`DELAI_PRESSE_PAPIERS`] : la lecture rend alors « occupé », jamais rien de figé. Le
    /// fictif répond aussitôt, sa panne d'abord.
    pub fn lire_fichiers(&self, retour: Retour<LectureDuPressePapiers>) {
        match self {
            Exterieur::Reel => collage::lire_en_fond(presse_papiers::lire_fichiers, retour),
            Exterieur::Fictif(fictif) => fictif.lire_fichiers(retour),
        }
    }
}

thread_local! {
    /// L'extérieur du fil ; `None` tant que rien n'est posé (le fictif s'y pose alors).
    static EXTERIEUR: RefCell<Option<Exterieur>> = const { RefCell::new(None) };
    /// Les fenêtres d'essai parlent à Windows, mais la barre latérale n'y découvre aucun hôte.
    static HOTES_D_ESSAI: RefCell<Option<Arc<dyn Annuaire>>> = const { RefCell::new(None) };
}

/// Pose le réel pour les mesures locales, sans lire la configuration SSH ni sonder adb.
pub fn poser_pour_les_mesures() {
    let vides = Faux::default();
    vides.avec_adb(false);
    poser(Exterieur::Reel);
    HOTES_D_ESSAI.set(Some(Arc::new(vides)));
}

/// Pose l'extérieur du fil.
pub fn poser(e: Exterieur) {
    HOTES_D_ESSAI.set(None);
    EXTERIEUR.with(|x| *x.borrow_mut() = Some(e));
}

/// Fait `f` avec l'extérieur du fil. Sans rien de posé, le fictif par défaut est posé d'abord.
/// `f` peut lui-même reposer l'extérieur : il en reçoit une copie.
pub fn avec<R>(f: impl FnOnce(&Exterieur) -> R) -> R {
    let exterieur = EXTERIEUR.with(|x| {
        x.borrow_mut()
            .get_or_insert_with(|| Exterieur::Fictif(Rc::new(Fictif::default())))
            .clone()
    });
    f(&exterieur)
}

#[cfg(test)]
mod tests;
