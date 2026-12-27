//! Les documents Office de l'aperçu, côté liaison (R279, R295) : les ordres de l'aperçu vont à leur
//! gestionnaire, sa fenêtre enfant suit la place du média, et Récif garde le clavier.

use std::io;
use std::time::Duration;

use recif_apercu::office::{EvenementOffice, Teintes};
use recif_sys::fenetre_enfant;
use recif_ui::{Balise, FenetrePrincipale, Rect};
use slint::ComponentHandle;

use super::video::parent_de;
use crate::apercu::enfants::place_de_l_enfant;
use crate::apercu::horloge;
use crate::clavier::{Touche, ToucheGrand};
use crate::exterieur::{self, OrdreOffice};
use crate::incidents::signaler;
use crate::journal;
use crate::liaison::Liaison;

/// Les touches qu'un document peut rendre à Récif (`EvenementOffice::Touche`).
const ENTREE: u16 = 0x0D;
const ECHAP: u16 = 0x1B;
const ESPACE: u16 = 0x20;
const GAUCHE: u16 = 0x25;
const DROITE: u16 = 0x27;

impl Liaison {
    /// Le gestionnaire d'Office annonce quelque chose.
    pub(in crate::liaison) fn recevoir_d_office(&mut self, evenement: &EvenementOffice) {
        if journal::detaille() {
            journal::debug(format_args!("aperçu : Office, {evenement:?}"));
        }
        match evenement {
            EvenementOffice::Libere => self.enfants_liberes(|enfants| enfants.office_libere()),
            EvenementOffice::Retire => {
                self.apercu
                    .recevoir_d_office(evenement, horloge::maintenant());
                self.verifier_les_attendus();
            }
            EvenementOffice::Perdu => {
                self.apercu
                    .recevoir_d_office(evenement, horloge::maintenant());
                self.peindre_l_apercu();
            }
            EvenementOffice::Touche(code) => self.touche_d_un_document(*code),
            EvenementOffice::BasculerApercu => self.basculer_apercu(),
            EvenementOffice::Montre | EvenementOffice::Aucun | EvenementOffice::Echec => {
                self.garder_le_clavier();
                self.apercu
                    .recevoir_d_office(evenement, horloge::maintenant());
                self.peindre_l_apercu();
            }
        }
    }

    /// Excel prend le clavier de la fenêtre où il se montre : elle le reprend, si elle l'avait.
    fn garder_le_clavier(&mut self) {
        if std::mem::take(&mut self.panneau_apercu.clavier_a_garder)
            && let Ok(Some(fenetre)) = parent_de(self.numero)
        {
            fenetre_enfant::reprendre_le_clavier(fenetre);
        }
    }

    /// Une touche tapée dans un document fait ce qu'elle fait dans Récif.
    fn touche_d_un_document(&mut self, code: u16) {
        if self.apercu.en_grand() {
            match code {
                ESPACE | ECHAP => self.touche_en_grand(ToucheGrand::Fermer),
                GAUCHE => self.touche_en_grand(ToucheGrand::Voisin(-1)),
                DROITE => self.touche_en_grand(ToucheGrand::Voisin(1)),
                ENTREE => self.touche_en_grand(ToucheGrand::Ouvrir),
                _ => {}
            }
            return;
        }
        // Échap et les flèches de côté ne font rien dans la liste.
        match code {
            ESPACE => self.touche(Touche::EnGrand),
            ENTREE => self.touche(Touche::Ouvrir),
            _ => {}
        }
    }

    /// Le thème a changé : ce que Rust peint dans ses couleurs le suit. Une fenêtre qui ne se voit pas ne se réveille
    /// pas : elle les relira avant de se montrer. Une vidéo en cours garde son fond (R2828).
    pub(crate) fn suivre_le_theme(&mut self) {
        if self.panneau_apercu.fenetre_visible {
            self.peindre_l_apercu();
        }
    }

    /// Accorde le gestionnaire d'Office à ce que l'aperçu montre ; le délai avant d'y revenir.
    pub(super) fn conduire_les_documents(&mut self, maintenant: Duration) -> Option<Duration> {
        let teintes = self.ui.upgrade().map(|ui| teintes_de(&ui))?;
        let parent = parent_de(self.numero);
        let (ordres, delai) = self
            .apercu
            .suivre_les_documents(teintes, parent.is_ok(), maintenant);
        for ordre in ordres {
            if let Err(e) = self.donner_a_office(ordre, parent.ok().flatten()) {
                signaler(format_args!(
                    "aperçu : le document n'a pas de fenêtre où se montrer : {e}"
                ));
                self.apercu
                    .recevoir_d_office(&EvenementOffice::Echec, maintenant);
                return Some(Duration::ZERO);
            }
        }
        delai
    }

    /// Donne `ordre` au gestionnaire ; un document reçoit d'abord l'enfant de `parent` où il se
    /// montrera, déjà à sa place, encore caché.
    fn donner_a_office(&mut self, mut ordre: OrdreOffice, parent: Option<isize>) -> io::Result<()> {
        if let OrdreOffice::Montrer { hwnd, teintes, .. } = &mut ordre
            && let Some(parent) = parent
        {
            let enfant = &mut self.panneau_apercu.enfants.office;
            *hwnd = Some(enfant.porter(parent, teintes.fond)?);
            self.poser_le_document();
            self.panneau_apercu.enfants.office.occuper();
            self.panneau_apercu.clavier_a_garder = fenetre_enfant::a_le_clavier(parent);
        }
        if let OrdreOffice::Teindre(teintes) = &ordre {
            self.panneau_apercu.enfants.office.teindre(teintes.fond);
        }
        exterieur::avec(|e| e.office(self.numero, ordre));
        Ok(())
    }

    /// Un cran de molette sur le média ; vrai si un document le prend.
    pub(super) fn defiler_le_document(&self, crans: f32, en_largeur: bool, x: f32, y: f32) -> bool {
        let ordre = self.apercu.defiler_le_document(crans, en_largeur, (x, y));
        let pris = ordre.is_some();
        if let Some(ordre) = ordre {
            exterieur::avec(|e| e.office(self.numero, ordre));
        }
        pris
    }

    /// Pose la fenêtre enfant sur tout le média ; elle se montre avec son document, si rien ne passe
    /// devant.
    pub(super) fn poser_le_document(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let etat = self.apercu.etat();
        // Sans zone annoncée, celle du panneau est d'avant la vue en grand, ou d'après elle.
        let zone = if etat.zone == (0.0, 0.0) {
            Rect::default()
        } else {
            self.panneau_apercu.zone.clone()
        };
        let echelle = ui.window().scale_factor();
        let montre = etat.office.est_montre();
        let recouvert = self.panneau_apercu.recouvert;
        self.panneau_apercu.enfants.office.poser(
            place_de_l_enfant(zone.clone(), false, true, echelle),
            place_de_l_enfant(zone, recouvert, montre, echelle).is_some(),
        );
    }
}

/// Les couleurs du média et de son texte.
fn teintes_de(ui: &FenetrePrincipale) -> Teintes {
    let balise = ui.global::<Balise>();
    let teinte = |couleur: slint::Color| {
        let couleur = couleur.to_argb_u8();
        u32::from_be_bytes([0, couleur.red, couleur.green, couleur.blue])
    };
    Teintes {
        fond: teinte(balise.get_ecran()),
        texte: teinte(balise.get_texte()),
    }
}
