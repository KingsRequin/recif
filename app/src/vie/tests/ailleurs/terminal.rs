//! Un terminal et les assistants dans un lieu distant : chez son serveur, dans son dossier, et jamais sur ce PC.

use recif_core::assistants::{Assistant, Assistants};
use recif_core::distant::Panne;
use recif_core::distant::commande::CommandeDeTerminal;
use recif_ui::{ApercuUi, AssistantUi, AssistantsUi};
use slint::Model;

use super::*;
use crate::actions::Action;
use crate::exterieur::Programme;

const D_UN_TELEPHONE: &str = "Pas de terminal sur un téléphone";

fn chez(alias: &str, quoi: CommandeDeTerminal) -> Programme {
    let Hote::Serveur(alias) = recif_distant::Faux::default().serveur(alias) else {
        unreachable!()
    };
    Programme::Distant { alias, quoi }
}

fn chemin(texte: &str) -> CheminDistant {
    CheminDistant::new(texte).unwrap()
}

impl Essai {
    fn lances(&self) -> Vec<Programme> {
        self.fictif.lances.take()
    }

    fn action(&self, action: Action) {
        self.ui.invoke_choisir_action(vers_ui(action));
        self.tourner();
    }

    fn bouton(&self, texte: &str) {
        assert_eq!(self.ui.global::<Panneaux>().get_liste_1().bouton, texte);
        self.geste(|p| p.invoke_agir_ailleurs(UN, texte.into()));
    }

    fn refus_de_l_adresse(&self) -> String {
        let adresse = self.ui.global::<Panneaux>().get_adresse_1();
        adresse.refus_des_assistants.into()
    }

    /// Les programmes que propose le menu qui vient de s'ouvrir.
    fn au_menu(&self) -> Vec<(String, bool)> {
        let lignes: Vec<_> = self.ui.get_menu_actions().iter().collect();
        self.ui.invoke_fermer_menu_actions();
        self.tourner();
        let noms = ["Claude Code", "Codex", "terminal"];
        let siennes = lignes
            .iter()
            .filter(|l| noms.iter().any(|nom| l.libelle.contains(nom)));
        siennes.map(|l| (l.libelle.to_string(), l.active)).collect()
    }
}

/// Le dossier choisi seul, sinon celui qui se montre ; par le menu, par F12 et par les boutons.
#[test]
fn le_terminal_s_ouvre_chez_le_serveur_dans_le_dossier() {
    let e = Essai::nouveau();
    // Rouvert avec la session, pas encore connecté : son dossier est connu.
    e.action(Action::Terminal);
    let terminal = |dossier| chez("alpha", CommandeDeTerminal::Shell(chemin(dossier)));
    assert_eq!(e.lances(), [terminal("/srv/app")]);
    assert!(
        e.fictif.lieux.gestes().is_empty(),
        "Récif ne joint personne"
    );

    e.dans_app();
    e.action(Action::Terminal);
    assert_eq!(e.lances(), [terminal("/srv/app")]);
    e.choisir(FICHIER);
    e.action(Action::Terminal);
    assert_eq!(e.lances(), [terminal("/srv/app")]);
    e.choisir(DOSSIER);
    e.action(Action::Terminal);
    assert_eq!(e.lances(), [terminal("/srv/app/src")]);

    let claude = || chez("alpha", CommandeDeTerminal::Claude(chemin("/srv/app/src")));
    let codex = || chez("alpha", CommandeDeTerminal::Codex(chemin("/srv/app/src")));
    f12(&e.ui, false);
    e.tourner();
    assert_eq!(e.lances(), [claude()]);
    f12(&e.ui, true);
    e.tourner();
    assert_eq!(e.lances(), [codex()]);
    for (assistant, attendu) in [
        (AssistantUi::ClaudeCode, claude()),
        (AssistantUi::Codex, codex()),
    ] {
        e.ui.invoke_ouvrir_l_assistant(assistant);
        e.tourner();
        let apercu = e.ui.global::<ApercuUi>();
        apercu.invoke_ouvrir_l_assistant(assistant);
        e.tourner();
        assert_eq!(e.lances(), [attendu.clone(), attendu]);
    }
    e.intact("terminal");
}

/// Ce qui se propose s'allume : barre du haut, pied de l'aperçu, menus.
#[test]
fn les_assistants_s_allument_chez_un_serveur() {
    let e = Essai::nouveau();
    e.dans_app();
    assert_eq!(e.refus_de_l_adresse(), "");
    let pied = || {
        let vue = e.ui.global::<ApercuUi>().get_vue();
        (vue.est_dossier, vue.refus.to_string())
    };
    e.choisir(DOSSIER);
    assert_eq!(pied(), (true, String::new()));
    let trois = [
        ("Ouvrir dans Claude Code", true),
        ("Ouvrir dans Codex", true),
        ("Ouvrir un terminal ici", true),
    ]
    .map(|(libelle, active)| (libelle.to_owned(), active));
    e.geste(|p| p.invoke_menu_ligne(UN, DOSSIER as i32, 300.0, 200.0, false));
    assert_eq!(e.au_menu(), trois);
    e.geste(|p| p.invoke_menu_fond(UN, 300.0, 600.0, false));
    assert_eq!(e.au_menu(), trois);
    // Un fichier n'est pas un dossier où les ouvrir.
    e.geste(|p| p.invoke_menu_ligne(UN, FICHIER as i32, 300.0, 200.0, false));
    assert_eq!(e.au_menu(), []);
}

/// Le réglage décide seul de ceux d'un serveur ; sur ce PC, il faut aussi qu'ils y soient.
#[test]
fn un_assistant_absent_de_ce_pc_se_propose_chez_un_serveur() {
    let e = Essai::nouveau();
    let sans_claude = Assistants::TOUS.avec(Assistant::ClaudeCode, false);
    e.fictif.reglages.sur_ce_pc.set(sans_claude);
    crate::choix::relire();
    e.tourner();
    e.dans_app();
    e.choisir(DOSSIER);
    let assistants = e.ui.global::<AssistantsUi>();
    let montres = |chez_un_serveur| {
        let montres = assistants.invoke_montres(chez_un_serveur);
        (montres.claude_code, montres.codex)
    };
    let adresse = || e.ui.global::<Panneaux>().get_adresse_1().chez_un_serveur;
    assert_eq!(montres(true), (true, true));
    assert!(adresse() && e.ui.global::<ApercuUi>().get_vue().chez_un_serveur);
    f12(&e.ui, false);
    e.tourner();
    let claude = CommandeDeTerminal::Claude(chemin("/srv/app/src"));
    assert_eq!(e.lances(), [chez("alpha", claude)]);

    // Sur ce PC, F12 ouvre Codex, le seul qui y soit.
    assert_eq!(montres(false), (false, true));
    e.geste(|p| p.invoke_saisir(UN));
    let ici = e.banc.chemin("").to_str().unwrap().to_owned();
    e.geste(|p| p.invoke_valider_saisie(UN, ici.into()));
    assert!(!adresse());
    f12(&e.ui, false);
    e.tourner();
    assert!(matches!(e.lances()[..], [Programme::Codex(_)]));
}

#[test]
fn un_telephone_n_a_pas_de_terminal() {
    let telephone = recif_distant::Faux::default().telephone("SERIE-1", "Téléphone d'essai");
    let e = Essai::rouvrant(vec![retenus(vec![lieu(telephone, "/sdcard")])]);
    assert_eq!(e.refus_de_l_adresse(), D_UN_TELEPHONE);
    e.bouton("Se connecter");
    assert_eq!(e.noms(Cote::Premier), ["DCIM"]);
    e.choisir(0);
    let vue = e.ui.global::<ApercuUi>().get_vue();
    assert_eq!(
        (vue.est_dossier, vue.refus.as_str()),
        (true, D_UN_TELEPHONE)
    );
    for action in [Action::Terminal, Action::ClaudeCode, Action::Codex] {
        e.action(action);
        assert_eq!(e.ui.get_etat_avis().texte, format!("{D_UN_TELEPHONE}."));
    }
    e.geste(|p| p.invoke_menu_ligne(UN, 0, 300.0, 200.0, false));
    assert_eq!(e.au_menu(), []);
    assert_eq!(e.lances(), []);
}

/// Un serveur dont le dossier de départ n'est pas encore connu : rien ne dit où ouvrir.
#[test]
fn sans_dossier_connu_les_assistants_attendent() {
    let e = Essai::rouvrant(Vec::new());
    let alpha = e.fictif.lieux.serveur("alpha");
    (e.fictif.lieux).rater(&alpha, Geste::Ouvrir, Panne::Injoignable);
    (e.ui.global::<SectionAilleurs>()).invoke_ouvrir(1, false);
    e.tourner();
    let refus = e.refus_de_l_adresse();
    assert_ne!(refus, "");
    e.action(Action::ClaudeCode);
    assert_eq!(e.ui.get_etat_avis().texte, format!("{refus}."));
    assert_eq!(e.lances(), []);
}

/// Un serveur inconnu : le bouton ouvre la connexion dans un terminal, où OpenSSH montre l'empreinte et pose sa question
/// (R2206) ; puis il relit. Entrée fait comme lui (R2631).
#[test]
fn un_serveur_inconnu_s_accepte_dans_un_terminal() {
    let e = Essai::nouveau();
    let alpha = e.fictif.lieux.serveur("alpha");
    let inconnu = || (e.fictif.lieux).rater(&alpha, Geste::Ouvrir, Panne::HoteInconnu);
    inconnu();
    e.bouton("Se connecter");
    let dit = || e.ui.global::<Panneaux>().get_liste_1().message.to_string();
    assert_eq!(dit(), Panne::HoteInconnu.phrase());

    // Raté : rien n'a pu être répondu, le terminal se propose encore.
    e.fictif.lancements_en_panne.set(true);
    e.bouton("Ouvrir un terminal");
    assert_eq!(e.lances().len(), 1);
    e.fictif.lancements_en_panne.set(false);
    e.bouton("Ouvrir un terminal");
    assert_eq!(e.lances(), [chez("alpha", CommandeDeTerminal::Connexion)]);
    assert_eq!(dit(), Panne::HoteInconnu.phrase());

    // Toujours inconnu : le terminal se propose de nouveau, à Entrée aussi.
    inconnu();
    e.bouton("Réessayer");
    e.texte(&char::from(Key::Return).to_string(), false, false);
    assert_eq!(e.lances().len(), 1);
    e.bouton("Réessayer");
    assert_eq!(e.noms(Cote::Premier), NOMS);
}
