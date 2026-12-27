//! Vider la corbeille, et ce que les avis d'avant promettaient.

use std::sync::Arc;

use recif_core::annulation::{ALaCorbeille, Faite};
use recif_sys::operations::Bilan;
use recif_ui::GenreMenuUi;

use super::*;
use crate::actions::Montre;
use crate::actions::chantier::{ARenommer, Origine, agir_au_chantier};
use crate::journal::essai::lignes_avec;

fn deux_disques() -> (Essai, [PathBuf; 3]) {
    let mut jetes = None;
    let e = Essai::avec(|e| {
        fs::write(e.chemin(r"c\seul.txt"), "seul").unwrap();
        jetes = Some([
            e.jeter(0, r"x\un.txt", "un"),
            e.jeter(0, r"x\deux.txt", "deux"),
            e.jeter(1, r"y\trois.txt", "trois"),
        ]);
    });
    (e, jetes.unwrap())
}

impl Essai {
    fn demander_a_vider(&self) {
        self.action(Action::ViderLaCorbeille);
        self.attendre(|e| e.boite().get_ouverte());
    }

    fn vidages(&self) -> usize {
        self.fictif.fausse_corbeille.vidages().len()
    }
}

#[test]
fn vider_demande_toujours() {
    let (e, _) = deux_disques();
    let avant = e.bac();
    // Entrée : « Annuler » est d'office.
    for touche in [Key::Return, Key::Escape] {
        e.demander_a_vider();
        assert_eq!(e.boite().get_bouton(), "Vider");
        assert!(e.boite().get_message().starts_with("3 éléments"));
        e.banc.laisser_lire(&e.ui);
        e.presser(touche);
        assert!(!e.boite().get_ouverte());
        assert_eq!((e.bac(), e.vidages()), (avant.clone(), 0));
    }
    e.demander_a_vider();
    e.confirmer();
    assert_eq!((e.bac(), e.vidages()), (Vec::new(), 2));
    assert!(
        e.avis().starts_with("Corbeille vidée : 3 éléments"),
        "{}",
        e.avis()
    );
}

/// Le temps du compte, la vue en grand ou un menu s'est ouvert : il se ferme, et la question a le clavier.
#[test]
fn la_question_ferme_ce_qui_s_est_ouvert_pendant_le_compte() {
    let (e, [un, ..]) = deux_disques();
    let (rang, avant) = (e.rang(&un), e.bac());
    let ouvrir: [&dyn Fn(Panneaux); 2] = [&|p| p.invoke_ouvrir_ligne(UN, rang), &|p| {
        p.invoke_menu_ligne(UN, rang, 300.0, 200.0, false)
    }];
    for ouvrir in ouvrir {
        e.ui.invoke_choisir_action(vers_ui(Action::ViderLaCorbeille));
        ouvrir(e.ui.global::<Panneaux>());
        assert!(!e.boite().get_ouverte());
        assert!(e.en_grand() || e.ui.get_menu_genre() == GenreMenuUi::Actions);
        e.attendre(|e| e.boite().get_ouverte());
        assert!(!e.en_grand());
        assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
        // Entrée : « Annuler » est d'office.
        e.banc.laisser_lire(&e.ui);
        e.presser(Key::Return);
        assert!(!e.boite().get_ouverte());
        assert_eq!((e.bac(), e.vidages()), (avant.clone(), 0));
    }
}

/// Au clavier : Tab va au bouton, puis aux choix.
#[test]
fn un_seul_disque_se_vide() {
    let (e, [un, deux, trois]) = deux_disques();
    e.demander_a_vider();
    // « Vider », « Tous les disques », « C: », « D: ».
    for _ in 0..4 {
        e.presser(Key::Tab);
    }
    e.banc.laisser_lire(&e.ui);
    e.presser(Key::Return);
    assert!(e.boite().get_ouverte());
    assert_eq!(e.boite().get_choisi(), 2);
    assert!(e.boite().get_message().starts_with("1 élément "));
    e.confirmer();
    assert!(est_parti(&trois) && est_la(&un) && est_la(&deux));
}

/// La corbeille d'un disque a changé pendant que la question était posée : le compte lu n'est plus le bon.
#[test]
fn ce_qui_arrive_pendant_la_question_n_est_pas_efface() {
    let (e, [un, deux, trois]) = deux_disques();
    e.demander_a_vider();
    let neuf = e.jeter(0, r"x\neuf.txt", "neuf");
    e.confirmer();
    assert!(est_la(&neuf) && est_la(&un) && est_la(&deux) && est_parti(&trois));
    assert_eq!(
        e.avis(),
        "D: vidé ; C: a changé depuis la question : rien n'y a été effacé."
    );
}

/// Un fichier se jette sur D: pendant que C: se vide : il n'a pas été confirmé, et D: est laissé.
#[test]
fn ce_qui_arrive_pendant_le_vidage_n_est_pas_efface() {
    let (e, [un, deux, trois]) = deux_disques();
    let fiche = Fiche {
        origine: e.chemin(r"y\tard.txt"),
        supprime_ms: 1_800_000_000_000,
        taille: 7,
    };
    (e.fictif.fausse_corbeille).recevoir_pendant_le_vidage(&e.racines[1], fiche);
    e.demander_a_vider();
    e.confirmer();
    assert!(est_parti(&un) && est_parti(&deux) && est_la(&trois));
    assert_eq!(e.bac().len(), 4);
    assert_eq!(
        e.avis(),
        "C: vidé ; D: a changé depuis la question : rien n'y a été effacé."
    );
}

/// D: ne répond plus : la question se pose pour les autres, et le dit.
#[test]
fn un_disque_muet_ne_retient_pas_la_question() {
    let (e, [un, deux, trois]) = deux_disques();
    let fausse = Arc::clone(&e.fictif.fausse_corbeille);
    fausse.se_taire(Path::new(r"D:\"));
    e.demander_a_vider();
    let message = e.boite().get_message();
    assert!(message.starts_with("2 éléments"), "{message}");
    assert!(message.contains("D: n'a pas répondu"), "{message}");
    e.confirmer();
    assert!(est_parti(&un) && est_parti(&deux) && est_la(&trois));
    fausse.repondre(Path::new(r"D:\"));
}

/// D: ne se lit pas : sa corbeille n'est pas vide pour autant, et l'erreur est notée.
#[test]
fn un_disque_qui_ne_se_lit_pas_n_a_pas_repondu() {
    let (e, [un, deux, trois]) = deux_disques();
    let fausse = Arc::clone(&e.fictif.fausse_corbeille);
    fausse.debrancher(Path::new(r"D:\"));
    e.demander_a_vider();
    let message = e.boite().get_message();
    assert!(message.starts_with("2 éléments"), "{message}");
    assert!(message.contains("D: n'a pas répondu"), "{message}");
    e.confirmer();
    assert!(est_parti(&un) && est_parti(&deux) && est_la(&trois));
    // Il ne reste que lui : rien ne dit qu'elle est vide.
    e.action(Action::ViderLaCorbeille);
    e.attendre(|e| e.avis().contains("n'a pas répondu"));
    assert!(!e.boite().get_ouverte());
    assert!(!lignes_avec("Une corbeille ne dit pas si elle existe").is_empty());
}

/// Un disque ne se vide qu'à moitié : l'avis dit ce qui est fait, et ce qui reste.
#[test]
fn un_disque_qui_refuse_de_se_vider_dit_ce_qu_il_garde() {
    let (e, [.., trois]) = deux_disques();
    (e.fictif.fausse_corbeille).refuser_de_se_vider(Path::new(r"C:\"));
    e.demander_a_vider();
    e.confirmer();
    assert!(est_parti(&trois));
    assert_eq!(e.bac().len(), 2);
    let avis = e.avis();
    assert!(avis.starts_with("D: vidé ; C: garde 1 élément ("), "{avis}");
}

/// Tant qu'une opération de Récif touche la corbeille, elle ne se vide pas.
#[test]
fn une_operation_en_cours_refuse_le_vidage() {
    let (e, [un, ..]) = deux_disques();
    e.fictif.operations.replace(Operations::Simulees);
    e.fictif.retenir.set(true);
    e.ui.global::<Panneaux>()
        .invoke_cliquer_ligne(UN, e.rang(&un), false, false);
    e.ui.invoke_choisir_action(vers_ui(Action::Restaurer));
    tourner(&e.boucle, e.numero);
    e.ui.invoke_choisir_action(vers_ui(Action::ViderLaCorbeille));
    tourner(&e.boucle, e.numero);
    assert!(!e.boite().get_ouverte());
    assert!(
        e.avis().starts_with("Une opération touche la corbeille"),
        "{}",
        e.avis()
    );
    e.fictif.finir();
    e.tourner();
    assert_eq!(e.vidages(), 0);
}

/// Une suppression d'un vrai fichier, dont la corbeille de Windows ne voit rien : elle dit avoir mis à la
/// fausse l'élément `jete`.
fn supprimer(e: &Essai, jete: &Path) {
    let origine = e.chemin(r"c\seul.txt");
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.choisir_en_face(&origine);
    let elements = vec![ALaCorbeille {
        origine,
        dans_la_corbeille: jete.to_path_buf(),
    }];
    e.fictif.bilans.borrow_mut().push_back(Bilan {
        faite: Some(Faite::Corbeille { elements }),
        ..Bilan::default()
    });
    let reelles = e.fictif.operations.replace(Operations::Simulees);
    e.action(Action::Supprimer);
    e.fictif.operations.replace(reelles);
}

impl Essai {
    fn choisir_en_face(&self, chemin: &Path) {
        let rang = self.rang(chemin);
        self.geste(|p| p.invoke_cliquer_ligne(CoteUi::Second, rang, false, false));
    }

    /// Renomme `de` comme le ferait une autre fenêtre, sans avis.
    fn renommer_d_ailleurs(&self, de: &str, nom: &str) {
        let a_renommer = ARenommer {
            origine: Origine::de(99, Montre::Dossier),
            chemin: self.chemin(de),
            nom: nom.into(),
            resultat: false,
        };
        agir_au_chantier(move |c| c.renommer_l_element(a_renommer));
        self.tourner();
    }
}

const PROMET: &str = "Ctrl+Z";

/// L'avis promettait Ctrl+Z ; un geste d'une autre fenêtre passe devant : il ne le promet plus, et le reste.
#[test]
fn un_avis_change_quand_une_autre_fenetre_agit() {
    let (e, [un, ..]) = deux_disques();
    supprimer(&e, &un);
    let avant = e.avis();
    assert!(avant.contains(PROMET), "{avant}");
    fs::write(e.chemin(r"d\autre.txt"), "autre").unwrap();
    e.renommer_d_ailleurs(r"d\autre.txt", "nouveau.txt");
    assert!(e.chemin(r"d\nouveau.txt").exists());
    let apres = e.avis();
    assert!(!apres.is_empty() && !apres.contains(PROMET), "{apres}");
    let commun = avant.split(" Ctrl+Z").next().unwrap();
    assert!(
        apres.starts_with(commun.trim_end_matches('.')),
        "{avant} / {apres}"
    );
}

/// Après un vidage, le Ctrl+Z d'une suppression passée se dit impossible, et ne rend rien.
#[test]
fn apres_un_vidage_ctrl_z_se_dit_impossible() {
    let (e, [un, ..]) = deux_disques();
    supprimer(&e, &un);
    e.geste(|p| p.invoke_prendre(UN));
    e.demander_a_vider();
    e.confirmer();
    assert_eq!(e.bac(), Vec::<PathBuf>::new());
    e.texte("z", true, false);
    assert!(
        e.avis().contains("n'est plus dans la corbeille"),
        "{}",
        e.avis()
    );
}
