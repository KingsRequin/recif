//! L'aiguillage des lectures de l'aperçu, sur un ouvrier : COM entré une fois par fil (R261),
//! les métadonnées du fichier, puis le lecteur de son genre, dans `recif-apercu` (R258).

use std::fs;
use std::os::windows::fs::MetadataExt;
use std::sync::Arc;

use recif_apercu::Echec;
use recif_apercu::animation::Bornes;
use recif_apercu::com::ComDuFil;
use recif_apercu::pdf::Atelier;
use recif_apercu::proprietes::Fiche;
use recif_core::apercu::{Genre, Info, Jeton};
use recif_core::entree::attr;
use recif_core::noms::nom_que_windows_change;

use super::demandes::{DemandeApercu, Lire, Lu, Quoi};
use super::{
    animation, archive, dossier, image, modele3d, office, pages, police, programme, son, texte,
    vectoriel, video,
};
use crate::incidents::signaler;

/// Ce que peut prendre le décodage d'un bloc d'une image venue d'un hôte distant, parfois sans qu'on la demande : de quoi montrer
/// un HEIC de 50 mégapixels.
const MEMOIRE_D_AILLEURS: u64 = 256 << 20;

thread_local! {
    /// COM en MTA pour ce fil, entré à sa première lecture et gardé jusqu'à sa fin ; `None` si
    /// le fil était déjà en appartement unique (R305), ce que l'on dit une fois.
    static COM: Option<ComDuFil> = ComDuFil::initialiser()
        .inspect_err(|e| signaler(format_args!("L'aperçu ne peut pas entrer dans COM : {e}")))
        .ok();
}

/// Le lecteur de l'aperçu : les PDF par leur processus `atelier`, qui ouvre lui-même le fichier (un
/// partage absent n'arrête que lui, R423), le reste ici.
pub fn tous(atelier: Arc<Atelier>) -> Lire {
    Arc::new(move |demande, jeton| match (&demande.quoi, demande.genre) {
        (Quoi::Contenu { .. }, Genre::Pdf) if !se_lit_ailleurs(demande) => {
            pages::lire(&demande.chemin, &atelier, jeton)
        }
        (
            Quoi::Page {
                document,
                numero,
                taille,
            },
            _,
        ) => pages::lire_une_page(document, *numero, *taille, &atelier, jeton),
        (Quoi::Vue3d(vue), _) => (modele3d::dessiner(vue, jeton), Vec::new()),
        _ => lire(demande, jeton),
    })
}

/// Les lecteurs, dont ceux de Windows, liraient un autre élément : rien ne se montre plutôt que lui.
fn se_lit_ailleurs(demande: &DemandeApercu) -> bool {
    nom_que_windows_change(&demande.chemin).is_some()
}

/// Lit `demande` : un fichier absent ou que l'on ne peut pas ouvrir est illisible, un fichier de
/// 0 octet est vide ; sinon, le lecteur de son genre. Un genre que rien ne lit garde sa fiche.
///
/// Rien de ce qui est resté dans le nuage ne se lit : le lire le téléchargerait (R396).
pub fn lire(demande: &DemandeApercu, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    if !COM.with(Option::is_some) {
        return (Err(Echec::Illisible), Vec::new());
    }
    if se_lit_ailleurs(demande) {
        return (Err(Echec::Illisible), Vec::new());
    }
    match fs::metadata(&demande.chemin) {
        Err(_) => return (Err(Echec::Illisible), Vec::new()),
        Ok(meta) if attr::dans_le_nuage(meta.file_attributes()) => {
            return (Err(Echec::DansLeNuage), Vec::new());
        }
        // Windows donne 0 octet à un dossier : seul un fichier peut être vide.
        Ok(meta) if meta.is_file() && meta.len() == 0 => return (Err(Echec::Vide), Vec::new()),
        Ok(_) => {}
    }
    let (lu, infos) = aiguiller(demande, jeton);
    (lu.or_else(fiche_sans_lecteur), infos)
}

/// Le lecteur du genre de la demande ; chaque tâche de lecteur y branche le sien.
fn aiguiller(demande: &DemandeApercu, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    let chemin = &demande.chemin;
    match (&demande.quoi, demande.genre) {
        (Quoi::Contenu { cadre, echelle }, Genre::Image) => {
            let memoire = match demande.d_ailleurs {
                true => MEMOIRE_D_AILLEURS,
                false => u64::MAX,
            };
            let (cadre, echelle) = (cadre.voulu, echelle.valeur());
            image::lire(chemin, cadre, echelle, Fiche::Photo, memoire, jeton)
        }
        (Quoi::Contenu { cadre, echelle }, Genre::Animation) => {
            let bornes = Bornes::default();
            animation::lire(chemin, cadre.voulu, echelle.valeur(), &bornes, jeton)
        }
        (Quoi::Contenu { cadre, .. }, Genre::Vectoriel) => vectoriel::lire(chemin, *cadre, jeton),
        // Un genre inconnu est peut-être du texte (R269).
        (Quoi::Contenu { .. }, Genre::Texte | Genre::Code | Genre::Autre) => {
            texte::lire(chemin, demande.genre, jeton)
        }
        (Quoi::Contenu { .. }, Genre::Markdown) => texte::lire_markdown(chemin, jeton),
        (Quoi::Contenu { .. }, Genre::Programme) => programme::lire(chemin),
        (Quoi::Contenu { .. }, Genre::Raccourci) => programme::lire_un_raccourci(chemin),
        (Quoi::Contenu { .. }, Genre::Video) => video::lire(chemin),
        (Quoi::Contenu { .. }, Genre::Office) => office::lire(chemin, jeton),
        (Quoi::Contenu { echelle, .. }, Genre::Son) => son::lire(chemin, *echelle, jeton),
        (Quoi::Onde, _) => (son::lire_l_onde(chemin, jeton), Vec::new()),
        (Quoi::Contenu { .. }, Genre::Archive) => archive::lire(chemin, jeton),
        (Quoi::Contenu { cadre, echelle }, Genre::Police) => {
            police::lire(chemin, cadre.voulu.0, echelle.valeur(), jeton)
        }
        (Quoi::Contenu { .. }, Genre::Modele3d) => modele3d::lire(chemin, jeton),
        (Quoi::Parcours, _) => (
            dossier::lire_les_enfants(chemin, demande.voir_caches, jeton),
            Vec::new(),
        ),
        (Quoi::Taille, _) => (
            dossier::lire_l_arbre(chemin, demande.voir_caches, jeton),
            Vec::new(),
        ),
        // Un GIF ne se zoome que lu comme une image fixe, par WIC : sa région aussi (R267).
        (Quoi::Region { region, sortie }, Genre::Image | Genre::Animation) => {
            image::lire_region(chemin, *region, *sortie, jeton)
        }
        // Jamais par WIC, qui ne lit pas le SVG (R300).
        (Quoi::Region { region, sortie }, Genre::Vectoriel) => {
            vectoriel::lire_region(chemin, *region, *sortie, jeton)
        }
        _ => (Err(Echec::SansLecteur), Vec::new()),
    }
}

/// Rien ici ne sait lire le fichier : ce n'est pas une erreur, il garde sa fiche (R266, R269).
fn fiche_sans_lecteur(echec: Echec) -> Result<Lu, Echec> {
    match echec {
        Echec::SansLecteur => Ok(Lu::Rien),
        autre => Err(autre),
    }
}
