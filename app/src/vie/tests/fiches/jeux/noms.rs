//! Un geste pendant qu'un nom s'écrit : le valider range les jeux autrement, et le geste garde celui que l'on
//! voyait sous le pointeur.

use super::*;
use crate::fenetre::appuis;
use crate::liaison::essais::dossier_montre;

const DEUX: CoteUi = CoteUi::Second;

impl Essai {
    /// Trois jeux ; le nouveau nom du premier, pas encore validé, le mettra au bout.
    fn en_nommant() -> Self {
        let e = Self::aux_jeux(&["1", "2", "3"], &[]);
        e.nommer_le_premier();
        e
    }

    fn nommer_le_premier(&self) {
        assert_eq!(self.montres(), ["Phare 1", "Phare 2", "Phare 3"]);
        self.choisir(&[0]);
        self.touche(Key::F2);
        self.ui.set_texte_edite("Zénith".into());
    }

    /// Le premier panneau revient sur les jeux, comme au départ.
    fn revenir_aux_jeux(&self) {
        self.remettre();
        self.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
        self.oublier();
    }

    fn recommencer(&self) {
        self.revenir_aux_jeux();
        self.nommer_le_premier();
    }

    fn cliquer(&self, cote: CoteUi, rang: i32, ctrl: bool, maj: bool) {
        self.geste(|p| p.invoke_cliquer_ligne(cote, rang, ctrl, maj));
    }

    #[track_caller]
    fn sont_choisis(&self, ids: &[&str]) {
        let jeux = Vec::from_iter(ids.iter().map(|id| self.dossier_du_jeu(id)));
        assert_eq!(chemins_choisis(self.numero), jeux);
    }

    #[track_caller]
    fn est_choisi_seul(&self, id: &str) {
        assert_eq!(self.montres(), ["Phare 2", "Phare 3", "Zénith"]);
        self.sont_choisis(&[id]);
    }

    #[track_caller]
    fn est_parti_glisse(&self, id: &str) {
        let glisses = self.fictif.glisses.take();
        assert_eq!(glisses.len(), 1);
        assert_eq!(glisses[0].chemins, [self.dossier_du_jeu(id)]);
    }

    #[track_caller]
    fn montre_le_dossier_de(&self, id: &str) {
        let dossier = self.reel(&format!(r"f\jeu {id}"));
        assert_eq!(dossier_montre(self.numero), Some(dossier));
    }
}

#[test]
fn un_clic_choisit_le_jeu_que_l_on_voyait() {
    let e = Essai::en_nommant();
    e.cliquer(UN, 1, false, false);
    e.est_choisi_seul("2");
}

#[test]
fn ctrl_et_maj_partent_du_jeu_que_l_on_voyait() {
    let e = Essai::en_nommant();
    e.cliquer(UN, 1, true, false);
    e.sont_choisis(&["2", "1"]);
    e.recommencer();
    e.cliquer(UN, 2, false, true);
    e.sont_choisis(&["3", "1"]);
}

#[test]
fn un_clic_droit_ouvre_le_menu_du_jeu_que_l_on_voyait() {
    let e = Essai::en_nommant();
    e.clic_droit(1);
    e.est_choisi_seul("2");
    assert!(e.au_menu(ActionUi::LancerLeJeu).is_some());
}

#[test]
fn le_glisser_emporte_le_jeu_que_l_on_voyait() {
    let e = Essai::en_nommant();
    e.geste(|p| p.invoke_glisser_ligne(UN, 1, false));
    e.est_parti_glisse("2");
}

#[test]
fn un_double_clic_ouvre_le_jeu_que_l_on_voyait() {
    let e = Essai::en_nommant();
    e.geste(|p| p.invoke_ouvrir_ligne(UN, 1));
    e.montre_le_dossier_de("2");
}

/// À la souris, le premier appui valide le nom : le second tombe sur le jeu arrivé sous le pointeur.
#[test]
fn le_second_appui_d_un_double_clic_garde_le_jeu_du_premier() {
    let e = Essai::en_nommant();
    // Le bouton se relâche, puis se presse et se relâche encore ; au-delà, c'est un autre double-clic, sur ce que
    // l'on voit.
    for (depuis_l_appui, ouvert) in [(3, "2"), (5, "3")] {
        e.cliquer(UN, 1, false, false);
        e.est_choisi_seul("2");
        for _ in 1..depuis_l_appui {
            appuis::noter();
        }
        e.cliquer(UN, 1, false, false);
        e.est_choisi_seul("3");
        appuis::noter();
        e.geste(|p| p.invoke_ouvrir_ligne(UN, 1));
        e.montre_le_dossier_de(ouvert);
        e.recommencer();
    }
}

/// Filtrée, la page perd la fiche dont le nouveau nom ne répond plus à la recherche.
#[test]
fn sur_une_page_filtree_le_geste_garde_son_jeu_ou_ne_fait_rien() {
    let e = Essai::aux_jeux(&["1", "2", "3"], &[]);
    let filtrer = || {
        e.geste(|p| p.invoke_chercher(UN, false));
        e.geste(|p| p.invoke_filtrer(UN, "phare".into()));
        e.nommer_le_premier();
    };
    filtrer();
    e.cliquer(UN, 1, false, false);
    assert_eq!(e.montres(), ["Phare 2", "Phare 3"]);
    e.sont_choisis(&["2"]);
    // Celle que l'on visait est partie : aucune autre ne prend le geste.
    let cliquer = || e.cliquer(UN, 0, false, false);
    let ouvrir = || e.geste(|p| p.invoke_ouvrir_ligne(UN, 0));
    let clic_droit = || e.clic_droit(0);
    let glisser = || e.geste(|p| p.invoke_glisser_ligne(UN, 0, false));
    let gestes: [(&str, &dyn Fn()); 4] = [
        ("clic", &cliquer),
        ("double-clic", &ouvrir),
        ("clic droit", &clic_droit),
        ("glisser", &glisser),
    ];
    for (nom, geste) in gestes {
        e.revenir_aux_jeux();
        filtrer();
        geste();
        assert_eq!(e.montres(), ["Phare 2", "Phare 3"], "{nom}");
        assert!(chemins_choisis(e.numero).is_empty(), "{nom}");
        assert!(e.fictif.glisses.borrow().is_empty(), "{nom}");
        assert_eq!(e.au_menu(ActionUi::LancerLeJeu), None, "{nom}");
    }
}

/// Le nom s'écrit d'un côté, et le geste se fait en face, sur les mêmes jeux.
#[test]
fn en_face_le_geste_garde_son_jeu_aussi() {
    let e = Essai::aux_jeux(&["1", "2", "3"], &[]);
    let en_face = || {
        e.revenir_aux_jeux();
        e.geste(|p| p.invoke_prendre(DEUX));
        e.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
        e.geste(|p| p.invoke_prendre(UN));
        e.nommer_le_premier();
    };
    en_face();
    e.cliquer(DEUX, 1, false, false);
    e.est_choisi_seul("2");
    en_face();
    e.geste(|p| p.invoke_menu_ligne(DEUX, 1, 10.0, 10.0, false));
    e.est_choisi_seul("2");
    en_face();
    e.geste(|p| p.invoke_glisser_ligne(DEUX, 1, false));
    e.est_parti_glisse("2");
    en_face();
    e.geste(|p| p.invoke_ouvrir_ligne(DEUX, 1));
    e.montre_le_dossier_de("2");
}
