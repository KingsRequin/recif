//! Un son dans l'aperçu (R273, dessin D), lu en deux temps : ses étiquettes et sa pochette, montrées
//! tout de suite, puis sa forme d'onde, qui demande de le décoder en entier. Rien ne s'entend avant
//! un clic sur Lire (`video/lecture.rs`), et aucun processus ne naît avant lui.
//!
//! Une vidéo sans image se présente ainsi, avec sa famille et ses infos (R463).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use recif_apercu::Echec;
use recif_apercu::proprietes::{infos_d_un_son, infos_d_une_video};
use recif_apercu::son::{Etiquettes, etiquettes, onde};
use recif_core::apercu::cadrage::Placement;
use recif_core::apercu::{Genre, Info, Jeton, genre_de};

use super::demandes::Echelle;
use super::image::tampon;
use super::video::BARRE;
use super::{Apercu, EtatApercu, Lu, Quoi, ReponseApercu};
use crate::incidents::signaler;
use crate::journal;
use crate::pixels::Pixels;

/// Le côté de la pochette, ou du pictogramme qui la remplace.
const POCHETTE: f32 = 96.0;
const ONDE: f32 = 64.0;
/// Sous la tête, puis sous l'onde.
const SOUS_LA_TETE: f32 = 14.0;
const SOUS_L_ONDE: f32 = 8.0;
/// En grand, l'onde ne s'étire pas d'un bord à l'autre.
const LARGEUR_MAX: f32 = 800.0;

/// Ce qu'un son montre avant son onde.
#[derive(Debug, Clone, PartialEq)]
pub struct SonLu {
    /// Sans titre, il prend le nom du fichier.
    pub titre: Option<String>,
    /// « artiste · album · année », ce qui est connu.
    pub sous_titre: String,
    /// À ses pixels, pour l'échelle `echelle`.
    pub pochette: Option<Pixels>,
    /// En secondes ; 0 si Windows ne la connaît pas.
    pub duree: f64,
    pub echelle: Echelle,
}

impl SonLu {
    pub(super) fn nouveau(lues: Etiquettes, duree: f64, echelle: Echelle) -> Self {
        let annee = lues.annee.map(|annee| annee.to_string());
        let connus: Vec<String> = [lues.artiste, lues.album, annee]
            .into_iter()
            .flatten()
            .collect();
        Self {
            titre: lues.titre,
            sous_titre: connus.join(" · "),
            pochette: lues
                .pochette
                .map(|pochette| Pixels::from(tampon(&pochette))),
            duree,
            echelle,
        }
    }
}

/// Les étiquettes, la pochette et les infos du son `chemin`, pour un écran à l'échelle `echelle`.
pub(super) fn lire(
    chemin: &Path,
    echelle: Echelle,
    jeton: &Jeton,
) -> (Result<Lu, Echec>, Vec<Info>) {
    let cote = (POCHETTE * echelle.valeur()).round() as u32;
    // Des étiquettes abîmées ne privent pas le son du reste.
    let lues = catch_unwind(AssertUnwindSafe(|| etiquettes(chemin, cote, jeton)));
    let lues = lues.unwrap_or_else(|_| {
        signaler(format_args!(
            "Aperçu de {} : les étiquettes ont fait paniquer leur lecteur",
            journal::element(chemin, false)
        ));
        Etiquettes::default()
    });
    if jeton.perime() {
        return (Err(Echec::Annule), Vec::new());
    }
    let (duree, mut infos) = infos_d_un_son(chemin);
    if chemin
        .file_name()
        .is_some_and(|n| genre_de(n) == Genre::Video)
    {
        let (_, video) = infos_d_une_video(chemin);
        infos.retain(|info| video.iter().all(|v| v.libelle != info.libelle));
        infos.splice(0..0, video);
    }
    (Ok(Lu::Son(SonLu::nouveau(lues, duree, echelle))), infos)
}

/// La forme d'onde du son `chemin`.
pub(super) fn lire_l_onde(chemin: &Path, jeton: &Jeton) -> Result<Lu, Echec> {
    onde(chemin, jeton).map(|pics| Lu::Onde(pics.into()))
}

/// Où se posent un son et sa barre, en pixels logiques du média, sur des pixels entiers de l'écran.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaceSon {
    /// La pochette, et le titre à sa droite.
    pub tete: Placement,
    /// Aucune dans un média trop bas : la barre porte alors la piste.
    pub onde: Option<Placement>,
    pub barre: Placement,
}

impl EtatApercu {
    pub fn son_lu(&self) -> Option<&SonLu> {
        match &self.lu {
            Some(Ok(Lu::Son(son))) => Some(son),
            _ => None,
        }
    }

    /// La place du son montré, centré dans le média.
    pub fn place_du_son(&self) -> Option<PlaceSon> {
        self.son_lu()?;
        let zone = self.cadre().zone;
        let net = |c: f32| (c * self.echelle).round() / self.echelle;
        let dans = |c: f32| (c * self.echelle).floor() / self.echelle;
        let largeur = dans(zone.0.min(LARGEUR_MAX));
        let x = dans((zone.0 - largeur) / 2.0);
        let bande = |y: f32, hauteur: f32| Placement {
            x,
            y: net(y),
            largeur,
            hauteur: net(hauteur),
        };
        let hauteur = POCHETTE + SOUS_LA_TETE + ONDE + SOUS_L_ONDE + BARRE;
        if zone.1 >= hauteur {
            let haut = dans((zone.1 - hauteur) / 2.0);
            let onde = haut + POCHETTE + SOUS_LA_TETE;
            return Some(PlaceSon {
                tete: bande(haut, POCHETTE),
                onde: Some(bande(onde, ONDE)),
                barre: bande(onde + ONDE + SOUS_L_ONDE, BARRE),
            });
        }
        let haut = dans((zone.1 - POCHETTE - SOUS_L_ONDE - BARRE) / 2.0);
        Some(PlaceSon {
            tete: bande(haut, POCHETTE),
            onde: None,
            barre: bande(haut + POCHETTE + SOUS_L_ONDE, BARRE),
        })
    }
}

impl Apercu {
    /// Un son vient d'être lu : son onde se demande, une fois par état du fichier, et sa pochette se
    /// refait si l'échelle a changé pendant la lecture.
    pub(super) fn suivre_le_son(&mut self) {
        if self.etat.son_lu().is_none() {
            return;
        }
        if self.a_relire_pour_le_cadre() {
            self.demander();
        }
        if let Some(demande) = self.demande(Quoi::Onde)
            && !self.voulues.est_voulue(&demande)
        {
            self.voulues.vouloir(demande);
            self.faire_lire();
        }
    }

    /// L'onde est réduite, ou ne se fera pas ; une relecture en échec laisse celle qui est montrée,
    /// comme les étiquettes. Une relecture retenue part maintenant (R314).
    pub(super) fn recevoir_l_onde(&mut self, reponse: ReponseApercu) -> bool {
        let onde = match reponse.lu {
            Ok(Lu::Onde(pics)) => Ok(pics),
            Ok(_) => Err(Echec::SansLecteur),
            Err(echec) => Err(echec),
        };
        let garder = onde.is_err() && matches!(self.etat.onde, Some(Ok(_)));
        if !garder {
            self.etat.onde = Some(onde);
        }
        self.relire_si_retenu();
        !garder
    }

    /// Le lecteur ne trouve pas d'image dans la vidéo montrée : elle se présente comme un son.
    pub(super) fn presenter_comme_un_son(&mut self) {
        self.etat.sans_image = true;
        self.poser_le_contenu(None);
        self.suivre_les_illustrations();
        self.demander();
    }
}

/// Une onde partagée avec le panneau : la même, c'est la même adresse.
pub type Pics = Arc<[u8]>;
