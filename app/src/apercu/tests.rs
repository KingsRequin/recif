//! Les essais de l'aperçu. Le pilote s'essaie avec un lecteur d'essai à retenues : chaque
//! lecture s'inscrit au relevé, annonce son début avec le feu vert qui la laisse finir, puis fait
//! ce que le test lui dit. Rien ne dépend du temps qui passe : le délai des attentes n'est qu'un
//! garde-fou contre un blocage, et une absence se constate au repos, réponses reçues, sur le
//! relevé. Les vrais lecteurs lisent dans un dossier temporaire.
//!
//! Ils sont rangés par thème, un module chacun ; ce fichier et `banc.rs` portent ce qu'ils
//! partagent.

mod animation;
mod archive;
mod banc;
mod dossier;
mod en_grand;
mod enfants;
mod illustrations;
mod image;
mod jeu;
mod journal;
mod lacher;
mod lecteurs;
mod lenteur;
mod modele;
mod modele3d;
mod office;
mod pages;
mod pilote;
mod police;
mod programme;
mod relecture;
mod texte;
mod vectoriel;
mod video;
mod visibilite;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use recif_apercu::Echec;
use recif_apercu::dossier::FicheDossier;
use recif_core::apercu::cadrage::{CadreDeLecture, taille_decodee, taille_dessinee};
use recif_core::apercu::place::CarteApercu;
use recif_core::apercu::{Element, Genre, Info, Jeton, Sujet, lignes_au_plus};
use recif_core::entree::DateLocale;
use recif_core::famille::Famille;
use recif_sys::images::{DemandeImage, ImageRgba};
use slint::SharedPixelBuffer;

use self::banc::*;
use super::*;

/// Le garde-fou de chaque attente : jamais atteint quand tout va bien.
const GARDE_FOU: Duration = Duration::from_secs(30);

/// Le média du banc, en pixels physiques, à l'échelle 1.
const CADRE: (u32, u32) = (600, 400);

/// Le média de la vue en grand du banc, en pixels logiques.
const EN_GRAND: (f32, f32) = (1800.0, 1000.0);

const TYPE_JPEG: &str = "Fichier JPEG";

/// La carte d'un aperçu à droite dont le média, laissant la place des neuf lignes d'infos d'une
/// image, fait `media` pixels logiques.
fn carte(media: (u32, u32)) -> CarteApercu {
    let sonde = CarteApercu {
        largeur: 1000.0,
        hauteur: 1000.0,
        part_en_bas: None,
        origine: false,
    };
    let (l, h) = sonde.media(lignes_au_plus(Genre::Image, false));
    CarteApercu {
        largeur: 1000.0 - l + media.0 as f32,
        hauteur: 1000.0 - h + media.1 as f32,
        part_en_bas: None,
        origine: false,
    }
}

/// La lecture du contenu pour un cadre de `cadre` pixels, à l'échelle 1.
const fn contenu(cadre: (u32, u32)) -> Quoi {
    Quoi::Contenu {
        cadre: CadreDeLecture::seul(cadre),
        echelle: Echelle::new(1.0),
    }
}

fn element(nom: &str, est_dossier: bool) -> Element {
    Element {
        chemin: Path::new(r"D:\Photos").join(nom),
        nom: OsString::from(nom),
        est_dossier,
        taille: if est_dossier { 0 } else { 2_516_582 },
        modifie: DateLocale {
            annee: 2026,
            mois: 7,
            jour: 14,
            heure: 18,
            minute: 32,
        },
        modifie_ms: 1_784_046_720_000,
        famille: if est_dossier {
            Famille::Dossier
        } else {
            Famille::Image
        },
        jete: None,
        present: true,
        ailleurs: None,
    }
}

/// `nom`, une photo de `D:\Photos`, choisie seule.
fn photo(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Image,
    }
}

/// `nom`, un GIF de `D:\Photos`, choisi seul.
fn gif(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Animation,
    }
}

/// `sujet`, dont l'élément pèse maintenant `taille` octets : le même élément, changé sur le
/// disque.
fn avec_taille(sujet: &Sujet, taille: u64) -> Sujet {
    let mut sujet = sujet.clone();
    if let Sujet::Fichier { element, .. } | Sujet::Dossier(element) = &mut sujet {
        element.taille = taille;
    }
    sujet
}

fn chemin(sujet: &Sujet) -> &Path {
    match sujet {
        Sujet::Fichier { element, .. }
        | Sujet::Dossier(element)
        | Sujet::Absent { element, .. } => &element.chemin,
        Sujet::Rien | Sujet::Plusieurs(_) => panic!("pas d'élément seul"),
    }
}

/// Une demande de la génération 1.
fn demande(chemin: PathBuf, genre: Genre, quoi: Quoi) -> DemandeApercu {
    DemandeApercu {
        generation: 1,
        revision: 0,
        chemin,
        d_ailleurs: false,
        genre,
        quoi,
        voir_caches: false,
    }
}
