//! Où un menu s'est ouvert : ailleurs, une même ligne ferait autre chose.

use recif_core::historique::Lieu;

use crate::navigation::{Effets, Evenement, Navigation};

/// Où était l'onglet montré quand le menu s'est ouvert, et ce qui s'y cherchait : le texte, la portée et
/// les filtres.
pub(super) struct LieuDuMenu(Lieu);

impl LieuDuMenu {
    pub(super) fn de(nav: &Navigation) -> Self {
        let panneau = nav.panneau();
        Self(Lieu {
            recherche: panneau.recherche().cloned(),
            ..panneau.lieu()
        })
    }

    /// L'onglet montré y est encore, même si son dossier s'écrit dans une autre casse.
    pub(super) fn tient(&self, nav: &Navigation) -> bool {
        let Self(ici) = Self::de(nav);
        self.0.meme_endroit(&ici) && self.0.recherche == ici.recherche
    }
}

/// `nav` reçoit `evenement` ; le lieu du menu ouvert suit le dossier dont une lecture corrige l'écriture :
/// d'un nom court à son nom long, rien d'autre ne dit que c'est le même.
pub(super) fn recevoir(
    nav: &mut Navigation,
    menu: Option<&mut LieuDuMenu>,
    evenement: Evenement,
) -> Effets {
    let corrige = evenement.corrige_l_ecriture();
    let menu = menu.filter(|menu| corrige && menu.tient(nav));
    let effets = nav.recevoir(evenement);
    if let Some(menu) = menu {
        *menu = LieuDuMenu::de(nav);
    }
    effets
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::mpsc::{self, Receiver};
    use std::time::Duration;

    use recif_core::noms_suivis::Deplacements;
    use recif_sys::liste::vraie_casse;

    use super::*;
    use crate::ouvriers::Lecture;

    /// Contre un blocage seulement.
    const GARDE_FOU: Duration = Duration::from_secs(30);

    /// Une navigation sur un dossier temporaire, qui a un sous-dossier « Images » et un autre « Notes ».
    struct Essai {
        _tmp: tempfile::TempDir,
        racine: PathBuf,
        nav: Navigation,
        recus: Receiver<Evenement>,
    }

    impl Essai {
        fn nouveau() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let racine = vraie_casse(tmp.path()).unwrap();
            for nom in ["Images", "Notes"] {
                fs::create_dir(racine.join(nom)).unwrap();
            }
            let (envoi, recus) = mpsc::channel();
            let poste = Arc::new(move |evenement| {
                let _ = envoi.send(evenement);
            });
            let mut essai = Self {
                nav: Navigation::new(&racine, poste),
                _tmp: tmp,
                racine,
                recus,
            };
            essai.lire(None, |_| {});
            essai
        }

        /// La lecture en cours va au bout ; `retouche` passe sur ses nouvelles.
        fn lire(&mut self, mut menu: Option<&mut LieuDuMenu>, retouche: impl Fn(&mut Evenement)) {
            while self.nav.panneau().lit_encore() {
                let mut evenement = self.recus.recv_timeout(GARDE_FOU).expect("une nouvelle");
                retouche(&mut evenement);
                recevoir(&mut self.nav, menu.as_deref_mut(), evenement);
            }
        }

        fn montre(&self) -> PathBuf {
            self.nav.panneau().emplacement()
        }
    }

    #[test]
    fn la_casse_corrigee_laisse_le_menu_ou_il_est() {
        let mut essai = Essai::nouveau();
        essai.nav.aller(&essai.racine.join("iMAGES"));
        let mut menu = LieuDuMenu::de(&essai.nav);
        essai.lire(Some(&mut menu), |_| {});
        let ecrit = essai.racine.join("Images");
        assert_eq!(essai.montre().as_os_str(), ecrit.as_os_str());
        assert!(menu.tient(&essai.nav), "le même dossier");
        // Le dossier prend une autre casse, sans qu'aucune lecture ne la corrige.
        let renomme = (ecrit, essai.racine.join("IMAGES"));
        assert!((essai.nav).chemins_deplaces(&Deplacements::de(std::slice::from_ref(&renomme))));
        assert_eq!(essai.montre().as_os_str(), renomme.1.as_os_str());
        assert!(menu.tient(&essai.nav), "le même dossier");
    }

    #[test]
    fn un_nom_court_corrige_emmene_le_menu() {
        let mut essai = Essai::nouveau();
        // Tous les disques ne fabriquent pas de noms courts : la correction se retouche, comme si « Images »
        // était celui de « Notes ».
        let long = essai.racine.join("Notes");
        essai.nav.aller(&essai.racine.join("iMAGES"));
        let mut menu = LieuDuMenu::de(&essai.nav);
        essai.lire(Some(&mut menu), |evenement| {
            if let Evenement::Lecture {
                lecture: Lecture::Emplacement { chemin, .. },
                ..
            } = evenement
            {
                chemin.clone_from(&long);
            }
        });
        assert_eq!(essai.montre(), long);
        assert!(menu.tient(&essai.nav), "le même dossier");
    }

    #[test]
    fn ailleurs_le_menu_ne_tient_plus() {
        let mut essai = Essai::nouveau();
        let mut menu = LieuDuMenu::de(&essai.nav);
        essai.nav.aller(&essai.racine.join("nOTES"));
        assert!(!menu.tient(&essai.nav), "un autre dossier");
        // La correction de cet autre dossier n'y emmène pas le menu.
        essai.lire(Some(&mut menu), |_| {});
        assert_eq!(essai.montre(), essai.racine.join("Notes"));
        assert!(!menu.tient(&essai.nav));

        let menu = LieuDuMenu::de(&essai.nav);
        essai.nav.panneau_mut().filtrer("été");
        assert!(!menu.tient(&essai.nav), "une autre liste du même dossier");
    }
}
