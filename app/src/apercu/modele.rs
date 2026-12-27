//! D'[`EtatApercu`] à ce que montre le panneau (`ApercuUi.vue`, dessin A du plan 3) : une
//! [`Vue`] faite sans Slint, que les tests vérifient, puis posée dans la fenêtre ; et, à part,
//! le [`Cadrage`] de l'image (sa place, sa région, la pastille du zoom, dans `modele/cadrage.rs`),
//! qui change à chaque cran de molette sans que le reste du panneau se repose.
//!
//! - Rien de choisi : le média seul, et sa phrase.
//! - Un élément seul : sa tête (pictogramme et nom), ses infos et le pied (Ouvrir). Pendant la
//!   lecture, le média reste vide, puis dit « Lecture… » si elle dure (R820) ; ensuite,
//!   l'image lue, ou la fiche : le pictogramme fin de 96 px, et la phrase de l'échec s'il y en a un ; une animation (R267), sa première
//!   image dans la vue et celle posée dans le cadrage. Les lecteurs des tâches suivantes y
//!   mettent leur contenu.
//! - Plusieurs éléments : leur nombre en tête, leurs vignettes et leur résumé (R284).
//!
//! Les vignettes d'un dossier ou de plusieurs éléments et l'icône d'un programme se posent à
//! part, elles aussi (`mosaique.rs`), comme les pages d'un PDF (`modele/pages.rs`) et un son
//! (`modele/son.rs`).

mod barre;
mod cadrage;
mod pages;
mod son;

use std::path::Path;

use recif_apercu::Echec;
use recif_core::apercu::{Element, Info, Sujet};
use recif_core::citation::abreges_d_un_chemin;
use recif_core::etiquettes::Couleur;
use recif_core::famille::{Famille, picto_de};
use recif_core::format::elements;
use recif_ui::{ApercuUi, ApercuVue, FenetrePrincipale, GenreVue, InfoVue, Pictos, PictosFins};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

pub use self::barre::{Barre, barre, poser_la_barre};
pub(super) use self::cadrage::rect;
pub use self::cadrage::{Cadrage, cadrage, poser_le_cadrage};
pub use self::pages::{Feuilles, feuilles, poser_les_feuilles};
pub use self::son::{Son, poser_le_son, son};
use super::lien::a_une_cible;
use super::texte::TexteMontre;
use super::{EtatApercu, Lu, jeu};
use crate::exterieur;
use crate::liste::famille_ui;
use crate::pixels::Pixels;

/// La phrase du média quand rien n'est choisi (dessin A).
pub const RIEN_DE_CHOISI: &str = "Sélectionne un fichier pour le voir ici.";
/// Devant les conteneurs d'un serveur.
pub const SANS_APERCU: &str = "Un conteneur n'a pas d'aperçu.";

/// La phrase du média pendant une lecture qui dure (R820).
pub const LECTURE: &str = "Lecture…";

/// La phrase d'une animation dont seule la première image peut se montrer.
pub const ANIMATION_TROP_LOURDE: &str = "Animation trop lourde : première image seulement.";

/// La phrase d'un dossier que Windows refuse de lire.
pub const DOSSIER_ILLISIBLE: &str = "Aperçu impossible : le dossier est illisible.";

/// La phrase d'un dossier resté dans le nuage (R396).
pub const DOSSIER_DANS_LE_NUAGE: &str =
    "Ce dossier est dans le nuage : l'aperçu ne le télécharge pas.";

/// Ce que montre le panneau, avant Slint : les pictogrammes par leur nom (Lucide).
#[derive(Debug, Clone, PartialEq)]
pub struct Vue {
    pub genre: GenreVue,
    /// Le numéro du sujet (`EtatApercu::numero_du_sujet`) : un autre, et les infos repartent
    /// de leur haut.
    pub sujet: u32,
    /// Le nom en tête ; vide, pas de tête.
    pub nom: String,
    pub famille: Famille,
    /// Le pictogramme de la famille, en tête et, fin, sur la fiche ; aucun sans élément seul
    /// (plusieurs ont le leur, posé par Slint).
    pub picto: Option<&'static str>,
    pub infos: Vec<Info>,
    /// L'étiquette d'un élément seul.
    pub etiquette: Option<Couleur>,
    /// La phrase du média : rien de choisi, une lecture qui dure, ou son échec.
    pub message: String,
    /// L'image lue, ou le masque d'une police.
    pub image: Option<Pixels>,
    /// Le texte lu, le Markdown, ou la liste d'une archive.
    pub texte: Option<TexteMontre>,
    /// Le pictogramme fin de la famille tient lieu d'image : la fiche, un son sans pochette, un
    /// document sans affiche.
    pub grand_picto: Option<&'static str>,
    pub peut_ouvrir: bool,
    pub peut_agrandir: bool,
    /// Un dossier où un assistant s'ouvre : pas à la corbeille, où rien ne s'ouvre.
    pub est_dossier: bool,
    /// Il est chez un serveur : la liaison le dit.
    pub chez_un_serveur: bool,
    /// Un raccourci qui mène quelque part.
    pub peut_aller: bool,
    /// Le bouton sous la phrase, d'un élément distant ; vide, aucun : la liaison le dit.
    pub bouton: String,
    /// Pourquoi aucun programme ne s'ouvre sur ce dossier, dans un lieu distant ; vide sinon : la liaison le dit.
    pub refus: &'static str,
}

/// Le pictogramme fin de l'élément tient lieu de contenu.
fn fiche_de(element: &Element) -> GenreVue {
    if element.est_dossier {
        GenreVue::Dossier
    } else {
        GenreVue::Fiche
    }
}

/// Ce que montre le panneau pour `etat`.
pub fn vue(etat: &EtatApercu) -> Vue {
    let rien = Vue {
        genre: GenreVue::Rien,
        sujet: etat.numero_du_sujet,
        nom: String::new(),
        famille: Famille::Autre,
        picto: None,
        infos: Vec::new(),
        etiquette: None,
        message: String::new(),
        image: None,
        texte: None,
        grand_picto: None,
        peut_ouvrir: false,
        peut_agrandir: false,
        est_dossier: false,
        peut_aller: false,
        refus: "",
        bouton: String::new(),
        chez_un_serveur: false,
    };
    match &etat.sujet {
        Sujet::Rien => Vue {
            message: match etat.sans_apercu {
                true => SANS_APERCU.to_string(),
                false => RIEN_DE_CHOISI.to_string(),
            },
            ..rien
        },
        Sujet::Plusieurs(plusieurs) => Vue {
            genre: GenreVue::Plusieurs,
            nom: elements(plusieurs.nombre),
            infos: etat.infos.clone(),
            ..rien
        },
        Sujet::Absent {
            element,
            etat: absent,
        } => {
            let nom = element.nom.to_string_lossy().into_owned();
            // Tant qu'on ne sait rien, le média reste vide, comme au début d'une lecture.
            let connu = !absent.is_empty() || element.ailleurs.is_some();
            let picto = picto_de(&nom, element.est_dossier);
            Vue {
                genre: match connu {
                    true => fiche_de(element),
                    false => GenreVue::Rien,
                },
                picto: Some(picto),
                nom,
                famille: element.famille,
                infos: etat.infos.clone(),
                message: (*absent).to_owned(),
                grand_picto: connu.then(|| grand_picto(etat, picto)),
                peut_ouvrir: element.jete.is_none(),
                peut_agrandir: element.ailleurs.is_some() && !element.est_dossier,
                est_dossier: element.est_dossier && element.jete.is_none(),
                ..rien
            }
        }
        Sujet::Fichier { element, .. } | Sujet::Dossier(element) => {
            let fiche = fiche_de(element);
            let attente = etat.lecture_longue.then_some(LECTURE);
            let (genre, message, image) = match &etat.lu {
                // Un jeu, son image, sans attendre ce que son dossier contient ; sans image, sa fiche.
                _ if etat.jeu.is_some() && a_son_image(etat) => (GenreVue::Programme, None, None),
                None => (GenreVue::Rien, attente, None),
                Some(Ok(Lu::Image { image, .. } | Lu::Vignette { image, .. })) => {
                    (GenreVue::Image, None, Some(Pixels::from(image.clone())))
                }
                // La première image tient la vue ; celle posée vient avec le cadrage.
                Some(Ok(Lu::Animation {
                    images, complete, ..
                })) if !images.is_empty() => {
                    let partielle = !complete && images.len() == 1;
                    (
                        GenreVue::Animation,
                        partielle.then_some(ANIMATION_TROP_LOURDE),
                        Some(Pixels::from(images[0].clone())),
                    )
                }
                Some(Ok(Lu::Texte(_))) => (GenreVue::Texte, None, None),
                Some(Ok(Lu::Markdown(_))) => (GenreVue::Markdown, None, None),
                Some(Ok(Lu::Archive(_))) => (GenreVue::Archive, None, None),
                Some(Ok(Lu::Pdf(_))) => (GenreVue::Pdf, None, None),
                // Son image vient avec le cadrage : elle change à chaque angle.
                Some(Ok(Lu::Modele(_))) => match (etat.modele.image(), etat.modele.echec()) {
                    (Some(_), _) => (GenreVue::Modele, None, None),
                    (None, Some(echec)) => (fiche, echec.message(), None),
                    (None, None) => (GenreVue::Rien, attente, None),
                },
                Some(Ok(Lu::Police { masque, .. })) => {
                    (GenreVue::Police, None, Some(Pixels::from(masque.clone())))
                }
                // Un échec se dit sous l'affiche, à la place de la barre ; sans elle, sur la fiche.
                Some(Ok(Lu::Video(_))) => match etat.lecture.echec() {
                    Some(echec) if !a_son_image(etat) => (fiche, Some(echec), None),
                    echec => (GenreVue::Video, echec, None),
                },
                // Refusé, sa fiche, et la phrase si l'on en sait la raison.
                Some(Ok(Lu::Office { .. })) if etat.est_sans_document() => {
                    (fiche, etat.refus_du_document(), None)
                }
                Some(Ok(Lu::Office { .. })) => (GenreVue::Office, None, None),
                Some(Ok(Lu::Son(_))) => (GenreVue::Son, etat.lecture.echec(), None),
                // Leur icône, ou la fiche quand Windows n'en a pas.
                Some(Ok(Lu::Programme(_))) if a_son_image(etat) => {
                    (GenreVue::Programme, None, None)
                }
                Some(Ok(Lu::Raccourci(_))) if a_son_image(etat) => {
                    (GenreVue::Raccourci, None, None)
                }
                // Une région, une page, un angle ou une onde ne vient jamais comme contenu, ni une
                // animation sans image (`recif_apercu` la dit illisible) : la fiche.
                Some(Ok(
                    Lu::Rien
                    | Lu::Region { .. }
                    | Lu::Page(_)
                    | Lu::Vue3d(_)
                    | Lu::Onde(_)
                    | Lu::Animation { .. }
                    | Lu::Dossier(_)
                    | Lu::Programme(_)
                    | Lu::Raccourci(_),
                )) => (fiche, None, None),
                Some(Err(Echec::Illisible)) if element.est_dossier => {
                    (fiche, Some(DOSSIER_ILLISIBLE), None)
                }
                Some(Err(Echec::DansLeNuage)) if element.est_dossier => {
                    (fiche, Some(DOSSIER_DANS_LE_NUAGE), None)
                }
                Some(Err(echec)) => (fiche, echec.message(), None),
            };
            let nom = element.nom.to_string_lossy().into_owned();
            let picto = picto_de(&nom, element.est_dossier);
            let a_grand_picto = match genre {
                GenreVue::Fiche | GenreVue::Dossier | GenreVue::Son => true,
                GenreVue::Office => !a_son_image(etat),
                _ => false,
            };
            Vue {
                genre,
                sujet: etat.numero_du_sujet,
                picto: Some(picto),
                nom,
                famille: element.famille,
                infos: etat.infos.clone(),
                etiquette: etat.etiquette,
                message: message.unwrap_or_default().to_string(),
                image,
                texte: match &etat.lu {
                    Some(Ok(lu)) => TexteMontre::de(lu),
                    _ => None,
                },
                grand_picto: a_grand_picto.then(|| grand_picto(etat, picto)),
                peut_ouvrir: element.jete.is_none(),
                // La vue en grand montre un fichier, pas un dossier (R286).
                peut_agrandir: !element.est_dossier,
                est_dossier: element.est_dossier && element.jete.is_none(),
                peut_aller: matches!(&etat.lu, Some(Ok(Lu::Raccourci(r))) if a_une_cible(r)),
                refus: "",
                bouton: String::new(),
                chez_un_serveur: false,
            }
        }
    }
}

/// Le pictogramme fin qui tient lieu d'image : celui d'un jeu, sinon celui de l'élément.
fn grand_picto(etat: &EtatApercu, de_l_element: &'static str) -> &'static str {
    etat.jeu.as_ref().map_or(de_l_element, |_| jeu::PICTO)
}

/// Vrai si le programme ou le raccourci montré a son icône, le jeu son image, la vidéo ou le document son affiche, ou
/// l'attend depuis peu.
fn a_son_image(etat: &EtatApercu) -> bool {
    etat.illustrations
        .first()
        .is_some_and(|icone| icone.image.is_some() || icone.arrive())
}

/// Les formes de la valeur de `info`, de la plus courte à la plus longue : un chemin coupé au
/// milieu ; toute autre valeur entière, seule (R328).
fn formes_de_la_valeur(info: &Info) -> ModelRc<SharedString> {
    let formes = if info.chemin {
        let montre = exterieur::avec(|e| e.chemin_montre(Path::new(&info.valeur)));
        abreges_d_un_chemin(&montre.to_string_lossy())
    } else {
        vec![info.valeur.clone()]
    };
    ModelRc::new(VecModel::from(
        formes
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

/// La dernière ligne des infos d'un élément étiqueté : la bande, et son nom.
fn ligne_de_l_etiquette(couleur: Couleur) -> InfoVue {
    let nom = SharedString::from(couleur.libelle());
    InfoVue {
        libelle: "Étiquette".into(),
        abreges: ModelRc::new(VecModel::from(vec![nom])),
        etiquette: couleur.numero(),
    }
}

/// Pose `vue` dans le panneau de `ui`.
pub fn montrer(ui: &FenetrePrincipale, vue: &Vue) {
    let picto = vue.picto.unwrap_or("file");
    let infos: Vec<InfoVue> = vue
        .infos
        .iter()
        .map(|info| InfoVue {
            libelle: info.libelle.into(),
            abreges: formes_de_la_valeur(info),
            etiquette: 0,
        })
        .chain(vue.etiquette.map(ligne_de_l_etiquette))
        .collect();
    let apercu = ui.global::<ApercuUi>();
    // Les lignes des infos se refont : la bulle de l'une d'elles part sans le dire.
    apercu.set_bulle_d_info(false);
    apercu.set_vue(ApercuVue {
        genre: vue.genre,
        // Slint compte en `int` : le numéro y fait le tour, il change toujours.
        sujet: vue.sujet as i32,
        nom: vue.nom.as_str().into(),
        famille: famille_ui(vue.famille),
        picto: ui.global::<Pictos>().invoke_de(picto.into()),
        infos: ModelRc::new(VecModel::from(infos)),
        message: vue.message.as_str().into(),
        bouton: vue.bouton.as_str().into(),
        // L'image lue, ou, sur la fiche, le pictogramme fin, teinté de la famille par Slint.
        image: match &vue.image {
            Some(pixels) => pixels.image(),
            None => vue.grand_picto.map_or_else(slint::Image::default, |picto| {
                ui.global::<PictosFins>().invoke_de(picto.into())
            }),
        },
        a_image: vue.image.is_some() && vue.genre != GenreVue::Police,
        peut_ouvrir: vue.peut_ouvrir,
        peut_agrandir: vue.peut_agrandir,
        est_dossier: vue.est_dossier,
        chez_un_serveur: vue.chez_un_serveur,
        peut_aller: vue.peut_aller,
        refus: vue.refus.into(),
    });
}
