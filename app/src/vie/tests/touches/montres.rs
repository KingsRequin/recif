//! Ce qui montre un raccourci suit la table, tout de suite et dans toutes les fenêtres.

use recif_apercu::office::EvenementOffice;
use recif_core::raccourcis::Commande;
use recif_core::reglages::Changement;
use recif_ui::{AssistantUi, AssistantsMontres, AssistantsUi, LigneAction, Raccourcis};

use super::*;
use crate::liaison::nouvelle_d_office;
use crate::reglages;

impl Essai {
    /// Un changement dans les réglages ; `touche` vide : plus de raccourci.
    fn changer(&self, commande: Commande, touche: &str) {
        let cle = commande.cle().to_owned();
        reglages::changer(Changement::Raccourci(cle, Some(touche.to_owned())));
        self.tourner();
    }

    fn montre(&self, lignes: &slint::ModelRc<LigneAction>, libelle: &str) -> String {
        let ligne = lignes.iter().find(|l| l.libelle == libelle);
        let ligne = ligne.unwrap_or_else(|| panic!("{libelle}"));
        ligne.raccourci.to_string()
    }
}

#[test]
fn un_menu_montre_le_raccourci_change() {
    const CHEMIN: &str = "Copier le chemin";
    let e = Essai::nouveau();
    e.banc.ouvrir(Some("e"));
    e.tourner();
    let autre = e.banc.fenetre();
    e.remettre(Lieu::Menu);
    let au_menu = |libelle| e.montre(&e.ui.get_menu_actions(), libelle);
    assert_eq!(au_menu(CHEMIN), "Ctrl+Maj+C");
    assert_eq!(au_menu("Supprimer"), "Suppr");
    // Le menu ouvert, la barre du bas et le reste de chaque fenêtre.
    e.changer(Commande::CopierChemin, "Alt+K");
    e.changer(Commande::CopierEnFace, "Ctrl+Maj+D");
    e.changer(Commande::Supprimer, "Ctrl+E");
    assert_eq!(au_menu(CHEMIN), "Alt+K");
    for ui in [&e.ui, &autre] {
        assert_eq!(e.montre(&ui.get_actions_barre(), "Supprimer"), "Ctrl+E");
        assert_eq!(ui.global::<Raccourcis>().get_copier_en_face(), "Ctrl+Maj+D");
    }
    // Une fenêtre née après.
    e.banc.ouvrir(Some("e"));
    e.tourner();
    let neuve = e.banc.fenetre();
    let ecrit = neuve.global::<Raccourcis>().get_copier_en_face();
    assert_eq!(ecrit, "Ctrl+Maj+D");
}

/// Win+Espace : une fenêtre l'apprend de Windows, chacune relit la table.
#[test]
fn une_autre_disposition_du_clavier_se_relit_partout() {
    let e = Essai::nouveau();
    e.banc.ouvrir(Some("e"));
    e.tourner();
    let autre = e.banc.fenetre();
    let montres = [&e.ui, &autre].map(|ui| ui.global::<Raccourcis>());
    for montres in &montres {
        montres.set_copier_en_face("d'avant".into());
    }
    let cadre = e.banc.vie(|vie| Rc::clone(&vie.fenetres[0].barre));
    cadre.feindre_un_changement_de_clavier();
    e.tourner();
    for montres in &montres {
        assert_eq!(montres.get_copier_en_face(), "F7");
    }
}

#[test]
fn sans_raccourci_pas_de_parentheses() {
    let e = Essai::nouveau();
    e.remettre(Lieu::Menu);
    let avec = || {
        let montres = e.ui.global::<Raccourcis>();
        let touche = montres.get_fermer_onglet();
        montres.invoke_avec("Fermer l'onglet".into(), touche)
    };
    assert_eq!(avec(), "Fermer l'onglet (Ctrl+W)");
    for commande in Commande::TOUTES {
        e.changer(commande, "");
    }
    assert_eq!(avec(), "Fermer l'onglet");
    for libelle in ["Copier le chemin", "Renommer", "Supprimer"] {
        assert_eq!(e.montre(&e.ui.get_menu_actions(), libelle), "", "{libelle}");
    }
    assert_eq!(e.montre(&e.ui.get_menu_actions(), "Copier"), "Ctrl+C");
}

#[test]
fn codex_seul_montre_la_premiere() {
    let e = Essai::nouveau();
    let assistants = e.ui.global::<AssistantsUi>();
    let touche = |assistant, claude_code| {
        let montres = AssistantsMontres {
            claude_code,
            codex: true,
        };
        assistants.invoke_touche(assistant, montres).to_string()
    };
    assert_eq!(touche(AssistantUi::Codex, false), "F12");
    assert_eq!(touche(AssistantUi::Codex, true), "Maj+F12");
    e.changer(Commande::Assistant1, "Ctrl+E");
    assert_eq!(touche(AssistantUi::Codex, false), "Ctrl+E");
    assert_eq!(touche(AssistantUi::ClaudeCode, true), "Ctrl+E");
    assert_eq!(touche(AssistantUi::Codex, true), "Maj+F12");
}

/// Un document Office, qui a pris le clavier, rend à Récif la touche de l'aperçu : celle des réglages.
#[test]
fn un_document_rend_la_touche_de_l_apercu() {
    const ALT: [bool; 3] = [false, false, true];
    const ALT_MAJ: [bool; 3] = [false, true, true];
    let e = Essai::nouveau();
    let rendues = || {
        let tapees = e.fictif.touches_de_l_apercu.borrow();
        let tapees = (tapees.iter()).map(|t| (char::from(t.code as u8), [t.ctrl, t.maj, t.alt]));
        tapees.collect::<Vec<_>>()
    };
    assert_eq!(rendues(), [('P', ALT), ('P', ALT_MAJ)]);
    e.changer(Commande::Apercu, "Ctrl+E");
    assert_eq!(rendues(), [('E', [true, false, false])]);
    e.changer(Commande::Apercu, "");
    assert_eq!(rendues(), []);

    let ouvert = || e.ui.global::<ApercuUi>().get_ouvert();
    let avant = ouvert();
    nouvelle_d_office(e.numero, EvenementOffice::BasculerApercu);
    assert_eq!(ouvert(), !avant);
}
