//! Les onglets qui se ferment, et ceux que Ctrl+Maj+T rouvre (R622).

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Instant;

use recif_core::historique::Lieu;
use recif_core::raccourcis::Commande;
use slint::ComponentHandle;

use super::avis::{dire_a, est_a_l_ecran};
use super::{FENETRES, Liaison, agir};
use crate::navigation::double::Fermeture;
use crate::onglets_fermes::{self, Ferme};
use crate::raccourcis;
use crate::vie;

/// Ctrl+Maj+T dans la fenêtre `numero` : le dernier onglet fermé revient dans sa fenêtre, qui passe
/// devant, ou dans celle-ci si la sienne n'est plus là. Rien si aucun n'a été fermé.
pub(super) fn rouvrir_un_onglet(numero: u64) {
    let Some(ferme) = onglets_fermes::reprendre() else {
        return;
    };
    let la_sienne = FENETRES.with(|r| r.borrow().trouver(ferme.fenetre).is_some());
    let fenetre = if la_sienne { ferme.fenetre } else { numero };
    if fenetre != numero {
        vie::mettre_devant(fenetre);
    }
    agir(fenetre, move |liaison| liaison.rouvrir(ferme));
}

/// La fenêtre où partait l'onglet `ferme` n'est pas née (R698) : il attend Ctrl+Maj+T comme s'il
/// venait d'être fermé, et la fenêtre qu'il a quittée le dit.
pub fn rendre_l_onglet(ferme: Ferme) {
    let origine = ferme.fenetre;
    onglets_fermes::retenir(ferme);
    if !est_a_l_ecran(origine) {
        onglets_fermes::oublier_la_fenetre(origine);
    }
    let avis = raccourcis::dire(Commande::RouvrirOnglet, |touche| match touche {
        Some(touche) => format!("La fenêtre ne s'est pas ouverte : {touche} rend l'onglet."),
        None => "La fenêtre ne s'est pas ouverte, et l'onglet s'est fermé.".to_owned(),
    });
    dire_a(origine, avis.to_owned());
}

/// Un onglet sur `lieu`, montré, dans le panneau actif de la fenêtre `numero`. Faux si elle ne peut pas le prendre : une
/// boîte attend sa réponse, un nom en cours est refusé, ou elle travaille.
pub fn ouvrir_d_ailleurs(numero: u64, lieu: Option<Lieu>) -> bool {
    let Some(partage) = FENETRES.with(|r| r.borrow().trouver(numero)) else {
        return false;
    };
    let Ok(mut liaison) = partage.try_borrow_mut() else {
        return false;
    };
    if liaison.boite.is_some() || !liaison.quitter_le_renommage() {
        return false;
    }
    liaison.fermer_menu_actions();
    liaison.fermer_en_grand();
    match lieu {
        Some(lieu) => liaison.nav.nouvel_onglet_a(lieu),
        None => liaison.nav.nouvel_onglet_au_demarrage(),
    }
    liaison.montrer();
    true
}

/// Un onglet qui se montre, dans le panneau actif de sa fenêtre, et son dossier.
#[derive(Clone, Debug)]
pub struct OngletMontre {
    pub fenetre: u64,
    onglet: u64,
    /// Change quand on ouvre un autre dossier, et non quand celui-ci, une fois lu, prend son vrai nom (nom court, casse).
    ouverture: u64,
    pub dossier: PathBuf,
}

/// Celui de la fenêtre `numero` ; `None` sur une page, dans une recherche, ou si elle travaille.
pub fn onglet_montre(numero: u64) -> Option<OngletMontre> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    partage.try_borrow().ok()?.onglet_montre(numero)
}

/// Choisit `nom` dans cet onglet, dès qu'il s'y trouve. Faux s'il ne se montre plus, ou plus sur ce dossier, ou si
/// l'utilisateur y a choisi depuis `montre` : son choix reste.
pub fn choisir_d_ailleurs(onglet: &OngletMontre, nom: OsString, montre: Instant) -> bool {
    let Some(partage) = FENETRES.with(|r| r.borrow().trouver(onglet.fenetre)) else {
        return false;
    };
    let Ok(mut liaison) = partage.try_borrow_mut() else {
        return false;
    };
    let encore = liaison
        .onglet_montre(onglet.fenetre)
        .is_some_and(|o| (o.onglet, o.ouverture) == (onglet.onglet, onglet.ouverture));
    if liaison.boite.is_some() || !encore {
        return false;
    }
    let panneau = liaison.nav.panneau_mut();
    let pris = panneau.choisir_a_l_arrivee(vec![nom], false, montre);
    if pris {
        liaison.montrer();
    }
    pris
}

impl Liaison {
    fn onglet_montre(&self, fenetre: u64) -> Option<OngletMontre> {
        let rangee = self.nav.rangee(self.nav.actif())?;
        let panneau = rangee.panneau();
        let recherche = panneau.resultats().is_some_and(|r| r.actifs());
        let dossier = panneau.dossier().filter(|_| !recherche)?;
        Some(OngletMontre {
            fenetre,
            onglet: rangee.numero_onglet(),
            ouverture: panneau.ouvertures(),
            dossier: dossier.to_owned(),
        })
    }

    /// L'onglet revient à son rang, dans son panneau, ou dans l'actif si le sien n'est plus là. Le
    /// nom en cours se valide avant ; refusé, l'onglet attend dans la pile (R150).
    fn rouvrir(&mut self, ferme: Ferme) {
        if !self.quitter_le_renommage() {
            onglets_fermes::retenir(ferme);
            return;
        }
        // La rangée se refait sous la souris qui y tiendrait un onglet.
        self.annuler_l_onglet();
        self.activer_cote(ferme.cote);
        self.nav.inserer(ferme.cote, ferme.rang, &ferme.onglet);
        self.montrer();
    }

    /// Ferme l'onglet `i` du panneau actif (Ctrl+W, sa croix) ; avec le dernier, son panneau, et la
    /// fenêtre s'il était seul (R614). Le renommage de l'onglet montré est abandonné s'il se ferme,
    /// comme à la fermeture de la fenêtre (R156) ; fermer un autre onglet est un geste ailleurs,
    /// qui valide d'abord (R150). Ctrl+Maj+T le rouvrira, sauf si la fenêtre se ferme avec lui.
    pub(super) fn fermer_onglet(&mut self, i: usize) {
        if i == self.nav.onglet_actif() {
            self.abandonner_nom();
        } else if !self.quitter_le_renommage() {
            return;
        }
        let cote = self.nav.actif();
        let decrit = (self.nav.rangee(cote)).and_then(|rangee| rangee.decrire_l_onglet(i));
        let fermeture = self.nav.fermer_onglet_de(cote, i);
        if fermeture != Fermeture::Fenetre
            && let Some(onglet) = decrit
        {
            onglets_fermes::retenir(Ferme {
                fenetre: self.numero,
                cote,
                rang: i,
                onglet,
            });
        }
        match fermeture {
            Fermeture::Onglet => self.montrer(),
            Fermeture::Panneau => self.redevenir_simple(cote),
            Fermeture::Fenetre => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.window()
                        .dispatch_event(slint::platform::WindowEvent::CloseRequested);
                }
            }
        }
    }
}
