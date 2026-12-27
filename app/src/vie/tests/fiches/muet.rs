//! La liste gardée d'un partage qui ne répond plus : on en copie, rien n'y change avant qu'elle ne soit relue.

use recif_core::depot::EffetsDepot;
use recif_sys::donnees::Fichiers;

use super::*;
use crate::actions::ne_repond_plus;
use crate::exterieur::Muet;
use crate::liaison::essais::onglet_de;

const SOUS: i32 = 0;
const A: i32 = 1;
const B: i32 = 2;
const RIEN: Touches = Touches {
    ctrl: false,
    maj: false,
    alt: false,
    droit: false,
};

/// Le dossier `e` (`sous`, `a.txt`, `b.txt`), montré et lu ; en face, `c`.
fn dans_un_dossier() -> Essai {
    let e = Essai::neuf();
    fs::create_dir(e.banc.chemin(r"e\sous")).unwrap();
    for nom in ["a.txt", "b.txt"] {
        fs::write(e.banc.chemin("e").join(nom), "").unwrap();
    }
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    e
}

impl Essai {
    fn se_taire(&self) {
        let muet = Muet::sans_reponse(self.reel("e"));
        self.fictif.muet.replace(Some(muet));
        self.touche(Key::F5);
    }

    /// Rien n'est parti, et la phrase le dit.
    fn est_refuse(&self, quoi: &str) {
        assert_eq!(self.avis(), format!("{}.", ne_repond_plus()), "{quoi}");
        assert!(self.demandes().is_empty(), "{quoi}");
        assert!(!self.boite_ouverte(), "{quoi}");
        // L'avis part avec le choix.
        self.choisir(&[B]);
        self.choisir(&[A]);
    }
}

#[test]
fn rien_ne_change_dans_la_liste_d_un_partage_muet() {
    let e = dans_un_dossier();
    e.se_taire();
    e.choisir(&[A]);
    let fichiers = Fichiers {
        chemins: vec![e.banc.chemin(SEUL)],
        coupes: false,
        d_ailleurs: false,
    };
    e.fictif.presse_papiers.replace(Some(fichiers));
    for action in [
        Action::Supprimer,
        Action::SupprimerDefinitivement,
        Action::Renommer,
        Action::Couper,
        Action::Coller,
        Action::DeplacerEnFace,
        Action::NouveauDossier,
        Action::NouveauFichier,
        Action::PlusDOptions,
    ] {
        e.action(action);
        e.est_refuse(&format!("{action:?}"));
    }
    // Maj et clic droit ouvrent le même menu de Windows, qui supprime et renomme.
    let lances = e.fictif.lances.borrow().len();
    e.geste(|p| p.invoke_menu_ligne(UN, A, 10.0, 10.0, true));
    e.est_refuse("Maj+clic droit");
    e.geste(|p| p.invoke_menu_fond(UN, 10.0, 600.0, true));
    e.est_refuse("Maj+clic droit sur le fond");
    assert_eq!(e.fictif.lances.borrow().len(), lances);
    // Ce que d'autres y lâchent n'y va pas, ni dans un de ses dossiers, ni sur son onglet.
    for ou in [
        vide_de(e.numero, Cote::Premier),
        centre_de(e.numero, Cote::Premier, SOUS as usize),
        onglet_de(e.numero, Cote::Premier, 1),
    ] {
        assert_eq!(e.lacher_dehors(&[SEUL], ou, RIEN), EffetsDepot::AUCUN);
        assert!(e.demandes().is_empty());
    }

    // On en copie, au clavier, en face et à la souris.
    e.action(Action::Copier);
    let copie = e.fictif.presse_papiers.borrow().clone().unwrap();
    assert_eq!(
        (copie.chemins, copie.coupes),
        (vec![e.reel(r"e\a.txt")], false)
    );
    e.action(Action::CopierEnFace);
    assert!(matches!(&e.demandes()[..], [Demande::Copier { .. }]));
    e.oublier();
    e.glisser(A, vide_de(e.numero, Cote::Second), RIEN);
    assert_eq!(
        e.fictif.glisses.borrow()[0].permis,
        EffetsDepot::SANS_DEPLACER
    );
    assert!(matches!(&e.demandes()[..], [Demande::Copier { .. }]));
}

#[test]
fn revenu_le_partage_se_relit_avant_de_rendre_ses_gestes() {
    let e = dans_un_dossier();
    e.se_taire();
    fs::remove_file(e.banc.chemin(r"e\a.txt")).unwrap();
    e.fictif.muet.take();
    e.choisir(&[A]);
    e.action(Action::Supprimer);
    e.est_refuse("pas encore relu");
    // De retour sur la fenêtre, la liste se relit d'elle-même.
    for active in [false, true] {
        (e.ui.window()).dispatch_event(WindowEvent::WindowActiveChanged(active));
        crate::liaison::activite(e.numero, active);
        e.tourner();
    }
    e.choisir(&[A]);
    assert_eq!(chemins_choisis(e.numero), [e.reel(r"e\b.txt")]);
    e.action(Action::Supprimer);
    assert!(matches!(&e.demandes()[..], [Demande::Corbeille { .. }]));
}

#[test]
fn rien_n_arrive_dans_un_partage_muet_en_face() {
    let e = dans_un_dossier();
    e.se_taire();
    let ui = &e.ui;
    ui.global::<Panneaux>().invoke_prendre(CoteUi::Second);
    fs::write(e.banc.chemin(r"c\x.txt"), "").unwrap();
    e.touche(Key::F5);
    e.geste(|p| p.invoke_cliquer_ligne(CoteUi::Second, 0, false, false));
    for action in [Action::CopierEnFace, Action::DeplacerEnFace] {
        e.action(action);
        assert_eq!(e.avis(), format!("{}.", ne_repond_plus()), "{action:?}");
        assert!(e.demandes().is_empty(), "{action:?}");
        e.geste(|p| p.invoke_cliquer_ligne(CoteUi::Second, 0, false, false));
    }
}

/// Le partage se tait pendant que la question attend sa réponse.
#[test]
fn une_suppression_confirmee_trop_tard_ne_part_pas() {
    let e = dans_un_dossier();
    e.choisir(&[A]);
    e.action(Action::SupprimerDefinitivement);
    assert!(e.boite_ouverte());
    (e.fictif.muet).replace(Some(Muet::sans_reponse(e.reel("e"))));
    crate::liaison::essais::relire(e.numero, Cote::Premier);
    e.tourner();
    e.confirmer();
    e.est_refuse("après la question");
}

/// Ce que Récif vient de faire a pu changer le dossier, et aucune surveillance ne le dira.
#[test]
fn une_operation_finie_relit_la_liste_gardee() {
    let e = dans_un_dossier();
    e.se_taire();
    fs::remove_file(e.banc.chemin(r"e\a.txt")).unwrap();
    e.choisir(&[B]);
    e.fictif.muet.take();
    e.action(Action::CopierEnFace);
    assert!(matches!(&e.demandes()[..], [Demande::Copier { .. }]));
    e.oublier();
    e.choisir(&[A]);
    assert_eq!(chemins_choisis(e.numero), [e.reel(r"e\b.txt")]);
}
