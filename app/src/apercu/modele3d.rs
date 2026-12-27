//! Un modèle 3D dans l'aperçu (R287) : son fichier se lit une fois, puis chaque angle se dessine depuis
//! le maillage gardé. Une seule image se dessine à la fois : tant qu'elle n'est pas revenue, on ne
//! retient que le dernier angle voulu, et l'image d'avant reste. Un modèle trop lourd pour suivre le
//! pointeur se dessine sans lisser ses bords tant qu'on le tient, et net dès qu'on le lâche.

use std::path::Path;

use recif_apercu::Echec;
use recif_apercu::modele3d::{self, Finesse, Maillage, Pose, Teintes, dimensions};
use recif_core::apercu::{Genre, Info, Jeton, cotes_d_un_modele};
use recif_core::format::nombre;

use super::demandes::{Lu, Partage, Quoi, ReponseApercu, Sorte};
use super::image::tampon;
use super::{Apercu, EtatApercu, horloge, texte};
use crate::pixels::Pixels;

/// L'angle de départ, en dixièmes de degré : de trois quarts, un peu d'en haut.
const LACET: f32 = 300.0;
const TANGAGE: f32 = 200.0;
/// Au-delà, le modèle passerait sur sa tête, et le glisser tournerait à l'envers.
const TANGAGE_MAX: f32 = 890.0;
/// Les dixièmes de degré que tourne le modèle par pixel logique du glisser.
const PAR_PIXEL: f32 = 5.0;
const TOUR: f32 = 3600.0;
/// Ce qu'un cran de molette agrandit, et le plus grand zoom.
const CRAN: f32 = 1.25;
const ZOOM_MAX: f32 = 8.0;
/// Le temps d'une image nette au-delà duquel le modèle ne suivrait plus le pointeur.
const FLUIDE_MS: u32 = 33;

/// Une image d'un modèle, à dessiner.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Vue3d {
    pub maillage: Partage<Maillage>,
    /// En dixièmes de degré.
    pub lacet: i32,
    pub tangage: i32,
    /// En millièmes.
    pub zoom: u32,
    /// En pixels physiques.
    pub cadre: (u32, u32),
    pub finesse: Finesse,
    pub teintes: Teintes,
}

/// Lit le modèle `chemin`, et ses infos. Un `.gltf` dont les données sont dans un autre fichier se
/// montre en texte, qu'il est.
pub fn lire(chemin: &Path, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    match modele3d::lire_modele(chemin, jeton) {
        Ok(maillage) => {
            let cotes = cotes_d_un_modele(dimensions(&maillage), maillage.unite);
            let infos = vec![
                Info::new("Triangles", nombre(maillage.triangles.len() as u64)),
                Info::new("Dimensions", cotes),
                Info::new("Format", maillage.format.to_owned()),
            ];
            (Ok(Lu::Modele(Partage::new(maillage))), infos)
        }
        Err(Echec::SansLecteur) if est_un_gltf(chemin) => texte::lire(chemin, Genre::Autre, jeton),
        Err(echec) => (Err(echec), Vec::new()),
    }
}

fn est_un_gltf(chemin: &Path) -> bool {
    chemin
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gltf"))
}

/// Dessine `vue`, sans rien relire.
pub fn dessiner(vue: &Vue3d, jeton: &Jeton) -> Result<Lu, Echec> {
    let pose = Pose {
        lacet_deg: vue.lacet as f32 / 10.0,
        tangage_deg: vue.tangage as f32 / 10.0,
        zoom: vue.zoom as f32 / 1000.0,
    };
    let image = modele3d::dessiner(
        &vue.maillage,
        pose,
        vue.cadre,
        vue.finesse,
        vue.teintes,
        jeton,
    )?;
    Ok(Lu::Vue3d(tampon(&image)))
}

/// Comment se voit le modèle montré. Un autre sujet repart de l'angle de départ ; la vue en grand et
/// une relecture gardent le leur.
#[derive(Debug)]
pub struct ModeleMontre {
    /// En dixièmes de degré, avec leur reste : un écran à 150 % glisse par fractions de pixel.
    lacet: f32,
    tangage: f32,
    zoom: f32,
    /// On le fait tourner : le bouton n'est pas relâché.
    tenu: bool,
    image: Option<Pixels>,
    /// Pourquoi il n'a pas d'image.
    echec: Option<Echec>,
    /// La dernière vue dessinée, ou qui n'a pas pu l'être : elle ne se redemande pas.
    dessinee: Option<Vue3d>,
    /// Le temps de la dernière image nette.
    nette_ms: u32,
}

impl Default for ModeleMontre {
    fn default() -> Self {
        Self {
            lacet: LACET,
            tangage: TANGAGE,
            zoom: 1.0,
            tenu: false,
            image: None,
            echec: None,
            dessinee: None,
            nette_ms: 0,
        }
    }
}

impl ModeleMontre {
    pub fn image(&self) -> Option<&Pixels> {
        self.image.as_ref()
    }

    pub fn echec(&self) -> Option<Echec> {
        self.echec
    }

    /// 1 quand le modèle tient dans le cadre.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Rend son image et son maillage ; il garde son angle.
    pub(super) fn lacher(&mut self) {
        self.tenu = false;
        self.image = None;
        self.echec = None;
        self.dessinee = None;
    }

    /// D'une vue à l'autre, il reprend sa taille ; le bouton se relâchera sur celle qui n'est plus là.
    pub(super) fn changer_de_vue(&mut self) {
        self.zoom = 1.0;
        self.tenu = false;
    }
}

impl EtatApercu {
    /// Le maillage du modèle montré.
    pub fn maillage(&self) -> Option<&Partage<Maillage>> {
        match &self.lu {
            Some(Ok(Lu::Modele(maillage))) => Some(maillage),
            _ => None,
        }
    }
}

impl Apercu {
    /// Les couleurs du thème, connues avant chaque dessin.
    pub fn teindre(&mut self, teintes: Teintes) {
        if self.teintes.replace(teintes) != Some(teintes) {
            self.suivre_le_modele();
        }
    }

    /// Un glisser de `dx`, `dy` pixels logiques : le devant du modèle suit le pointeur.
    pub fn tourner(&mut self, (dx, dy): (f32, f32)) {
        if self.etat.maillage().is_none() {
            return;
        }
        let modele = &mut self.etat.modele;
        modele.tenu = true;
        modele.lacet = (modele.lacet + dx * PAR_PIXEL).rem_euclid(TOUR);
        modele.tangage = (modele.tangage + dy * PAR_PIXEL).clamp(-TANGAGE_MAX, TANGAGE_MAX);
        self.suivre_le_modele();
    }

    /// Le bouton est relâché, ou la fenêtre a perdu le clavier : l'image redevient nette.
    pub fn lacher_modele(&mut self) {
        self.etat.modele.tenu = false;
        self.suivre_le_modele();
    }

    /// `crans` de molette : le modèle grandit autour de son centre, qui reste au milieu du cadre.
    pub(super) fn agrandir_le_modele(&mut self, crans: f32) {
        let modele = &mut self.etat.modele;
        modele.zoom = (modele.zoom * CRAN.powf(crans)).clamp(1.0, ZOOM_MAX);
        self.suivre_le_modele();
    }

    /// Le double-clic : l'angle et la taille du départ.
    pub(super) fn redresser_le_modele(&mut self) {
        let modele = &mut self.etat.modele;
        (modele.lacet, modele.tangage, modele.zoom) = (LACET, TANGAGE, 1.0);
        self.suivre_le_modele();
    }

    /// Demande l'image du modèle montré, si celle montrée n'est pas la bonne et qu'aucune ne se
    /// dessine : la réponse de celle-ci demandera la suivante. Sans modèle, son image s'en va.
    pub(super) fn suivre_le_modele(&mut self) {
        if self.etat.maillage().is_none() {
            self.etat.modele.lacher();
            self.voulues.retirer(Sorte::Angle);
            return;
        }
        if !self.est_visible() || self.voulues.attend(Sorte::Angle) {
            return;
        }
        let Some(vue) = self.vue_du_modele() else {
            return;
        };
        // Une image nette sert aussi tant qu'on tient le modèle.
        let nette = Vue3d {
            finesse: Finesse::Nette,
            ..vue.clone()
        };
        let montree = self.etat.modele.dessinee.as_ref();
        if montree.is_some_and(|montree| *montree == vue || *montree == nette) {
            return;
        }
        if let Some(demande) = self.demande(Quoi::Vue3d(vue)) {
            self.voulues.vouloir(demande);
            self.faire_lire();
        }
    }

    /// L'image que demandent l'angle, le cadre et le thème ; aucune tant que l'un d'eux manque.
    fn vue_du_modele(&self) -> Option<Vue3d> {
        let maillage = self.etat.maillage()?.clone();
        let cadre = self.etat.cadre_px();
        if cadre.0 == 0 || cadre.1 == 0 {
            return None;
        }
        let modele = &self.etat.modele;
        let finesse = if modele.tenu && modele.nette_ms > FLUIDE_MS {
            Finesse::Rapide
        } else {
            Finesse::Nette
        };
        Some(Vue3d {
            maillage,
            lacet: modele.lacet.round() as i32,
            tangage: modele.tangage.round() as i32,
            zoom: (modele.zoom * 1000.0).round() as u32,
            cadre,
            finesse,
            teintes: self.teintes?,
        })
    }

    /// Une image revenue se montre, même si l'angle a avancé depuis : jetée, un modèle lourd
    /// resterait figé tant qu'on le tourne. Puis la dernière voulue part. En échec, l'image d'avant
    /// reste.
    pub(super) fn recevoir_la_vue_3d(&mut self, reponse: ReponseApercu) {
        let Quoi::Vue3d(vue) = reponse.demande.quoi else {
            return;
        };
        let modele = &mut self.etat.modele;
        match reponse.lu {
            Ok(Lu::Vue3d(image)) => {
                modele.image = Some(Pixels::from(image));
                modele.echec = None;
                if vue.finesse == Finesse::Nette {
                    modele.nette_ms = horloge::duree_d_un_dessin(reponse.duree_ms);
                }
            }
            Ok(_) => modele.echec = Some(Echec::Illisible),
            Err(echec) => modele.echec = Some(echec),
        }
        modele.dessinee = Some(vue);
        self.suivre_le_modele();
    }
}
