//! Lâcher des éléments sur une page : ils s'y ajoutent, d'où qu'ils viennent, et restent où ils sont.

use recif_core::depot::EffetsDepot;
use recif_sys::glisser::Depart;

use super::*;
use crate::liaison::depot::lacher;
use crate::liaison::essais::{onglet_de, page_de_la_barre};

const RIEN: Touches = Touches {
    ctrl: false,
    maj: false,
    alt: false,
    droit: false,
};
const PROJETS: usize = 0;
const JEUX: usize = 1;

fn toutes_les_touches() -> impl Iterator<Item = Touches> {
    (0..16).map(|n| Touches {
        ctrl: n & 1 != 0,
        maj: n & 2 != 0,
        alt: n & 4 != 0,
        droit: n & 8 != 0,
    })
}

impl Essai {
    /// Ces éléments, glissés depuis un autre programme, qui permet tout.
    pub(super) fn lacher_dehors(
        &self,
        noms: &[&str],
        (x, y): (f32, f32),
        touches: Touches,
    ) -> EffetsDepot {
        let depart = Depart {
            chemins: noms.iter().map(|nom| self.banc.chemin(nom)).collect(),
            droit: touches.droit,
            noms: Vec::new(),
            image: None,
            permis: EffetsDepot::TOUS,
        };
        let effet = lacher(self.numero, &depart, Lache { x, y, touches });
        self.tourner();
        effet
    }

    fn page_de_la_barre(&self, rang: usize) -> (f32, f32) {
        page_de_la_barre(self.numero, rang)
    }

    fn menu_ferme(&self) -> bool {
        self.ui.get_menu_genre() == recif_ui::GenreMenuUi::Aucun
    }
}

/// Quelles que soient les touches et le bouton : un lien annoncé, aucune opération, aucun menu.
#[test]
fn sur_une_page_de_la_barre_ce_qui_vient_de_windows_s_ajoute() {
    let e = Essai::neuf();
    for touches in toutes_les_touches() {
        let effet = e.lacher_dehors(&[SEUL, r"b\autre"], e.page_de_la_barre(JEUX), touches);
        assert_eq!(effet, EffetsDepot::LIEN, "{touches:?}");
        let attendus = [SEUL, r"b\autre"].map(|nom| e.banc.chemin(nom));
        assert_eq!(e.jeux(), attendus, "{touches:?}");
        assert!(e.demandes().is_empty() && e.menu_ferme(), "{touches:?}");
        assert_eq!(e.avis(), "2 éléments ajoutés à la page « Jeux ».");
        e.texte("z", true, false);
        assert!(e.jeux().is_empty());
    }
    let dossiers = |e: &Essai| {
        e.lacher_dehors(&[SEUL, r"b\autre"], e.page_de_la_barre(JEUX), RIEN);
        let lus = |p: &Page| p.elements.iter().map(|e| e.est_dossier).collect::<Vec<_>>();
        pages::avec(|p| lus(p.page(&IdPage::jeux()).unwrap())).unwrap()
    };
    assert_eq!(dossiers(&e), [false, true]);
    assert_eq!(e.fiches(), FICHES);
    assert!(e.sur_la_page(), "le panneau n'a pas bougé");
}

/// L'actif reste où il est, même quand l'onglet visé est celui d'en face.
#[test]
fn sur_l_onglet_d_une_page_ou_dans_la_page_ouverte() {
    let e = Essai::neuf();
    let ajoutee = [FICHES[0], FICHES[1], FICHES[2], FICHES[3], SEUL];
    let en_face = onglet_de(e.numero, Cote::Second, 1);
    let vide = vide_de(e.numero, Cote::Premier);
    let fichier = centre_de(e.numero, Cote::Premier, FICHIER as usize);
    let parti = centre_de(e.numero, Cote::Premier, PARTI as usize);
    for ou in [en_face, vide, fichier, parti] {
        assert_eq!(e.lacher_dehors(&[SEUL], ou, RIEN), EffetsDepot::LIEN);
        assert_eq!(e.fiches(), ajoutee, "{ou:?}");
        assert!(e.demandes().is_empty());
        assert!(e.sur_la_page());
        e.remettre();
    }
    // Sur l'onglet d'un dossier, dans ce dossier, comme toujours.
    let dossier = onglet_de(e.numero, Cote::Premier, 1);
    e.lacher_dehors(&[SEUL], dossier, Touches { ctrl: true, ..RIEN });
    assert!(matches!(&e.demandes()[..], [Demande::Copier { .. }]));
    assert_eq!(e.fiches(), FICHES);
}

#[test]
fn une_fiche_glissee_vers_une_autre_page_reste_sur_la_sienne() {
    let e = Essai::neuf();
    for touches in toutes_les_touches() {
        e.choisir(&[DOSSIER, FICHIER]);
        e.glisser(DOSSIER, e.page_de_la_barre(JEUX), touches);
        let deux = [FICHES[0], FICHES[2]].map(|nom| e.banc.chemin(nom));
        assert_eq!(e.jeux(), deux, "{touches:?}");
        assert_eq!(e.fiches(), FICHES, "{touches:?}");
        assert!(e.demandes().is_empty(), "{touches:?}");
        e.texte("z", true, false);
        e.remettre();
    }
}

#[test]
fn ce_qui_y_est_deja_se_dit_et_ne_se_double_pas() {
    let e = Essai::neuf();
    e.lacher_dehors(&[FICHES[0]], e.page_de_la_barre(PROJETS), RIEN);
    assert_eq!(e.avis(), "Déjà sur la page « Projets ».");
    assert_eq!(e.fiches(), FICHES);
    e.lacher_dehors(&[FICHES[0], FICHES[2]], e.page_de_la_barre(PROJETS), RIEN);
    let deux = "Ces 2 éléments sont déjà sur la page « Projets ».";
    assert_eq!(e.avis(), deux);
    // Une fiche lâchée sur sa propre page, dans la barre : de même.
    e.glisser(DOSSIER, e.page_de_la_barre(PROJETS), RIEN);
    assert_eq!(e.avis(), "Déjà sur la page « Projets ».");
    assert_eq!(e.fiches(), FICHES);
    // Les autres s'ajoutent.
    e.lacher_dehors(&[FICHES[0], SEUL], e.page_de_la_barre(PROJETS), RIEN);
    let un = "1 élément ajouté à la page « Projets », 1 y était déjà.";
    assert_eq!(e.avis(), un);
}

/// Parti avant d'être lu, un élément ne fait pas de fiche ; les autres, si.
#[test]
fn ce_qui_n_existe_plus_ne_s_ajoute_pas() {
    let e = Essai::neuf();
    e.lacher_dehors(&[r"d\parti"], e.page_de_la_barre(JEUX), RIEN);
    assert_eq!(e.avis(), "1 élément n'existe plus.");
    assert!(e.jeux().is_empty());
    e.lacher_dehors(&[r"d\parti", SEUL], e.page_de_la_barre(JEUX), RIEN);
    let un = "1 élément ajouté à la page « Jeux ». 1 élément n'existe plus.";
    assert_eq!(e.avis(), un);
    assert_eq!(e.jeux(), [e.banc.chemin(SEUL)]);
}

#[test]
fn des_pages_pas_encore_lues_ne_recoivent_rien() {
    let e = Essai::neuf();
    let ou = e.page_de_la_barre(JEUX);
    pages::tenues_par_un_autre();
    e.lacher_dehors(&[SEUL], ou, RIEN);
    assert_eq!(e.avis(), pages::PAS_ENCORE_LUES);
    assert!(e.demandes().is_empty());
    pages::lues(Pages::default());
    assert!(e.jeux().is_empty());
}
