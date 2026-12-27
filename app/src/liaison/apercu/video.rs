//! La vidéo et le son de l'aperçu, côté liaison (R275 à R277, R295) : les ordres de l'aperçu vont au lecteur, la
//! fenêtre enfant où mpv dessine suit la place de la vidéo, et la fenêtre de Récif ne se détruit
//! qu'après elle.

use std::io;
use std::time::Duration;

use recif_apercu::video::{EvenementLecteur, ModeLecture};
use recif_ui::{Balise, FenetrePrincipale, Rect};
use slint::ComponentHandle;

use crate::apercu::enfants::{Enfants, EtatEnfants, place_de_l_enfant};
use crate::apercu::{horloge, modele};
use crate::exterieur::{self, Exterieur, OrdreLecteur, OrdreOffice};
use crate::incidents::signaler;
use crate::liaison::{FENETRES, Liaison, agir};
use crate::{journal, onglets_fermes, vie};

impl Liaison {
    /// Le lecteur annonce quelque chose : au journal détaillé, sauf la position, qui revient dix fois
    /// par seconde et ne change que la barre.
    pub(in crate::liaison) fn recevoir_du_lecteur(&mut self, evenement: EvenementLecteur) {
        let position = matches!(evenement, EvenementLecteur::Position { .. });
        if !position && journal::detaille() {
            journal::debug(format_args!("aperçu : lecteur, {evenement:?}"));
        }
        if let EvenementLecteur::Libere(mode) = evenement {
            self.enfants_liberes(|enfants| enfants.lecteur_libere(mode));
            self.apercu.lecteur_libere();
            self.verifier_les_attendus();
            return;
        }
        self.apercu
            .recevoir_du_lecteur(evenement, horloge::maintenant());
        if position {
            self.peindre_la_barre();
        } else {
            self.peindre_l_apercu();
        }
    }

    /// Une fenêtre enfant est `lachee` ; la fenêtre de Récif qui n'attendait que cela se détruit.
    pub(super) fn enfants_liberes(&mut self, lachee: impl FnOnce(&mut Enfants)) {
        let enfants = &mut self.panneau_apercu.enfants;
        let attendue = enfants.etat() == EtatEnfants::EnLiberation;
        lachee(enfants);
        if attendue && enfants.etat() == EtatEnfants::Liberee {
            vie::fenetre_liberee(self.numero);
        }
    }

    /// Accorde le lecteur à ce que l'aperçu montre ; le délai avant d'y revenir.
    pub(super) fn conduire_la_lecture(&mut self, maintenant: Duration) -> Option<Duration> {
        let fond = self.ui.upgrade().map(|ui| fond_de(&ui))?;
        let parent = parent_de(self.numero);
        let (ordres, delai) = self
            .apercu
            .suivre_la_lecture(fond, parent.is_ok(), maintenant);
        for ordre in ordres {
            if let Err(e) = self.donner(ordre, parent.ok().flatten()) {
                signaler(format_args!(
                    "aperçu : la vidéo n'a pas de fenêtre où se dessiner : {e}"
                ));
                self.apercu
                    .recevoir_du_lecteur(EvenementLecteur::Erreur, maintenant);
                return Some(Duration::ZERO);
            }
        }
        delai
    }

    /// Donne `ordre` au lecteur de la fenêtre ; une vidéo reçoit d'abord l'enfant de `parent` où elle
    /// se dessine, déjà à sa place, encore caché.
    fn donner(&mut self, mut ordre: OrdreLecteur, parent: Option<isize>) -> io::Result<()> {
        if let OrdreLecteur::Charger {
            mode: ModeLecture::Video,
            hwnd,
            fond,
            ..
        } = &mut ordre
            && let Some(parent) = parent
        {
            *hwnd = Some(self.panneau_apercu.enfants.video.porter(parent, *fond)?);
            self.poser_l_enfant();
            self.panneau_apercu.enfants.video.occuper();
        }
        exterieur::avec(|e| e.lecteur(self.numero, ordre));
        Ok(())
    }

    /// Les ordres d'un bouton de la barre, ou de sa piste.
    fn donner_puis_peindre(&mut self, ordres: Vec<OrdreLecteur>) {
        for ordre in ordres {
            exterieur::avec(|e| e.lecteur(self.numero, ordre));
        }
        self.peindre_l_apercu();
    }

    pub(super) fn peindre_la_barre(&mut self) {
        let barre = modele::barre(self.apercu.etat());
        if self.panneau_apercu.barre.as_ref() != Some(&barre) {
            if let Some(ui) = self.ui.upgrade() {
                modele::poser_la_barre(&ui, &barre);
            }
            self.panneau_apercu.barre = Some(barre);
        }
    }

    /// Pose la fenêtre enfant sur la place de la vidéo ; elle se montre dès sa première image, si
    /// rien ne passe devant.
    pub(super) fn poser_l_enfant(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let etat = self.apercu.etat();
        // Sans zone annoncée, celle du panneau est d'avant la vue en grand, ou d'après elle.
        let place = etat.place_de_la_video().filter(|_| etat.zone != (0.0, 0.0));
        let zone = &self.panneau_apercu.zone;
        let zone = place.map_or_else(Rect::default, |place| Rect {
            x: zone.x + place.video.x,
            y: zone.y + place.video.y,
            largeur: place.video.largeur,
            hauteur: place.video.hauteur,
        });
        let echelle = ui.window().scale_factor();
        let montre = etat.lecture.a_son_image();
        let recouvert = self.panneau_apercu.recouvert;
        self.panneau_apercu.enfants.video.poser(
            place_de_l_enfant(zone.clone(), false, true, echelle),
            place_de_l_enfant(zone, recouvert, montre, echelle).is_some(),
        );
    }

    /// Quelque chose de la fenêtre passe devant l'aperçu, ou plus rien.
    fn recouvrir(&mut self, oui: bool) {
        if self.panneau_apercu.recouvert != oui {
            self.panneau_apercu.recouvert = oui;
            journal::debug(format_args!(
                "aperçu recouvert : {}",
                if oui { "oui" } else { "non" }
            ));
            self.poser_l_enfant();
            self.poser_le_document();
        }
    }

    /// Voir [`finir`]. Le lecteur et l'hôte d'Office vivent hors de la liaison, rangés par fenêtre : ils
    /// sont lâchés même quand aucun enfant ne les attend. Un son n'en a pas, et jouerait sans fin (R500).
    fn finir(&mut self) -> bool {
        // Sa boîte ouverte ne recevra plus de réponse.
        self.renoncer();
        let attendre = self.panneau_apercu.enfants.fermer();
        exterieur::avec(|e| {
            e.lecteur(self.numero, OrdreLecteur::Liberer);
            e.office(self.numero, OrdreOffice::Liberer);
        });
        attendre
    }
}

/// La fenêtre `numero`, cachée, va se détruire : vrai si mpv ou Office y dessinent encore, et qu'elle doit
/// attendre `vie::fenetre_liberee` (R295).
pub fn finir(numero: u64) -> bool {
    // Elle peut attendre longtemps : aucun onglet ne s'y rouvre.
    onglets_fermes::oublier_la_fenetre(numero);
    let Some(partage) = FENETRES.with(|r| r.borrow().trouver(numero)) else {
        return false;
    };
    if let Ok(mut liaison) = partage.try_borrow_mut() {
        return liaison.finir();
    }
    // Elle travaille : au tour suivant.
    agir(numero, |liaison| {
        if !liaison.finir() {
            vie::fenetre_liberee(liaison.numero);
        }
    });
    true
}

/// Les rappels de la barre d'une vidéo ou d'un son.
pub(super) fn brancher_la_lecture(ui: &FenetrePrincipale, numero: u64) {
    let apercu = ui.global::<recif_ui::ApercuUi>();
    apercu.on_lire_ou_pause(move || {
        agir(numero, |liaison| {
            let ordres = liaison.apercu.lire_ou_pause(horloge::maintenant());
            liaison.donner_puis_peindre(ordres);
        });
    });
    apercu.on_basculer_son(move || {
        agir(numero, |liaison| {
            let ordres = liaison.apercu.basculer_son();
            liaison.donner_puis_peindre(ordres);
        });
    });
    apercu.on_aller_a(move |part| {
        agir(numero, move |liaison| {
            let ordres = liaison.apercu.aller_a(part, horloge::maintenant());
            liaison.donner_puis_peindre(ordres);
        });
    });
    apercu.on_recouvert(move |oui| agir(numero, move |liaison| liaison.recouvrir(oui)));
}

/// La fenêtre Windows qui portera la vidéo ou le document de la fenêtre `numero` ; aucune avec l'extérieur fictif.
/// En échec, elle n'est pas prête : pas encore née, ou prise.
pub(super) fn parent_de(numero: u64) -> Result<Option<isize>, ()> {
    if let Some(fictif) = exterieur::avec(Exterieur::fictif) {
        // Aucune fenêtre n'a le numéro 0 : l'enfant n'y naît pas.
        return Ok(fictif.video_sans_fenetre.get().then_some(0));
    }
    vie::hwnd_de(numero).map(Some).ok_or(())
}

/// La couleur du média, en `0xRRVVBB`.
fn fond_de(ui: &FenetrePrincipale) -> u32 {
    let couleur = ui.global::<Balise>().get_ecran().to_argb_u8();
    u32::from_be_bytes([0, couleur.red, couleur.green, couleur.blue])
}
