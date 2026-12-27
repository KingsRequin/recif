//! Les favoris de la barre latérale : leur clic droit, la boîte où leur nom se change, et ce qui les épingle depuis le menu
//! d'un dossier. Un favori se désigne par une [`Cible`], qui suit son dossier : son rang a pu changer.

use std::path::{Path, PathBuf};

use recif_core::chemin::lettre_du_chemin;
use recif_core::citation::{abreges_d_un_chemin, citer};
use recif_core::reglages::{Changement, Favori, FavoriVise, GesteDeFavori};
use recif_ui::{ActionUi, FenetrePrincipale, GenreBoite, LigneAction, NomDuFavori};
use slint::{ComponentHandle, SharedString};

use super::GenreMenu;
use crate::actions::Montre;
use crate::actions::favoris::SurLesFavoris;
use crate::liaison::Liaison;
use crate::liaison::actions::possibles::montre_de;
use crate::liaison::avis::GesteDit;
use crate::liaison::boites::outil::BoiteDOutil;
use crate::navigation::nom_du_dossier;
use crate::reglages;
use crate::reglages::cibles::{Cible, retirer};

pub(in crate::liaison) const DEJA_LE_PREMIER: &str = "C'est déjà le premier";
pub(in crate::liaison) const DEJA_LE_DERNIER: &str = "C'est déjà le dernier";
const FAVORI_PARTI: &str = "Ce favori n'est plus dans la barre.";

fn ligne(action: ActionUi, libelle: &str, refus: &str) -> LigneAction {
    LigneAction {
        action,
        libelle: libelle.into(),
        active: refus.is_empty(),
        pourquoi: refus.into(),
        vise_un_dossier: true,
        ..LigneAction::default()
    }
}

/// Les lignes de son menu. « Monter » et « Descendre » restent à leur place au bout de la liste, éteints.
pub(super) fn vues_d_un_favori(premier: bool, dernier: bool) -> Vec<LigneAction> {
    let separateur = || LigneAction {
        separateur: true,
        ..LigneAction::default()
    };
    let refus = |au_bout, pourquoi| if au_bout { pourquoi } else { "" };
    vec![
        ligne(ActionUi::Ouvrir, "Ouvrir", ""),
        ligne(
            ActionUi::OuvrirNouvelOnglet,
            "Ouvrir dans un nouvel onglet",
            "",
        ),
        separateur(),
        ligne(ActionUi::Renommer, "Renommer…", ""),
        ligne(ActionUi::Monter, "Monter", refus(premier, DEJA_LE_PREMIER)),
        ligne(
            ActionUi::Descendre,
            "Descendre",
            refus(dernier, DEJA_LE_DERNIER),
        ),
        separateur(),
        ligne(ActionUi::RetirerDesFavoris, "Retirer des favoris", ""),
    ]
}

fn changer(geste: GesteDeFavori) {
    reglages::changer(Changement::Favoris(geste));
}

/// Épingle `dossier` au bout des favoris, sous son nom ; rien s'il y est déjà. Faux si son chemin ne s'écrit pas.
pub(in crate::liaison) fn epingler(dossier: &Path) -> bool {
    let Some(chemin) = dossier.to_str() else {
        return false;
    };
    changer(GesteDeFavori::Ajouter(Favori {
        nom: nom_du_dossier(dossier),
        chemin: chemin.to_owned(),
        picto: "folder".to_owned(),
    }));
    true
}

/// La boîte où un favori se nomme.
struct RenommerUnFavori {
    cible: Cible,
}

impl BoiteDOutil for RenommerUnFavori {
    fn fermer(self: Box<Self>, _: &mut Liaison) {}

    /// Son dossier a pu changer de nom : ce qui est déjà écrit reste.
    fn suivre(&mut self, liaison: &mut Liaison) -> bool {
        let la = liaison.montrer_le_dossier_du_favori(&self.cible).is_some();
        if !la {
            liaison.dire(FAVORI_PARTI.to_owned());
        }
        la
    }
}

impl Liaison {
    /// Le dossier choisi, s'il a sa place parmi les favoris : seul, sur ce PC, dans une liste où il s'épingle (R2840).
    fn dossier_a_epingler(&self) -> Option<PathBuf> {
        let panneau = self.nav.panneau();
        let ou = matches!(
            montre_de(panneau),
            Montre::Dossier | Montre::Partout | Montre::Page | Montre::Recents
        );
        let contenu = panneau.contenu();
        let seul = contenu.selection.bilan().0 == 1 && contenu.selection.dossiers_choisis() == 1;
        if !ou || !seul || panneau.montre_les_jeux() {
            return None;
        }
        self.chemins_choisis().pop()
    }

    /// Ce que les favoris disent du choix. Un partage ne s'épingle pas d'ici (R2817), mais s'en retire.
    pub(in crate::liaison) fn sur_les_favoris(&self) -> SurLesFavoris {
        match self.dossier_a_epingler() {
            Some(dossier) if !self.barre.favoris_du_dossier(&dossier).is_empty() => {
                SurLesFavoris::Epingle
            }
            Some(dossier) if lettre_du_chemin(&dossier).is_some() && dossier.to_str().is_some() => {
                SurLesFavoris::PasEpingle
            }
            _ => SurLesFavoris::SansObjet,
        }
    }

    pub(in crate::liaison) fn epingler_le_dossier_choisi(&mut self) {
        if let Some(dossier) = self.dossier_a_epingler()
            && epingler(&dossier)
        {
            let nom = citer(&nom_du_dossier(&dossier));
            self.dire(format!("{nom} est dans les favoris."));
        }
    }

    pub(in crate::liaison) fn retirer_le_dossier_choisi(&mut self) {
        if let Some(dossier) = self.dossier_a_epingler() {
            self.retirer_les_favoris(self.barre.favoris_du_dossier(&dossier));
        }
    }

    /// Retire ces favoris d'un même dossier ; l'avis a de quoi les remettre.
    fn retirer_les_favoris(&mut self, vises: Vec<FavoriVise>) {
        // Du dernier au premier : retirer l'un ne change pas le rang des autres.
        let retires: Vec<_> = vises.into_iter().rev().filter_map(retirer).collect();
        let Some(dernier) = retires.last() else {
            return self.dire(FAVORI_PARTI.to_owned());
        };
        let nom = citer(&dernier.nom());
        self.dire(format!("{nom} n'est plus dans les favoris."));
        self.offrir_un_bouton(GesteDit::Favoris(retires));
    }

    fn genre_du_favori(&self, rang: usize) -> GenreMenu {
        GenreMenu::Favori {
            premier: rang == 0,
            dernier: rang + 1 == self.barre.favoris().len(),
        }
    }

    /// Le clic droit sur le favori `rang` de la barre latérale, au point (`x`, `y`) de la fenêtre.
    pub(in crate::liaison) fn menu_du_favori(&mut self, rang: usize, x: f32, y: f32) {
        let Some(vise) = self.barre.favoris().get(rang).map(|f| f.vise.clone()) else {
            return;
        };
        if self.boite.is_some() || !self.quitter_le_renommage() {
            return;
        }
        self.ouvrir_menu(self.genre_du_favori(rang), (x, y), y, None);
        if let Some(menu) = &mut self.menu_actions {
            menu.favori = Some(Cible::sur(vise));
        }
    }

    /// Les favoris ont changé : le menu et la boîte de celui qui n'y est plus se ferment, et « Monter » et « Descendre »
    /// disent vrai.
    pub(in crate::liaison) fn suivre_le_favori_vise(&mut self) {
        self.garder_la_confirmation();
        let vise = (self.menu_actions.as_ref()).and_then(|menu| menu.favori.as_ref());
        let Some(rang) = vise.map(Cible::rang) else {
            return;
        };
        match rang.map(|rang| self.genre_du_favori(rang)) {
            Some(genre) => {
                if let Some(menu) = &mut self.menu_actions {
                    menu.genre = genre;
                }
            }
            None => self.fermer_menu_actions(),
        }
    }

    /// Une ligne du menu d'un favori : celui du clic, même si la barre a changé depuis.
    pub(super) fn choisir_pour_le_favori(&mut self, action: ActionUi) {
        let cible = (self.menu_actions.as_mut()).and_then(|menu| menu.favori.take());
        self.fermer_menu_actions();
        let Some(cible) = cible else {
            return;
        };
        let nouvel_onglet = action == ActionUi::OuvrirNouvelOnglet;
        match action {
            ActionUi::Ouvrir | ActionUi::OuvrirNouvelOnglet => {
                let chemin = (cible.rang()).and_then(|rang| self.barre.chemin_du_favori(rang));
                self.ouvrir(chemin.map(str::to_owned), nouvel_onglet);
            }
            ActionUi::Renommer => self.demander_le_nom_du_favori(cible),
            ActionUi::Monter => changer(GesteDeFavori::Avancer(cible.vise(), -1)),
            ActionUi::Descendre => changer(GesteDeFavori::Avancer(cible.vise(), 1)),
            ActionUi::RetirerDesFavoris => self.retirer_les_favoris(vec![cible.vise()]),
            _ => {}
        }
    }

    /// « Renommer… » : la boîte s'ouvre sur son nom, choisi en entier.
    fn demander_le_nom_du_favori(&mut self, cible: Cible) {
        let Some((ui, nom)) = self.montrer_le_dossier_du_favori(&cible).zip(cible.nom()) else {
            return self.dire(FAVORI_PARTI.to_owned());
        };
        let boite = ui.global::<NomDuFavori>();
        boite.set_nom(nom.into());
        boite.set_erreur(SharedString::default());
        self.ouvrir_la_boite(GenreBoite::Favori, Box::new(RenommerUnFavori { cible }));
    }

    /// Le dossier que dit la boîte. `None` si ce favori n'est plus dans la barre.
    fn montrer_le_dossier_du_favori(&self, cible: &Cible) -> Option<FenetrePrincipale> {
        let chemin = self.barre.chemin_du_favori(cible.rang()?)?;
        let ui = self.ui.upgrade()?;
        let formes = abreges_d_un_chemin(chemin).into_iter();
        let formes: Vec<SharedString> = formes.map(Into::into).collect();
        (ui.global::<NomDuFavori>()).set_dossier(formes.as_slice().into());
        Some(ui)
    }

    /// « Renommer », dans sa boîte : un nom vide le dit sous le champ, et la boîte reste.
    pub(in crate::liaison) fn valider_le_nom_du_favori(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        self.dans_la_boite::<RenommerUnFavori>(|boite, _| {
            let global = ui.global::<NomDuFavori>();
            let nom = global.get_nom();
            if nom.trim().is_empty() {
                global.set_erreur("Il faut un nom.".into());
                return true;
            }
            changer(GesteDeFavori::Nommer(boite.cible.vise(), nom.into()));
            false
        });
    }
}
