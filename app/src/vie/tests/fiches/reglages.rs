//! La page de réglages, par ses vraies touches et ses vrais rappels : les assistants, Win+E, et l'ouverture des dossiers de
//! Windows.

use recif_core::assistants::{Assistant, Assistants, Permissions};
use recif_lien::pose::Etat;
use recif_ui::{
    ApercuUi, AssistantUi, AssistantsUi, LigneDeReglage, ReglagesUi, SorteDeLigne, ZoneDeReglages,
};
use slint::Model;

use super::*;
use crate::choix::{self, Demande, Geste};
use crate::exterieur::Programme;
use crate::lien;

/// Leurs lignes, par leur clé : les trois premières à « Assistants », les deux suivantes à « Windows ».
const CLAUDE: &str = "claude";
const CODEX: &str = "codex";
const SANS_DEMANDE: &str = "sans-demande";
const WIN_E: &str = "win-e";
pub(super) const DOSSIERS: &str = "dossiers";
/// Le début des clés de « Barre latérale ».
const BARRE: [&str; 7] = [
    "favori.",
    "retire",
    "page.",
    "hote.",
    "titre.favoris",
    "titre.pages",
    "titre.hotes",
];

impl Essai {
    /// Dans l'instance installée, l'interrupteur des dossiers dans cet état.
    pub(super) fn installee(etat: Etat) -> Self {
        let e = Self::neuf();
        e.fictif.lien.set(Some(etat));
        e
    }

    /// Ctrl+virgule, comme au clavier.
    pub(super) fn ouvrir_les_reglages(&self) {
        self.avec(Key::Control, ",");
        assert!(self.boite_ouverte());
    }

    /// Une vraie touche, celle-ci tenue.
    pub(super) fn avec(&self, tenue: Key, touche: impl Into<slint::SharedString>) {
        let tenue = slint::SharedString::from(tenue);
        (self.ui.window()).dispatch_event(WindowEvent::KeyPressed {
            text: tenue.clone(),
        });
        self.presser(touche);
        (self.ui.window()).dispatch_event(WindowEvent::KeyReleased { text: tenue });
        self.tourner();
    }

    pub(super) fn reglage(&self, cle: &str) -> LigneDeReglage {
        let rang = self.montrer_la_ligne(cle);
        let lignes = self.ui.global::<ReglagesUi>().get_lignes();
        lignes.row_data(rang).unwrap()
    }

    pub(super) fn choisir_le_reglage(&self, cle: &str) {
        let rang = self.montrer_la_ligne(cle);
        self.ui.global::<ReglagesUi>().invoke_choisir(rang as i32);
        self.tourner();
    }

    /// Montre la rubrique de cette ligne, et rend son rang.
    pub(super) fn montrer_la_ligne(&self, cle: &str) -> usize {
        let voulue = match cle {
            CLAUDE | CODEX | SANS_DEMANDE => "Assistants",
            WIN_E | DOSSIERS => "Windows",
            "version" | "chercher" | "nouveautes" | "code" | "licences" => "À propos",
            cle if cle.starts_with("disque.") => "Disques",
            cle if BARRE.iter().any(|debut| cle.starts_with(debut)) => "Barre latérale",
            cle if cle.starts_with("touche.") || cle == "raccourcis" => "Raccourcis",
            _ => "Général",
        };
        if self.rubrique() != voulue {
            self.aller_a_la_rubrique(voulue);
        }
        self.rang_de_la_ligne(cle)
            .unwrap_or_else(|| panic!("pas de ligne « {cle} »"))
    }

    pub(super) fn rang_de_la_ligne(&self, cle: &str) -> Option<usize> {
        let lignes = self.ui.global::<ReglagesUi>().get_lignes();
        lignes.iter().position(|ligne| ligne.cle == cle)
    }

    pub(super) fn rubriques(&self) -> Vec<String> {
        let rubriques = self.ui.global::<ReglagesUi>().get_rubriques();
        rubriques.iter().map(|r| r.libelle.into()).collect()
    }

    pub(super) fn rubrique(&self) -> String {
        let montree = self.ui.global::<ReglagesUi>().get_rubrique();
        self.rubriques().swap_remove(montree as usize)
    }

    pub(super) fn aller_a_la_rubrique(&self, voulue: &str) {
        let rang = self.rubriques().iter().position(|r| r == voulue).unwrap();
        self.ui.global::<ReglagesUi>().invoke_aller(rang as i32);
        self.tourner();
        assert_eq!(self.rubrique(), voulue);
    }

    /// La ligne et le geste où est le clavier.
    pub(super) fn sous_le_clavier(&self) -> (i32, i32) {
        let page = self.ui.global::<ReglagesUi>();
        assert!(page.get_au_clavier() && page.get_zone() == ZoneDeReglages::Contenu);
        (page.get_rang(), page.get_geste())
    }

    fn dit_la_page(&self) -> String {
        self.ui.global::<ReglagesUi>().get_message().into()
    }

    /// Les assistants que montre le clic droit d'une fiche, leur touche après eux.
    fn assistants_au_menu(&self) -> Vec<String> {
        self.geste(|p| p.invoke_menu_ligne(UN, DOSSIER, 10.0, 10.0, false));
        let lignes: Vec<_> = self.ui.get_menu_actions().iter().collect();
        self.ui.invoke_fermer_menu_actions();
        self.tourner();
        let des_assistants = lignes.iter().filter(|l| {
            let titre = |a: Assistant| l.libelle == a.titre();
            Assistant::TOUS.into_iter().any(titre)
        });
        des_assistants
            .map(|l| format!("{} {}", l.libelle, l.raccourci))
            .collect()
    }

    /// Ce que lancent F12, puis Maj+F12.
    fn par_f12(&self) -> [Vec<Programme>; 2] {
        self.choisir(&[DOSSIER]);
        self.presser(Key::F12);
        let f12 = self.fictif.lances.take();
        self.avec(Key::Shift, Key::F12);
        [f12, self.fictif.lances.take()]
    }
}

fn boutons(ui: &FenetrePrincipale) -> (bool, bool) {
    let assistants = ui.global::<AssistantsUi>().get_ici();
    (assistants.claude_code, assistants.codex)
}

/// Les quatre combinaisons, page ouverte et deux fenêtres montrées : les boutons, le menu et F12 suivent tout de suite.
#[test]
fn les_quatre_combinaisons_valent_tout_de_suite_dans_toutes_les_fenetres() {
    let e = Essai::installee(Etat::Eteint);
    e.banc.ouvrir(Some("e"));
    e.banc.naitre();
    e.tourner();
    let autre = e.banc.derniere_fenetre();
    let dossier = e.banc.chemin(FICHES[0]);
    let (claude, codex) = (
        vec![Programme::ClaudeCode(dossier.clone())],
        vec![Programme::Codex(dossier)],
    );
    let [titre_c, titre_x] = Assistant::TOUS.map(Assistant::titre);
    let cas = [
        (
            (true, true),
            vec![format!("{titre_c} F12"), format!("{titre_x} Maj+F12")],
            [claude.clone(), codex.clone()],
        ),
        (
            (true, false),
            vec![format!("{titre_c} F12")],
            [claude, vec![]],
        ),
        ((false, false), vec![], [vec![], vec![]]),
        (
            (false, true),
            vec![format!("{titre_x} F12")],
            [codex, vec![]],
        ),
    ];
    for (voulus, menu, touches) in cas {
        e.ouvrir_les_reglages();
        for (rang, voulu) in [(CLAUDE, voulus.0), (CODEX, voulus.1)] {
            if e.reglage(rang).allume != voulu {
                e.choisir_le_reglage(rang);
            }
            assert_eq!(e.reglage(rang).allume, voulu);
        }
        assert_eq!(
            [boutons(&e.ui), boutons(&autre)],
            [voulus; 2],
            "page ouverte"
        );
        let ecrits = e.fictif.reglages.ecrits.get().voulus;
        assert_eq!((ecrits.claude_code, ecrits.codex), voulus);
        e.presser(Key::Escape);
        assert!(!e.boite_ouverte());
        assert_eq!(e.assistants_au_menu(), menu, "{voulus:?}");
        assert_eq!(e.par_f12(), touches, "{voulus:?}");
    }
}

/// D'origine, chacun demande ses permissions ; le choix va au registre, d'où la porte le lit (R3022).
#[test]
fn sans_demande_de_permission_se_choisit() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    for (allume, permissions) in [
        (false, Permissions::Demandees),
        (true, Permissions::SansDemande),
        (false, Permissions::Demandees),
    ] {
        assert_eq!(e.reglage(SANS_DEMANDE).allume, allume);
        assert_eq!(choix::lus().permissions, permissions);
        assert_eq!(e.fictif.reglages.ecrits.get().permissions, permissions);
        e.choisir_le_reglage(SANS_DEMANDE);
    }
}

/// Le bouton de l'aperçu et celui de la barre d'adresse mènent chacun à son assistant.
#[test]
fn chaque_bouton_ouvre_le_sien() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    let dossier = e.banc.chemin(FICHES[0]);
    for (assistant, attendu) in [
        (
            AssistantUi::ClaudeCode,
            Programme::ClaudeCode(dossier.clone()),
        ),
        (AssistantUi::Codex, Programme::Codex(dossier)),
    ] {
        e.ui.invoke_ouvrir_l_assistant(assistant);
        e.tourner();
        assert_eq!(e.fictif.lances.take(), std::slice::from_ref(&attendu));
        e.ui.global::<ApercuUi>()
            .invoke_ouvrir_l_assistant(assistant);
        e.tourner();
        assert_eq!(e.fictif.lances.take(), [attendu]);
    }
}

/// Codex n'est pas sur ce PC : il ne s'y montre nulle part, la page le dit, et le choix vaut pour les serveurs.
#[test]
fn un_assistant_pas_installe_ne_se_montre_pas() {
    let e = Essai::installee(Etat::Eteint);
    let sans_codex = Assistants::TOUS.avec(Assistant::Codex, false);
    e.fictif.reglages.sur_ce_pc.set(sans_codex);
    choix::relire();
    e.tourner();
    assert_eq!(boutons(&e.ui), (true, false));
    assert_eq!(e.assistants_au_menu(), ["Ouvrir dans Claude Code F12"]);
    e.ouvrir_les_reglages();
    let ligne = e.reglage(CODEX);
    assert_eq!(
        ligne.detail,
        "Sur un serveur seulement : pas installé sur ce PC, ou seulement par npm. Une fois installé, rouvre cette page"
    );
    assert!(ligne.allume && !ligne.fige);
    let voulu = || e.fictif.reglages.ecrits.get().voulus.codex;
    e.choisir_le_reglage(CODEX);
    assert!(!voulu() && !e.reglage(CODEX).allume, "le choix se fait");
    assert_eq!(e.reglage(CODEX).detail, "Ne se propose nulle part");
    e.choisir_le_reglage(CODEX);
    assert!(voulu());
    assert_eq!(boutons(&e.ui), (true, false));
    e.presser(Key::Escape);
    // Installé depuis : rouvrir la page suffit.
    e.fictif.reglages.sur_ce_pc.set(Assistants::TOUS);
    e.ouvrir_les_reglages();
    assert!(e.reglage(CODEX).allume);
    assert_eq!(boutons(&e.ui), (true, true));
}

/// Win+E et les dossiers de Windows sont deux réglages : l'un ne fait pas bouger l'autre.
#[test]
fn win_e_et_les_dossiers_se_reglent_a_part() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    let etats = || (e.fictif.reglages.ecrits.get().win_e, e.fictif.lien.get());
    let montres = || (e.reglage(WIN_E).allume, e.reglage(DOSSIERS).allume);
    assert_eq!(etats(), (true, Some(Etat::Eteint)), "au départ");
    assert_eq!(montres(), (true, false));
    e.choisir_le_reglage(WIN_E);
    e.choisir_le_reglage(DOSSIERS);
    assert_eq!(etats(), (false, Some(Etat::Allume)), "l'inverse");
    assert_eq!(montres(), (false, true));
    e.choisir_le_reglage(DOSSIERS);
    assert_eq!(etats(), (false, Some(Etat::Eteint)));
    let gestes = e.fictif.reglages.demandes.take();
    let gestes: Vec<_> = gestes
        .into_iter()
        .filter(|d| *d != Demande::Relire)
        .collect();
    assert_eq!(gestes, [Demande::Faire(Geste::WinE(false))]);
}

#[test]
fn le_clavier_parcourt_la_page_change_et_ferme() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    e.aller_a_la_rubrique("Assistants");
    // Des rubriques aux réglages.
    e.presser(Key::Tab);
    e.presser(Key::DownArrow);
    e.presser(" ");
    assert!(!e.reglage(CODEX).allume && e.reglage(CLAUDE).allume);
    e.presser(Key::UpArrow);
    e.presser(Key::Return);
    assert!(!e.reglage(CLAUDE).allume);
    // Revenu aux rubriques, la suivante se montre aussitôt.
    e.avec(Key::Shift, Key::Backtab);
    e.presser(Key::DownArrow);
    assert_eq!(e.rubrique(), "Windows");
    e.presser(Key::Tab);
    e.presser(" ");
    assert!(!e.reglage(WIN_E).allume && e.reglage(DOSSIERS).allume.eq(&false));
    // Après les réglages, « Fermer ».
    e.presser(Key::Tab);
    e.presser(Key::Return);
    assert!(!e.boite_ouverte());
    // Ctrl+virgule la ferme comme elle l'a ouverte, et le clavier revient à la liste.
    e.ouvrir_les_reglages();
    e.choisir_le_reglage(CLAUDE);
    e.avec(Key::Control, ",");
    assert!(!e.boite_ouverte());
    let projet = Programme::ClaudeCode(e.banc.chemin(FICHES[0]));
    assert_eq!(e.par_f12(), [vec![projet], vec![]]);
}

/// Tenue depuis ce qui a ouvert la page, Entrée ne change rien.
#[test]
fn une_touche_tenue_ne_bascule_qu_une_fois() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    e.aller_a_la_rubrique("Assistants");
    e.presser(Key::Tab);
    e.tenir(Key::Return);
    assert!(!e.reglage(CLAUDE).allume);
}

/// Ni le clavier ni un rang de trop n'en sortent.
#[test]
fn les_rubriques_se_montrent_dans_leur_ordre() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    e.presser(Key::UpArrow);
    e.ui.global::<ReglagesUi>().invoke_aller(7);
    e.tourner();
    assert_eq!(e.rubrique(), "Général");
    let toutes = [
        "Général",
        "Barre latérale",
        "Disques",
        "Raccourcis",
        "Assistants",
        "Windows",
        "À propos",
    ];
    assert_eq!(e.rubriques(), toutes);
}

/// Fermée puis rouverte, dans la même fenêtre ou une autre, la page est où elle était.
#[test]
fn la_rubrique_se_retient() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    assert_eq!(e.rubrique(), "Général", "au départ, la première");
    e.presser(Key::DownArrow);
    e.presser(Key::Escape);
    e.ouvrir_les_reglages();
    assert_eq!(e.rubrique(), "Barre latérale");
    e.presser(Key::Escape);
    let autre = e.banc.derniere_fenetre();
    let page = autre.global::<ReglagesUi>();
    page.invoke_ouvrir();
    e.tourner();
    assert_eq!(page.get_rubrique(), 1);
}

/// Ce que → trouve dans cette ligne : ses gestes, sa liste, et le retour à l'origine.
fn gestes_au_clavier(ligne: &LigneDeReglage) -> i32 {
    let gestes = ligne.gestes.row_count() as i32;
    let remise = i32::from(ligne.change);
    match ligne.sorte {
        SorteDeLigne::Choix => 1,
        SorteDeLigne::Bascule | SorteDeLigne::Touche => 1 + remise,
        SorteDeLigne::Element => gestes + i32::from(ligne.en_liste) + remise,
        SorteDeLigne::Propos | SorteDeLigne::Slint => 0,
        SorteDeLigne::Titre | SorteDeLigne::Chemin | SorteDeLigne::Avis | SorteDeLigne::Info => {
            gestes + remise
        }
    }
}

/// Dans chaque rubrique, ↓ passe par chaque réglage et → par chacun de ses gestes, puis ↑ revient au premier.
#[test]
fn chaque_reglage_se_joint_au_clavier() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    for rubrique in e.rubriques() {
        assert_eq!(e.rubrique(), rubrique);
        let lignes: Vec<_> = (e.ui.global::<ReglagesUi>().get_lignes().iter()).collect();
        let joignables = lignes.iter().enumerate();
        let joignables: Vec<_> = joignables
            .filter(|(_, l)| gestes_au_clavier(l) > 0)
            .collect();
        assert!(!joignables.is_empty());
        e.presser(Key::Tab);
        for (rang, ligne) in &joignables {
            assert_eq!(e.sous_le_clavier(), (*rang as i32, 0), "{rubrique}");
            for geste in 1..gestes_au_clavier(ligne) {
                e.presser(Key::RightArrow);
                assert_eq!(e.sous_le_clavier(), (*rang as i32, geste), "{rubrique}");
            }
            e.presser(Key::DownArrow);
        }
        let [premiere, .., derniere] = joignables.as_slice() else {
            panic!("{rubrique} : une seule ligne");
        };
        assert_eq!(e.sous_le_clavier().0, derniere.0 as i32, "pas au-delà");
        e.presser(Key::Home);
        assert_eq!(e.sous_le_clavier().0, premiere.0 as i32);
        e.presser(Key::End);
        assert_eq!(e.sous_le_clavier().0, derniere.0 as i32);
        for _ in &joignables {
            e.presser(Key::UpArrow);
        }
        assert_eq!(e.sous_le_clavier().0, premiere.0 as i32, "ni avant");
        e.avec(Key::Shift, Key::Backtab);
        e.presser(Key::DownArrow);
    }
}

/// Une liste s'ouvre sur sa valeur, se parcourt, et Échap ne ferme qu'elle.
#[test]
fn une_liste_se_mene_au_clavier() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    let page = e.ui.global::<ReglagesUi>();
    e.presser(Key::Tab);
    e.presser(Key::End);
    let tri = page.get_rang();
    e.presser(" ");
    assert_eq!((page.get_liste(), page.get_curseur()), (tri, 0));
    e.presser(Key::DownArrow);
    assert_eq!((page.get_rang(), page.get_curseur()), (tri, 1));
    e.presser(Key::Escape);
    assert_eq!(page.get_liste(), -1);
    assert!(e.boite_ouverte());
    e.presser(" ");
    e.presser(Key::Return);
    assert_eq!(page.get_liste(), -1, "choisir la ferme");
    e.presser(Key::Escape);
    assert!(!e.boite_ouverte());
}

/// Les quatre réglages de la page d'avant, par leurs vraies touches : chacun change ce qu'il changeait, et rien d'autre.
#[test]
fn les_quatre_lignes_du_plan_10_font_toujours_la_meme_chose() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    let etats = || {
        let ecrits = e.fictif.reglages.ecrits.get();
        let voulus = ecrits.voulus;
        (
            [voulus.claude_code, voulus.codex, ecrits.win_e],
            e.fictif.lien.get(),
        )
    };
    let (allume, eteint) = (Some(Etat::Allume), Some(Etat::Eteint));
    assert_eq!(etats(), ([true; 3], eteint));
    let noms = [CLAUDE, CODEX, WIN_E, DOSSIERS].map(|rang| String::from(e.reglage(rang).libelle));
    assert_eq!(
        noms,
        [
            "Proposer Claude Code",
            "Proposer Codex",
            "Win+E ouvre Récif",
            "Ouvrir les dossiers de Windows dans Récif"
        ]
    );
    e.avec(Key::Shift, Key::Backtab);
    e.avec(Key::Shift, Key::Backtab);
    assert_eq!(e.rubrique(), "Windows");
    e.presser(" ");
    assert_eq!(etats(), ([true, true, false], eteint));
    e.presser(Key::DownArrow);
    e.presser(" ");
    assert_eq!(etats(), ([true, true, false], allume));
    e.avec(Key::Shift, Key::Backtab);
    e.presser(Key::UpArrow);
    e.presser(Key::Tab);
    e.presser(" ");
    assert_eq!(etats(), ([false, true, false], allume));
    e.presser(Key::DownArrow);
    e.presser(" ");
    assert_eq!(etats(), ([false, false, false], allume));
}

#[test]
fn un_refus_de_windows_se_dit_dans_la_page_et_rien_ne_change() {
    let e = Essai::installee(Etat::Eteint);
    e.fictif.reglages.en_panne.set(true);
    e.ouvrir_les_reglages();
    for (rang, fin) in [
        (CODEX, "Codex reste comme avant"),
        (WIN_E, "Win+E reste comme avant"),
    ] {
        e.choisir_le_reglage(rang);
        assert!(e.dit_la_page().ends_with(fin), "{}", e.dit_la_page());
        assert!(e.reglage(rang).allume);
    }
    assert_eq!(boutons(&e.ui), (true, true));
    assert_eq!(
        e.avis(),
        "",
        "la page le dit, pas la barre d'état derrière elle"
    );
    // Rouverte, elle a oublié.
    e.presser(Key::Escape);
    e.ouvrir_les_reglages();
    assert_eq!(e.dit_la_page(), "");
}

/// Un refus dit de quoi il parle : il se lit dans toutes les rubriques, jusqu'au geste suivant.
#[test]
fn un_refus_de_windows_suit_dans_une_autre_rubrique() {
    let e = Essai::installee(Etat::Eteint);
    e.ouvrir_les_reglages();
    e.fictif.reglages.en_panne.set(true);
    // Il clique, et la réponse vient après qu'il a changé de rubrique.
    let rang = e.montrer_la_ligne(WIN_E) as i32;
    let page = e.ui.global::<ReglagesUi>();
    page.invoke_choisir(rang);
    page.invoke_aller(0);
    e.tourner();
    assert_eq!(e.rubrique(), "Général");
    let refus = "Windows a refusé ce changement : Win+E reste comme avant";
    assert_eq!(e.dit_la_page(), refus);
    e.aller_a_la_rubrique("Windows");
    assert_eq!(e.dit_la_page(), refus);
    e.choisir_le_reglage("caches");
    assert_eq!(e.dit_la_page(), "", "un autre geste");
}

/// Windows ne dit pas où en sont ces choix : cela ne regarde que les rubriques qui les montrent.
#[test]
fn une_relecture_ratee_ne_se_dit_que_chez_elle() {
    let e = Essai::installee(Etat::Eteint);
    e.fictif.reglages.muet.set(true);
    e.ouvrir_les_reglages();
    e.aller_a_la_rubrique("Windows");
    assert!(e.dit_la_page().starts_with("Windows ne dit pas"));
    e.aller_a_la_rubrique("Général");
    assert_eq!(e.dit_la_page(), "");
}

/// Une instance d'essai ne règle que ses assistants, et rien de Windows.
#[test]
fn une_instance_d_essai_ne_touche_pas_a_windows() {
    let e = Essai::neuf();
    e.ouvrir_les_reglages();
    e.choisir_le_reglage(WIN_E);
    e.choisir_le_reglage(DOSSIERS);
    assert!(e.reglage(WIN_E).fige && e.reglage(DOSSIERS).fige);
    assert!(e.fictif.reglages.ecrits.get().win_e);
    assert_eq!(e.fictif.lien.get(), None);
}

/// Une ligne à la fois : l'interrupteur des dossiers dit chacun de ses états.
#[test]
fn les_dossiers_en_partie_ou_en_panne_se_disent_et_se_reparent() {
    let e = Essai::installee(Etat::EnPartie);
    e.ouvrir_les_reglages();
    let ligne = e.reglage(DOSSIERS);
    assert_eq!(ligne.etat, "En partie");
    assert!(!ligne.allume && ligne.detail.contains("Un autre logiciel"));
    e.choisir_le_reglage(DOSSIERS);
    assert_eq!(e.fictif.lien.get(), Some(Etat::Allume));
    e.fictif.lien.set(Some(Etat::SansPorte));
    lien::relire();
    e.tourner();
    let ligne = e.reglage(DOSSIERS);
    assert_eq!(ligne.etat, "En panne");
    assert!(ligne.allume && ligne.detail.contains("un clic les rend à l'Explorateur"));
    e.choisir_le_reglage(DOSSIERS);
    assert_eq!(e.fictif.lien.get(), Some(Etat::Eteint));
}
