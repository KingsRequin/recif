//! Les boutons des assistants d'une fiche : ils s'ouvrent dans le dossier de cette fiche, et rien d'autre ne bouge.

use recif_ui::AssistantUi;

use super::*;
use crate::exterieur::Programme;

impl Essai {
    /// Presse les deux boutons de la fiche `rang`, et rend ce qui s'est lancé.
    fn assistants(&self, rang: i32) -> Vec<Programme> {
        for assistant in [AssistantUi::ClaudeCode, AssistantUi::Codex] {
            self.geste(|p| p.invoke_ouvrir_l_assistant_de_la_fiche(UN, rang, assistant));
        }
        self.fictif.lances.take()
    }

    fn ouvert_dans(&self, nom: &str) -> Vec<Programme> {
        let dossier = self.banc.chemin(nom);
        vec![
            Programme::ClaudeCode(dossier.clone()),
            Programme::Codex(dossier),
        ]
    }
}

#[test]
fn ils_s_ouvrent_dans_le_dossier_de_la_fiche_sans_toucher_au_choix() {
    let e = Essai::neuf();
    e.choisir(&[AUTRE, FICHIER]);
    let choisis = chemins_choisis(e.numero);
    assert_eq!(e.assistants(DOSSIER), e.ouvert_dans(FICHES[0]));
    assert_eq!(chemins_choisis(e.numero), choisis);
    assert!(e.sur_la_page());

    // Depuis l'autre panneau : son choix reste le sien.
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    assert_eq!(e.assistants(AUTRE), e.ouvert_dans(FICHES[1]));
    assert_eq!(chemins_choisis(e.numero), choisis);
}

/// Filtrée, réduite ou réordonnée, la page n'a plus les mêmes fiches aux mêmes rangs.
#[test]
fn ils_visent_la_fiche_qui_est_a_ce_rang_maintenant() {
    let e = Essai::neuf();
    e.geste(|p| p.invoke_filtrer(UN, "autre".into()));
    assert_eq!(e.assistants(0), e.ouvert_dans(FICHES[1]));
    e.geste(|p| p.invoke_fermer_recherche(UN));

    let autre = e.banc.chemin(FICHES[1]);
    pages::changer(|p| p.deplacer(&IdPage::projets(), std::slice::from_ref(&autre), 0)).unwrap();
    e.tourner();
    assert_eq!(e.assistants(0), e.ouvert_dans(FICHES[1]));
    assert_eq!(e.assistants(1), e.ouvert_dans(FICHES[0]));

    pages::changer(|p| p.retirer(&IdPage::projets(), &[autre])).unwrap();
    e.tourner();
    assert_eq!(e.assistants(0), e.ouvert_dans(FICHES[0]));
}

/// Éteints, ils ne lancent rien ; ni pour un fichier, ni pour une cellule dont la fiche est partie.
#[test]
fn ils_ne_partent_pas_vers_un_absent() {
    let e = Essai::neuf();
    for rang in [PARTI, FICHIER, 4, -1] {
        assert_eq!(e.assistants(rang), [], "{rang}");
    }
    e.fictif.retenir_les_relectures.set(true);
    e.remettre();
    assert_eq!(e.assistants(DOSSIER), [], "son disque n'a pas répondu");
}
