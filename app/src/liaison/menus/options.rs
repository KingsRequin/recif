//! Le menu des options d'affichage (barre du bas) : comment la liste du panneau actif se regroupe, et ce
//! qu'elle montre. Il reste ouvert après un choix, pour en faire plusieurs.

use recif_core::groupes::{Groupement, Jour};
use recif_core::reglages::Changement;
use recif_core::vues::Affichage;
use recif_ui::{FenetrePrincipale, LigneOption, OptionsUi};
use slint::ComponentHandle;

use super::GenreMenu;
use crate::caches;
use crate::liaison::Liaison;
use crate::reglages;

/// Une ligne du menu.
#[derive(Clone, Copy)]
enum Choix {
    /// Un segment de « Regrouper par » ; le jour ne compte pas.
    Groupe(Groupement),
    DossiersDAbord,
    /// Pour toutes les fenêtres (R827).
    Caches,
    /// L'onglet seul (R844).
    APlat,
}

/// Les lignes du menu, à leur rang dans l'interface, les segments en tête ([`SEGMENTS`]).
const CHOIX: [Choix; 6] = [
    Choix::Groupe(Groupement::Aucun),
    Choix::Groupe(Groupement::Type),
    Choix::Groupe(Groupement::Date(SANS_JOUR)),
    Choix::DossiersDAbord,
    Choix::Caches,
    Choix::APlat,
];

/// Combien de lignes de [`CHOIX`] sont des segments. Une ligne de groupe après une autre option ne se
/// compile pas : elle se montrerait en option.
const SEGMENTS: i32 = {
    let (mut rang, mut segments) = (0, 0);
    while rang < CHOIX.len() {
        if matches!(CHOIX[rang], Choix::Groupe(_)) {
            assert!(segments as usize == rang, "les segments sont en tête");
            segments += 1;
        }
        rang += 1;
    }
    segments
};

const SANS_JOUR: Jour = Jour {
    annee: 0,
    mois: 0,
    jour: 0,
};

impl Choix {
    fn ligne(self, affichage: &Affichage, (a_plat, refus_d_a_plat): (bool, &str)) -> LigneOption {
        let (libelle, coche) = match self {
            Self::Groupe(groupe) => {
                let libelle = match groupe {
                    Groupement::Aucun => "Aucun",
                    Groupement::Type => "Type",
                    Groupement::Date(_) => "Date",
                };
                (libelle, affichage.tri.groupe.vu_de(SANS_JOUR) == groupe)
            }
            Self::DossiersDAbord => ("Dossiers en premier", affichage.tri.dossiers_d_abord),
            Self::Caches => ("Fichiers cachés", caches::montres()),
            Self::APlat => ("Vue à plat", a_plat),
        };
        let infobulle = match self {
            Self::Caches => "Les fichiers protégés de Windows restent masqués",
            Self::APlat => "Les fichiers du dossier et de tous ses sous-dossiers",
            _ => "",
        };
        let pourquoi = match self {
            Self::APlat => refus_d_a_plat,
            _ => "",
        };
        LigneOption {
            libelle: libelle.into(),
            coche,
            infobulle: infobulle.into(),
            pourquoi: pourquoi.into(),
            ..LigneOption::default()
        }
    }
}

/// Dit au menu de cette fenêtre ce qui ne change pas : combien de ses lignes sont des segments.
pub(in crate::liaison) fn preparer(ui: &FenetrePrincipale) {
    ui.global::<OptionsUi>().set_segments(SEGMENTS);
}

/// Les lignes du menu, pour cet affichage, à plat ou non, et pourquoi la vue à plat ne se choisit pas ici, ou rien.
pub(super) fn lignes_des_options(affichage: &Affichage, a_plat: (bool, &str)) -> Vec<LigneOption> {
    (CHOIX.iter())
        .map(|choix| choix.ligne(affichage, a_plat))
        .collect()
}

impl Liaison {
    /// Le bouton des options : leur menu s'ouvre au-dessus (`haut`), son bord droit à `droite`. Un
    /// second clic tombe sur le voile qui le ferme. Un renommage en cours se valide d'abord.
    pub(in crate::liaison) fn ouvrir_les_options(&mut self, droite: f32, haut: f32) {
        if self.quitter_le_renommage() {
            self.ouvrir_menu(GenreMenu::Options, (droite, haut), haut, None);
        }
    }

    /// La ligne de ce rang : le choix se fait, et le menu le montre.
    pub(in crate::liaison) fn regler_une_option(&mut self, rang: usize) {
        let Some(&choix) = CHOIX.get(rang) else {
            return;
        };
        let mut affichage = self.nav.panneau().affichage();
        match choix {
            Choix::Groupe(groupe) => affichage.tri.groupe = groupe,
            Choix::DossiersDAbord => affichage.tri.dossiers_d_abord ^= true,
            Choix::Caches => {
                // Le menu et la page des réglages disent la même chose (R2809) : chaque fenêtre suivra.
                return reglages::changer(Changement::Caches(!caches::montres()));
            }
            Choix::APlat => {
                self.basculer_la_vue_a_plat();
                self.montrer_actions();
                return;
            }
        }
        let actif = self.nav.actif();
        self.regler_l_affichage(actif, |panneau| panneau.poser_affichage(affichage));
        self.montrer_actions();
    }

    /// Cette fenêtre, comme les autres, montre les éléments cachés, ou non.
    pub(in crate::liaison) fn montrer_les_caches(&mut self, voir: bool) {
        self.nav.montrer_les_caches(voir);
        self.apercu.suivre_les_caches();
        self.montrer();
        self.montrer_actions();
    }

    /// La fenêtre redevient active : chaque onglet relit le chemin réel de son dossier (R233), et les
    /// groupes par date se voient d'aujourd'hui (R825). Ce que Récif ne surveille pas a pu changer : les
    /// recherches se relancent.
    pub(in crate::liaison) fn revenir(&mut self) {
        self.nav.verifier_chemins();
        self.nav.relancer_les_recherches();
        for cote in self.nav.poser_le_jour(crate::jour::aujourd_hui()) {
            self.montrer_panneau(cote);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cochees(affichage: &Affichage, a_plat: bool) -> Vec<String> {
        let lignes = lignes_des_options(affichage, (a_plat, ""));
        (lignes.iter().filter(|l| l.coche))
            .map(|l| l.libelle.to_string())
            .collect()
    }

    #[test]
    fn le_menu_coche_l_affichage_en_cours() {
        let mut affichage = Affichage::default();
        assert_eq!(cochees(&affichage, false), ["Aucun", "Dossiers en premier"]);
        affichage.tri.dossiers_d_abord = false;
        affichage.tri.groupe = Groupement::Date(Jour {
            annee: 2026,
            mois: 12,
            jour: 23,
        });
        assert_eq!(cochees(&affichage, false), ["Date"]);
        caches::montrer(true);
        assert_eq!(cochees(&affichage, false), ["Date", "Fichiers cachés"]);
        assert_eq!(
            cochees(&affichage, true),
            ["Date", "Fichiers cachés", "Vue à plat"]
        );
    }
}
