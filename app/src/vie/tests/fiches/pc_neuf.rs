//! Un PC où rien de ce que Récif sait employer n'est installé : ni assistant, ni Windows Terminal, ni VS Code, ni `adb`, ni
//! serveur, ni Everything. Rien n'y propose ce qui n'y ferait rien.

use recif_lien::pose::Etat;
use recif_ui::{AssistantsUi, ReglagesUi, SectionAilleurs};
use slint::Model;

use super::*;
use crate::exterieur::Programme;
use crate::ouvriers::recherche::Sans;

impl Essai {
    fn sur_un_pc_neuf() -> Self {
        let e = Self::installee(Etat::Eteint);
        // Claude Code y est : sans Windows Terminal, il ne s'ouvrirait pas.
        e.fictif.reglages.terminal.set(false);
        e.fictif.reglages.vscode.set(false);
        e.fictif.lieux.avec_adb(false);
        let absent = Sans::Arrete { installe: false };
        e.fictif.sans_everything.set(Some(absent));
        // Ouvrir la page relit tout ce qui se cherche sur ce PC.
        e.ouvrir_les_reglages();
        e.presser(Key::Escape);
        e
    }

    fn du_menu(&self, rang: i32) -> Vec<String> {
        self.geste(|p| p.invoke_menu_ligne(UN, rang, 10.0, 10.0, false));
        let lignes = self.ui.get_menu_actions();
        let lignes = lignes.iter().map(|l| l.libelle.into()).collect();
        self.ui.invoke_fermer_menu_actions();
        self.tourner();
        lignes
    }
}

#[test]
fn sans_rien_d_installe_aucune_ligne_morte() {
    let e = Essai::sur_un_pc_neuf();
    assert_eq!(e.ui.global::<SectionAilleurs>().get_hotes().row_count(), 0);
    let ici = e.ui.global::<AssistantsUi>().get_ici();
    assert!(!ici.claude_code && !ici.codex);
    let serveur = e.ui.global::<AssistantsUi>().get_chez_un_serveur();
    assert!(!serveur.claude_code && !serveur.codex);
    for rang in [DOSSIER, FICHIER] {
        for ligne in e.du_menu(rang) {
            let mort =
                ["Claude", "Codex", "VS Code", "terminal", "télé"].map(|nom| ligne.contains(nom));
            assert_eq!(mort, [false; 5], "« {ligne} »");
        }
    }
    e.ouvrir_les_reglages();
    let cles = |e: &Essai| -> Vec<String> {
        let lignes = e.ui.global::<ReglagesUi>().get_lignes();
        lignes.iter().map(|l| l.cle.into()).collect()
    };
    e.aller_a_la_rubrique("Assistants");
    assert!(!cles(&e).contains(&"sans-demande".to_owned()));
    e.aller_a_la_rubrique("Barre latérale");
    let barre = cles(&e);
    assert!(
        barre.iter().all(|cle| !cle.starts_with("hote.")),
        "{barre:?}"
    );
    assert!(barre.contains(&"propos.telephone".to_owned()));
}

/// La note d'une recherche mène au site d'Everything ; elle ne propose pas de lancer ce qui n'est pas là.
#[test]
fn sans_everything_la_note_mene_a_son_site() {
    let e = Essai::sur_un_pc_neuf();
    let en_face = CoteUi::Second;
    e.geste(|p| p.invoke_chercher(en_face, false));
    e.geste(|p| p.invoke_filtrer(en_face, "x".into()));
    let note = e.ui.global::<Panneaux>().get_note_2();
    assert_eq!(
        (note.texte.as_str(), note.bouton.as_str()),
        (
            "Everything n'est pas installé : recherche plus lente",
            "Site d'Everything"
        )
    );
    e.geste(|p| p.invoke_lancer_everything(en_face));
    let site = Programme::Adresse("https://www.voidtools.com/fr-fr/".into());
    assert_eq!(e.fictif.lances.take(), [site]);
}
