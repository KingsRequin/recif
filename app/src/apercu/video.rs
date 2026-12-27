//! La vidéo de l'aperçu (R275 à R278) : où elle se pose, et où en est sa lecture, comme celle d'un
//! son. Le lecteur est dans un autre processus (`mpv.rs`) : la [`Lecture`] dit les ordres à lui
//! donner, d'après ce que l'aperçu montre, et prend ce qu'il annonce.
//!
//! Un son ne se lit qu'au clic. Une vidéo part seule, muette, et repart ainsi chaque fois que le sujet revient. Un autre sujet, ou un
//! aperçu qui ne se voit plus, l'arrête ; le processus finit 30 s après, ou tout de suite avec sa
//! fenêtre. L'affiche, la vignette de Windows, tient la place exacte de la vidéo jusqu'à sa première
//! image, et chaque fois que la fenêtre enfant se cache.

mod lecture;

use std::path::Path;
use std::time::Duration;

use recif_apercu::Echec;
use recif_apercu::proprietes::{Film, infos_d_une_video};
use recif_apercu::video::{EvenementLecteur, ModeLecture};
use recif_core::apercu::cadrage::{Placement, taille_decodee};
use recif_core::apercu::{Info, Sujet};

use super::{Apercu, EtatApercu, Lu, Visibilite};
use crate::exterieur::OrdreLecteur;
pub use lecture::Lecture;
use lecture::Voulu;
pub(super) use lecture::{AVANT_DE_LIRE, FENETRE_OCCUPEE};

/// La barre de lecture (dessin D) et l'écart qui la sépare de la vidéo.
pub const BARRE: f32 = 40.0;
const ECART: f32 = 8.0;
/// La largeur que garde la barre sous une vidéo plus étroite, si le média l'a.
const BARRE_AU_MOINS: f32 = 320.0;
/// Lit ce que Windows sait de la vidéo `chemin`.
pub fn lire(chemin: &Path) -> (Result<Lu, Echec>, Vec<Info>) {
    let (film, infos) = infos_d_une_video(chemin);
    (Ok(Lu::Video(film)), infos)
}

/// Où se posent la vidéo et sa barre, en pixels logiques du média, sur des pixels entiers de
/// l'écran.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaceVideo {
    pub video: Placement,
    pub barre: Placement,
}

impl EtatApercu {
    /// Le film montré, et la place qu'il a, en pixels de l'écran : le média moins la barre.
    fn film(&self) -> Option<(&Film, (u32, u32))> {
        let Some(Ok(Lu::Video(film))) = &self.lu else {
            return None;
        };
        let (largeur, hauteur) = self.cadre_px();
        let dessous = ((BARRE + ECART) * self.echelle).round() as u32;
        let cadre = (largeur, hauteur.saturating_sub(dessous));
        (cadre.0 > 0 && cadre.1 > 0).then_some((film, cadre))
    }

    /// La taille de l'affiche à demander, en pixels de l'écran : celle de la vidéo, ajustée à sa place
    /// sans dépasser ses pixels réels, comme une image (R266) ; sans taille connue, toute la place.
    pub(super) fn taille_de_l_affiche(&self) -> Option<(u32, u32)> {
        let (film, cadre) = self.film()?;
        Some(
            film.taille
                .map_or(cadre, |t| taille_decodee(t, cadre, self.echelle)),
        )
    }

    /// La taille de la vidéo montrée, en pixels de l'écran. Quand Windows ne la connaît pas, elle a
    /// les proportions de son affiche ; sans affiche, toute la place, où mpv l'ajuste.
    fn taille_de_la_video(&self) -> Option<(u32, u32)> {
        let (film, cadre) = self.film()?;
        if film.taille.is_some() {
            return self.taille_de_l_affiche();
        }
        let affiche = self.illustrations.first().and_then(|i| i.image.as_ref());
        Some(affiche.map_or(cadre, |affiche| {
            let [l, h, cadre_l, cadre_h] =
                [affiche.taille().0, affiche.taille().1, cadre.0, cadre.1].map(f64::from);
            let echelle = (cadre_l / l).min(cadre_h / h);
            let cote = |n: f64| ((n * echelle).round() as u32).max(1);
            (cote(l), cote(h))
        }))
    }

    /// La position et la durée de la vidéo ou du son montré, en secondes ; tant que mpv ne dit pas la
    /// durée, celle de Windows.
    pub fn temps_du_media(&self) -> (f64, f64) {
        let duree = match &self.lu {
            Some(Ok(Lu::Video(film))) if self.lecture.duree <= 0.0 => film.duree,
            Some(Ok(Lu::Son(son))) if self.lecture.duree <= 0.0 => son.duree,
            _ => self.lecture.duree,
        };
        (self.lecture.position, duree)
    }

    /// La place de la vidéo montrée et de sa barre, centrées ensemble dans le média.
    pub fn place_de_la_video(&self) -> Option<PlaceVideo> {
        let (l, h) = self.taille_de_la_video()?;
        let (largeur, hauteur) = (l as f32 / self.echelle, h as f32 / self.echelle);
        let zone = self.cadre().zone;
        let net = |c: f32| (c * self.echelle).floor() / self.echelle;
        let y = net((zone.1 - hauteur - ECART - BARRE) / 2.0);
        let barre = net(largeur.max(BARRE_AU_MOINS.min(zone.0)));
        Some(PlaceVideo {
            video: Placement {
                x: net((zone.0 - largeur) / 2.0),
                y,
                largeur,
                hauteur,
            },
            barre: Placement {
                x: net((zone.0 - barre) / 2.0),
                y: y + hauteur + ECART,
                largeur: barre,
                hauteur: BARRE,
            },
        })
    }
}

impl Apercu {
    /// Accorde le lecteur à ce que l'aperçu montre : les ordres à lui donner, et le délai avant
    /// d'y revenir. `fond`, la couleur derrière l'image ; `prete`, la fenêtre peut porter la vidéo.
    pub fn suivre_la_lecture(
        &mut self,
        fond: u32,
        prete: bool,
        maintenant: Duration,
    ) -> (Vec<OrdreLecteur>, Option<Duration>) {
        let suspendu = self.lecteur_suspendu();
        let visible = self.est_visible() && !suspendu;
        let etat = &mut self.etat;
        let mode = match &etat.lu {
            Some(Ok(Lu::Video(_))) => Some(ModeLecture::Video),
            Some(Ok(Lu::Son(_))) => Some(ModeLecture::Son),
            _ => None,
        };
        let media = match (&etat.sujet, mode) {
            (Sujet::Fichier { element, .. }, Some(mode)) if visible => {
                Some(((etat.numero_du_sujet, mode), element.chemin.as_path()))
            }
            _ => None,
        };
        etat.lecture.suivre(&Voulu {
            media,
            a_quitter: suspendu || self.visibilite == Visibilite::FenetreCachee,
            fond,
            prete,
            maintenant,
        })
    }

    /// Le lecteur annonce `evenement`.
    pub fn recevoir_du_lecteur(&mut self, evenement: EvenementLecteur, maintenant: Duration) {
        let video = (self.etat.numero_du_sujet, ModeLecture::Video);
        if evenement == EvenementLecteur::RienALire && self.etat.lecture.tient(video) {
            self.presenter_comme_un_son();
            return;
        }
        self.etat.lecture.recevoir(evenement, maintenant);
    }

    /// Le bouton Lire ou Pause ; à la fin, le média repart du début.
    pub fn lire_ou_pause(&mut self, maintenant: Duration) -> Vec<OrdreLecteur> {
        self.etat.lecture.lire_ou_pause(maintenant)
    }

    /// Le bouton du son : rien d'autre ne le rétablit.
    pub fn basculer_son(&mut self) -> Vec<OrdreLecteur> {
        self.etat.lecture.basculer_son()
    }

    /// Un clic sur la piste ou sur l'onde, à `part` (0 à 1) du média.
    pub fn aller_a(&mut self, part: f32, maintenant: Duration) -> Vec<OrdreLecteur> {
        let (_, duree) = self.etat.temps_du_media();
        self.etat.lecture.aller_a(part, duree, maintenant)
    }
}
