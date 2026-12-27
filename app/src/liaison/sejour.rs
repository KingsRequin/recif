//! Le séjour : un dossier où l'on reste [`SEJOUR`] entre dans l'historique ; traversé, non. Une minuterie à un
//! coup s'arme quand le dossier de l'actif change ; rien ne bat ensuite, ni fenêtre réduite, cachée ou suspendue.
//! Un geste sur ce dossier l'y fait entrer aussitôt.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use slint::{Timer, TimerMode};

use super::{Liaison, agir};
use crate::actions::Action;
use crate::apercu::horloge;
use crate::recents::{self, Moment, SEJOUR};

#[derive(Default)]
pub(super) struct Sejour {
    minuterie: Timer,
    /// Le dossier où l'on est, noté ou pas encore.
    ici: RefCell<Option<Ici>>,
}

struct Ici {
    dossier: PathBuf,
    arrivee: Duration,
    /// Quand on est arrivé, pour l'historique ; `None` une fois le dossier noté.
    a_noter: Option<Moment>,
}

#[cfg(test)]
impl Sejour {
    pub(super) fn attend(&self) -> bool {
        self.minuterie.running()
    }
}

/// Vrai si `action` est un geste sur le dossier montré, ou sur ce qu'il contient.
fn agit_ici(action: Action) -> bool {
    match action {
        Action::OuvrirAvec
        | Action::Couper
        | Action::Copier
        | Action::CopierEnFace
        | Action::DeplacerEnFace
        | Action::Coller
        | Action::Renommer
        | Action::Supprimer
        | Action::SupprimerDefinitivement
        | Action::NouveauDossier
        | Action::NouveauFichier
        | Action::CopierChemin
        | Action::ClaudeCode
        | Action::Codex
        | Action::Terminal
        | Action::VsCode
        | Action::Proprietes
        | Action::RenommerEnLot
        | Action::Compresser
        | Action::ExtraireIci
        | Action::Etiqueter
        | Action::TrouverLesDoublons
        | Action::ComparerEnProfondeur
        | Action::ToutLire
        | Action::AjouterALaSoundboard => true,
        // Aller ailleurs, ou une page, un jeu, la corbeille : pas ce dossier.
        Action::Ouvrir
        | Action::OuvrirNouvelOnglet
        | Action::OuvrirEnFace
        | Action::OuvrirEmplacement
        | Action::Annuler
        | Action::AjouterAUnePage
        | Action::EpinglerAuxFavoris
        | Action::RetirerDesFavoris
        | Action::PlusDOptions
        | Action::Restaurer
        | Action::ViderLaCorbeille
        | Action::EffacerLesRecents
        | Action::Remontrer
        | Action::MontrerLesMasques
        | Action::TrierLesJeux
        | Action::LancerLeJeu
        | Action::OuvrirLesSauvegardes
        | Action::AjouterUnJeu
        | Action::ChoisirLeProgramme
        | Action::ChoisirLesSauvegardes
        | Action::ChoisirUneImage => false,
    }
}

impl Liaison {
    /// Le dossier que l'utilisateur a sous les yeux, s'il y en a un.
    fn dossier_du_sejour(&self) -> Option<&Path> {
        let se_voit = self.panneau_apercu.fenetre_visible() && !self.nav.est_suspendue();
        se_voit.then(|| self.nav.panneau().dossier()).flatten()
    }

    /// Le dossier de l'actif a pu changer, ou la fenêtre se cacher : le séjour repart, ou s'arrête.
    pub(super) fn suivre_le_sejour(&self) {
        let dossier = self.dossier_du_sejour();
        let mut ici = self.sejour.ici.borrow_mut();
        if ici.as_ref().map(|ici| ici.dossier.as_path()) == dossier {
            return;
        }
        self.sejour.minuterie.stop();
        let dossier = dossier.filter(|_| recents::est_actif());
        *ici = dossier.map(|dossier| Ici {
            dossier: dossier.to_path_buf(),
            arrivee: horloge::maintenant(),
            a_noter: Some(recents::maintenant()),
        });
        if ici.is_some() {
            self.attendre_le_sejour(SEJOUR);
        }
    }

    fn attendre_le_sejour(&self, reste: Duration) {
        let numero = self.numero;
        let minuterie = &self.sejour.minuterie;
        minuterie.start(TimerMode::SingleShot, reste, move || {
            agir(numero, |liaison| liaison.finir_le_sejour());
        });
    }

    fn finir_le_sejour(&self) {
        // La fenêtre a pu changer sans que rien ne l'annonce.
        self.suivre_le_sejour();
        let mut ici = self.sejour.ici.borrow_mut();
        let Some(ici) = ici.as_mut() else {
            return;
        };
        let reste = (ici.arrivee + SEJOUR).saturating_sub(horloge::maintenant());
        if !reste.is_zero() {
            return self.attendre_le_sejour(reste);
        }
        // Un dossier qui ne s'est pas ouvert n'est pas un endroit où l'on a été.
        if let Some(moment) = ici.a_noter.take()
            && self.nav.panneau().erreur.is_none()
        {
            recents::noter(moment, &ici.dossier, true);
        }
    }

    /// `action` se fait : le dossier qu'elle touche n'attend pas la fin du séjour.
    pub(super) fn noter_ce_que_touche(&self, action: Action) {
        if !agit_ici(action) {
            return;
        }
        let Some(dossier) = self.nav.panneau().dossier() else {
            return;
        };
        if let Some(ici) = self.sejour.ici.borrow_mut().as_mut()
            && ici.dossier == dossier
        {
            ici.a_noter = None;
            self.sejour.minuterie.stop();
        }
        recents::noter_un_dossier(dossier);
    }
}
