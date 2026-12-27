//! Un onglet qu'on glisse (R623 à R625) : la fenêtre d'origine suit le geste du début à la fin,
//! même hors d'elle. Jusqu'au relâché, rien ne bouge, sauf un fantôme et un repère. Aucun fichier
//! n'est en jeu : ce n'est pas un glisser-déposer de Windows, et les listes n'en savent rien.

use recif_core::disposition::{Cote, Disposition};
use recif_core::onglet_glisse::{Chute, RangeeVisee, chute};
use recif_ui::{FantomeUi, Panneaux, RepereUi};
use slint::ComponentHandle;

use super::pages::signe_de;
use super::{Liaison, cote_ui};
use crate::exterieur;
use crate::fenetre::rect_logique;
use crate::navigation::decrit::{FenetreDecrite, RangeeDecrite};
use crate::navigation::double::Fermeture;
use crate::onglets_fermes::Ferme;
use crate::panneau::Panneau;
use crate::vie::relais;

/// L'onglet que tient la souris : son numéro, pas son rang, qui peut changer pendant le geste.
pub(super) struct Glisse {
    onglet: u64,
}

impl Liaison {
    /// La souris tient l'onglet `i` de ce côté et l'a emmené au point (`x`, `y`) de la fenêtre, ou
    /// hors d'elle. Au départ du geste, le nom en cours se valide ; refusé, rien ne part (R150), ni
    /// sous un menu ou la boîte, ouverts au clavier depuis l'appui.
    pub(super) fn glisser_l_onglet(&mut self, cote: Cote, i: usize, x: f32, y: f32) {
        if self.glisse.is_none() {
            if self.ui.upgrade().is_none_or(|ui| ui.get_interrompt()) {
                return;
            }
            let numero = (self.nav.rangee(cote)).and_then(|rangee| rangee.numero_de(i));
            let Some(onglet) = numero.filter(|_| self.quitter_le_renommage()) else {
                return;
            };
            self.glisse = Some(Glisse { onglet });
        }
        self.montrer_le_glisse(x, y);
    }

    /// Le bouton est relâché au point (`x`, `y`) : l'onglet va où il tombe. Rien si le geste était
    /// annulé, ou si l'onglet s'est fermé entre-temps.
    pub(super) fn lacher_l_onglet(&mut self, x: f32, y: f32) {
        let Some((depuis, i)) = self.onglet_tenu() else {
            self.annuler_l_onglet();
            return;
        };
        let chute = self.chute(depuis, x, y);
        self.annuler_l_onglet();
        if chute == Chute::Nulle || !self.quitter_le_renommage() {
            return;
        }
        match chute {
            Chute::Rang(cote, rang) => self.poser_l_onglet((depuis, i), (cote, rang)),
            Chute::Dehors => self.sortir_l_onglet(depuis, i),
            Chute::Nulle => {}
        }
    }

    /// Le geste s'arrête là : Échap, un menu ou la boîte qui s'ouvre, le clavier perdu, la fenêtre
    /// cachée. Tout reste comme avant lui.
    pub(super) fn annuler_l_onglet(&mut self) {
        if self.glisse.take().is_none() {
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            let panneaux = ui.global::<Panneaux>();
            panneaux.set_onglet_glisse(false);
            panneaux.set_fantome(FantomeUi::default());
            panneaux.set_repere(RepereUi::default());
        }
    }

    /// Où est l'onglet tenu : son côté et son rang.
    fn onglet_tenu(&self) -> Option<(Cote, usize)> {
        let numero = self.glisse.as_ref()?.onglet;
        Cote::TOUS
            .into_iter()
            .find_map(|cote| Some((cote, self.nav.rangee(cote)?.rang_de(numero)?)))
    }

    /// Le fantôme au pointeur, et le repère là où l'onglet tomberait ; ni l'un ni l'autre hors de la
    /// fenêtre.
    fn montrer_le_glisse(&self, x: f32, y: f32) {
        let (Some((depuis, i)), Some(ui)) = (self.onglet_tenu(), self.ui.upgrade()) else {
            return;
        };
        let chute = self.chute(depuis, x, y);
        let onglet = (self.nav.rangee(depuis)).and_then(|rangee| rangee.panneaux().nth(i));
        let repere = match chute {
            Chute::Rang(cote, rang) => self.rangee_visee(cote).map(|r| r.repere(rang)),
            Chute::Dehors | Chute::Nulle => None,
        };
        let panneaux = ui.global::<Panneaux>();
        panneaux.set_onglet_glisse(true);
        panneaux.set_fantome(FantomeUi {
            visible: chute != Chute::Dehors,
            titre: onglet.map(Panneau::titre).unwrap_or_default().into(),
            signe: onglet.map(signe_de).unwrap_or_default(),
            x,
            y,
        });
        panneaux.set_repere(repere.map_or_else(RepereUi::default, |(x, y)| RepereUi {
            visible: true,
            x,
            y,
        }));
    }

    fn chute(&self, depuis: Cote, x: f32, y: f32) -> Chute {
        let Some(taille) = self.panneau_apercu.taille() else {
            return Chute::Nulle;
        };
        let rangees = Cote::TOUS.map(|cote| self.rangee_visee(cote));
        chute(&rangees, taille, depuis, x, y)
    }

    /// Ce que Slint montre du panneau de ce côté, s'il se voit.
    fn rangee_visee(&self, cote: Cote) -> Option<RangeeVisee> {
        let rangee = (self.nav.rangee(cote)).filter(|_| self.se_montre(cote))?;
        let page = self.disposes.page?;
        // Quand un seul se montre, l'actif prend la première place.
        let place = match page.disposition {
            Disposition::UnSeul => page.panneaux[0],
            Disposition::Simple | Disposition::Double(_) => page.panneaux[cote.rang()],
        };
        let bande = self.ui.upgrade()?.invoke_bande_des_onglets(cote_ui(cote));
        Some(RangeeVisee {
            bande: rect_logique(bande),
            onglets: (self.zones_depot).onglets(cote, rangee.panneaux().count()),
            carte: place?.carte,
        })
    }

    /// L'onglet change de rang ou de panneau, sans se relire (R624) ; son panneau se ferme s'il y
    /// était seul.
    fn poser_l_onglet(&mut self, de: (Cote, usize), vers: (Cote, usize)) {
        if !self.activer_cote(vers.0) {
            return;
        }
        if self.nav.deplacer_onglet(de, vers) {
            self.redevenir_simple(self.nav.actif());
        } else {
            self.montrer_les_panneaux();
        }
    }

    /// L'onglet part dans une fenêtre neuve, sous le pointeur (R625) ; le seul de sa fenêtre reste.
    /// Ses lectures en cours se perdent avec lui : l'autre fenêtre relit son dossier. Il n'est pas
    /// fermé : Ctrl+Maj+T ne le rendra que si cette fenêtre ne naît pas.
    fn sortir_l_onglet(&mut self, cote: Cote, i: usize) {
        let rangees = Cote::TOUS.into_iter().filter_map(|c| self.nav.rangee(c));
        let seul = rangees.flat_map(|r| r.panneaux()).count() == 1;
        let decrit = (self.nav.rangee(cote)).and_then(|rangee| rangee.decrire_l_onglet(i));
        let Some(onglet) = decrit.filter(|_| !seul) else {
            return;
        };
        let ferme = Ferme {
            fenetre: self.numero,
            cote,
            rang: i,
            onglet,
        };
        if !self.activer_cote(cote) || !relais::ouvrir_decrite(self.fenetre_neuve(ferme)) {
            return;
        }
        match self.nav.fermer_onglet_de(cote, i) {
            Fermeture::Panneau => self.redevenir_simple(cote),
            Fermeture::Onglet | Fermeture::Fenetre => self.montrer(),
        }
    }

    /// Une fenêtre de ce seul onglet, à la taille de celle-ci, sous le pointeur.
    fn fenetre_neuve(&self, ferme: Ferme) -> FenetreDecrite {
        FenetreDecrite {
            rangees: vec![RangeeDecrite::seul(ferme.onglet.clone())],
            place: exterieur::avec(|e| e.place_sous_le_pointeur(self.numero)),
            a_rendre: Some(Box::new(ferme)),
            ..FenetreDecrite::default()
        }
    }
}
