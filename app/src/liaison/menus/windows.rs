//! Le menu de Windows (« Plus d'options », Maj+clic droit), modal, ouvert hors de tout emprunt (R183).

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use recif_sys::menu_windows::{self, Choix};
use slint::ComponentHandle;

use crate::actions::fiche::RIEN_DE_VRAI;
use crate::actions::{
    Action, CibleMenu, Montre, action_du_verbe, ailleurs, corbeille, ne_repond_plus, recents,
    verbe_impossible,
};
use crate::exterieur::{self, Programme, noter_l_echec, noter_l_entree_ratee};
use crate::liaison::actions::possibles::{est_muette, montre_de};
use crate::liaison::{Liaison, Regard, agir, rien_d_emprunte};
use crate::{journal, vie};

/// Le menu du fond est celui d'un dossier : « Partout » cache le sien, et une page n'en a pas.
const PARTOUT_SANS_DOSSIER: &str = "« Partout » n'a pas de dossier dont montrer le menu.";
const PAGE_SANS_DOSSIER: &str = "Une page n'a pas de dossier dont montrer le menu.";

impl Liaison {
    /// « Plus d'options » ou Maj+clic droit : le menu de Windows de `cible` (les éléments
    /// choisis, ou le fond du dossier montré), avec ses verbes étendus si `etendu`, au point
    /// `pointeur` de la fenêtre. Il est modal : il s'ouvre au tour suivant de la boucle, hors de
    /// tout emprunt, et sa réponse revient à cette fenêtre (R183).
    pub(in crate::liaison) fn plus_d_options(
        &mut self,
        cible: CibleMenu,
        pointeur: (f32, f32),
        etendu: bool,
    ) {
        if est_muette(Some(self.nav.panneau())) {
            return self.dire(format!("{}.", ne_repond_plus()));
        }
        let sans_dossier = match montre_de(self.nav.panneau()) {
            // Il restaurerait, ou effacerait, sans que Récif le sache.
            Montre::Corbeille => {
                return self.dire(format!("{}.", corbeille::SANS_MENU_DE_WINDOWS));
            }
            Montre::Recents => {
                return self.dire(format!("{}.", recents::SANS_MENU_DE_WINDOWS));
            }
            Montre::Ailleurs | Montre::Docker => {
                return self.dire(format!("{}.", ailleurs::SANS_MENU_DE_WINDOWS));
            }
            Montre::Page => PAGE_SANS_DOSSIER,
            Montre::Dossier | Montre::Partout => PARTOUT_SANS_DOSSIER,
        };
        if cible == CibleMenu::Fond && self.nav.panneau().dossier().is_none() {
            self.dire(sans_dossier.into());
            return;
        }
        if cible == CibleMenu::Lignes {
            if self.dire_l_absent_choisi() {
                return;
            }
            let chemins = self.chemins_choisis();
            self.relire_puis(chemins, move |liaison, relecture| {
                if relecture.a_l_identique {
                    liaison.ouvrir_le_menu_windows(cible, pointeur, etendu);
                }
            });
        } else {
            self.ouvrir_le_menu_windows(cible, pointeur, etendu);
        }
    }

    fn ouvrir_le_menu_windows(&mut self, cible: CibleMenu, pointeur: (f32, f32), etendu: bool) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let choisis = self.choisis();
        let (chemins, fond): (Vec<PathBuf>, bool) = match cible {
            CibleMenu::Lignes => (choisis.iter().map(|(c, _)| c.clone()).collect(), false),
            CibleMenu::Fond => {
                let dossier = self.nav.panneau().dossier().map(Path::to_path_buf);
                (dossier.into_iter().collect(), true)
            }
        };
        if chemins.is_empty() {
            return;
        }
        let echelle = ui.window().scale_factor();
        let physique = |l: f32| (l * echelle).round() as i32;
        let client = (physique(pointeur.0), physique(pointeur.1));
        let numero = self.numero;
        let regard = Regard::de(&self.nav);
        let tout_garder = montre_de(self.nav.panneau()) == Montre::Page;
        slint::Timer::single_shot(Duration::ZERO, move || {
            debug_assert!(
                rien_d_emprunte(),
                "le menu de Windows, modal, s'ouvrirait pendant un emprunt"
            );
            let proprietaire = vie::hwnd_de(numero);
            let ecran = proprietaire.map_or(client, |hwnd| menu_windows::a_l_ecran(hwnd, client));
            let choix = exterieur::avec(|e| {
                e.menu_windows(&chemins, fond, etendu, ecran, proprietaire, tout_garder)
            });
            agir(numero, move |liaison| {
                liaison.apres_le_menu_windows(choix, cible, choisis, chemins, &regard);
            });
        });
    }

    /// Ce qu'on a fait du menu de Windows de `cible` (`chemins`, d'après les éléments
    /// `choisis` à son ouverture). Un verbe que Récif fait lui-même (R59) se fait ici, si
    /// l'onglet, son dossier et le choix n'ont pas changé depuis l'ouverture : « Coller » sur
    /// un dossier seul colle dans ce dossier, comme dans l'Explorateur. Un verbe que Récif ne
    /// peut pas faire ici se dit, avec pourquoi (R192). Un menu qui ne s'ouvre pas et une entrée
    /// qui échoue se disent dans la barre d'état et au journal, chacun à sa façon (R193).
    fn apres_le_menu_windows(
        &mut self,
        choix: io::Result<Choix>,
        cible: CibleMenu,
        choisis: Vec<(PathBuf, bool)>,
        chemins: Vec<PathBuf>,
        regard: &Regard,
    ) {
        let (verbe, maj) = match choix {
            Ok(Choix::Verbe { verbe, maj }) => (verbe, maj),
            Ok(Choix::Rien | Choix::Fait) => return,
            Ok(Choix::Rate { entree, erreur }) => {
                let avis = noter_l_entree_ratee(&chemins, entree.as_deref(), &erreur);
                self.dire(avis);
                return;
            }
            Err(e) => {
                let avis = noter_l_echec(&Programme::MenuWindows(chemins), &e, true);
                self.dire(avis);
                return;
            }
        };
        let Some(action) = action_du_verbe(&verbe, maj) else {
            // Retenu loin de Windows, depuis une page, sans que Récif sache le faire : formater un disque.
            return self.dire(format!("{RIEN_DE_VRAI}."));
        };
        if !regard.tient_malgre_le_chemin(&self.nav) {
            journal::info(format_args!(
                "« {verbe} » du menu de Windows écarté : le dossier ou le choix a changé"
            ));
            return;
        }
        // Une boîte de confirmation ouverte, un renommage refusé : ils se disent déjà.
        if self.boite.is_some() || !self.quitter_le_renommage() {
            return;
        }
        let colle_dans = match (action, cible, choisis.as_slice()) {
            (Action::Coller, CibleMenu::Lignes, [(dossier, true)]) => Some(dossier),
            _ => None,
        };
        let mut contexte = self.contexte();
        // Ce dossier-là reçoit, où que soit la liste.
        if colle_dans.is_some() {
            contexte.montre = Montre::Dossier;
        }
        if let Some(pourquoi) = verbe_impossible(action, &contexte) {
            self.dire(pourquoi);
            return;
        }
        match colle_dans {
            Some(dossier) => self.coller_dans(dossier.clone()),
            None => self.action(action),
        }
    }
}
