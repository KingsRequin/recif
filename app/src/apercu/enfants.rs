//! Les fenêtres enfants d'une fenêtre de Récif (R277), l'une où mpv dessine, l'autre pour les documents
//! Office : leur place, et l'ordre dans lequel elles finissent (R295). Il n'y en a qu'une de chaque par
//! fenêtre de Récif : une autre ferait renaître mpv.

use std::io;

use recif_apercu::video::ModeLecture;
use recif_sys::fenetre_enfant::FenetreEnfant;
use recif_ui::Rect;

/// Une place en pixels physiques de la fenêtre de Récif : x, y, largeur, hauteur.
pub type PlacePx = (i32, i32, i32, i32);

/// La place de la fenêtre enfant sur `zone`, en pixels logiques de la fenêtre ; aucune, elle se
/// cache : quelque chose de Slint passe au-dessus (`recouvert`), ou elle n'a rien à montrer.
pub fn place_de_l_enfant(
    zone: Rect,
    recouvert: bool,
    montre: bool,
    echelle: f32,
) -> Option<PlacePx> {
    if recouvert || !montre || zone.largeur <= 0.0 || zone.hauteur <= 0.0 {
        return None;
    }
    let px = |logique: f32| (logique * echelle).round() as i32;
    Some((px(zone.x), px(zone.y), px(zone.largeur), px(zone.hauteur)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtatEnfants {
    Vivante,
    /// La fenêtre de Récif s'en va : ses enfants attendent que mpv et Office les aient quittées.
    EnLiberation,
    Liberee,
}

/// Une fenêtre enfant ; aucune tant que rien n'a eu à s'y montrer, ni dans les tests et le rendu.
#[derive(Default)]
pub struct Enfant {
    fenetre: Option<FenetreEnfant>,
    /// Un autre fil ou un autre processus a pu y dessiner depuis la dernière libération.
    occupee: bool,
    /// Ce que montre l'enfant : sa place, et si elle se voit.
    posee: Option<(PlacePx, bool)>,
}

impl Enfant {
    /// Quelque chose va s'y montrer : la fenêtre, sous celle de Récif `parent`, créée au besoin, au
    /// fond `fond` (`0xRRVVBB`).
    pub fn porter(&mut self, parent: isize, fond: u32) -> io::Result<isize> {
        if self.fenetre.as_ref().is_none_or(|enfant| !enfant.vit()) {
            self.fenetre = Some(FenetreEnfant::creer(parent, fond)?);
            self.posee = None;
        }
        let enfant = self.fenetre.as_ref().ok_or(io::ErrorKind::NotFound)?;
        enfant.poser_le_fond(fond);
        Ok(enfant.hwnd())
    }

    /// Son fond change, s'il y a une fenêtre.
    pub fn teindre(&self, fond: u32) {
        if let Some(enfant) = self.fenetre.as_ref().filter(|enfant| enfant.vit()) {
            enfant.poser_le_fond(fond);
        }
    }

    /// Un autre la prend.
    pub fn occuper(&mut self) {
        self.occupee = true;
    }

    /// La pose à `place`, montrée ou cachée ; sans place, elle se cache où elle est.
    pub fn poser(&mut self, place: Option<PlacePx>, montree: bool) {
        let Some(enfant) = &self.fenetre else {
            return;
        };
        let avant = self.posee;
        let place = place.or(avant.map(|(place, _)| place));
        let voulue = place.map(|place| (place, montree));
        if voulue == avant {
            return;
        }
        // Cachée avant de bouger, montrée après : elle ne se voit jamais à une place d'avant.
        if !montree {
            enfant.montrer(false);
        }
        if let Some((x, y, largeur, hauteur)) = place.filter(|p| Some(*p) != avant.map(|a| a.0)) {
            enfant.placer(x, y, largeur, hauteur);
        }
        if montree {
            enfant.montrer(true);
        }
        self.posee = voulue;
    }
}

/// Les fenêtres enfants d'une fenêtre de Récif.
pub struct Enfants {
    pub video: Enfant,
    pub office: Enfant,
    etat: EtatEnfants,
}

impl Default for Enfants {
    fn default() -> Self {
        Self {
            video: Enfant::default(),
            office: Enfant::default(),
            etat: EtatEnfants::Vivante,
        }
    }
}

impl Enfants {
    pub fn etat(&self) -> EtatEnfants {
        self.etat
    }

    /// La fenêtre de Récif, cachée, s'en va pour de bon. Vrai si mpv ou Office dessinent encore dans un
    /// enfant : elle attend [`Enfants::lecteur_libere`] et [`Enfants::office_libere`]. Sinon, elle peut
    /// se détruire.
    pub fn fermer(&mut self) -> bool {
        for enfant in [&mut self.video, &mut self.office] {
            enfant.poser(None, false);
        }
        self.etat = EtatEnfants::EnLiberation;
        self.finir_si_libre();
        self.etat == EtatEnfants::EnLiberation
    }

    /// Les enfants ne se détruisent que si la fenêtre de Récif s'en va et que tous sont libres ; sinon,
    /// le prochain les reprend.
    fn finir_si_libre(&mut self) {
        let libres = !self.video.occupee && !self.office.occupee;
        if self.etat == EtatEnfants::EnLiberation && libres {
            self.video.fenetre = None;
            self.office.fenetre = None;
            self.etat = EtatEnfants::Liberee;
        }
    }

    /// Plus aucun lecteur de ce mode ne vit.
    pub fn lecteur_libere(&mut self, mode: ModeLecture) {
        if mode == ModeLecture::Video {
            self.video.occupee = false;
            self.finir_si_libre();
        }
    }

    /// Plus rien d'Office n'y tient.
    pub fn office_libere(&mut self) {
        self.office.occupee = false;
        self.finir_si_libre();
    }
}
