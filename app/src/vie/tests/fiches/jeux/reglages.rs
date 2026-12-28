//! Ajouter un jeu à la main, et choisir son programme, ses sauvegardes ou son image : les boîtes du fictif, qui ne
//! s'ouvrent pas.

use recif_core::magasins::Cible;
use recif_core::pages::{Couleur, Picto};
use recif_sys::coquille::{AChoisir, Boite};

use super::*;
use crate::exterieur::Programme;

const AJOUTE: &str = r"b\autre";

impl Essai {
    /// Ce qui se choisira dans les prochaines boîtes.
    fn choisira(&self, choix: &[&str]) {
        let choix = choix.iter().map(|nom| self.banc.chemin(nom));
        self.fictif.boites.choix.replace(choix.collect());
    }

    /// Les boîtes demandées depuis la dernière fois : ce qu'elles choisissent, et où elles s'ouvrent.
    fn boites(&self) -> Vec<(AChoisir, Option<PathBuf>)> {
        let boites = self.fictif.boites.demandees.take().into_iter();
        boites
            .map(|Boite { quoi, depart, .. }| (quoi, depart))
            .collect()
    }

    fn reglages(&self, nom: &str) -> recif_core::pages::ReglagesDeJeu {
        let jeux = crate::jeux::avec(|releve| pages::avec(|p| p.jeux(releve))).unwrap();
        jeux.into_iter().find(|j| j.nom == nom).unwrap().reglages
    }
}

#[test]
fn la_page_renommee_garde_les_jeux_trouves_et_accueille_les_ajouts() {
    let e = Essai::aux_jeux(&["1"], &[]);
    pages::changer(|p| {
        assert!(p.modifier(&IdPage::jeux(), "Arcade", Picto::Livre, Couleur::Anis));
    })
    .unwrap();
    e.installer(&["1", "2"]);
    e.touche(Key::F5);
    e.choisira(&[AJOUTE, r"b\autre\jeu.exe"]);
    e.action(Action::AjouterUnJeu);
    assert_eq!(e.montres(), ["autre", "Phare 1", "Phare 2"]);
    assert_eq!(e.avis(), "1 élément ajouté à la page « Arcade ».");
}

#[test]
fn la_page_supprimee_pendant_le_choix_du_dossier_ne_demande_plus_de_programme() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.choisira(&[AJOUTE]);
    e.ui.invoke_choisir_action(ActionUi::AjouterUnJeu);
    pages::changer(|p| p.supprimer(&IdPage::jeux()))
        .unwrap()
        .unwrap();
    e.tourner();
    assert_eq!(e.boites(), [(AChoisir::Dossier, None)]);
    assert!(!e.sur_la_page());
    assert!(e.dossier_du_jeu("1").is_dir());
}

#[test]
fn un_releve_tardif_ne_remplit_pas_une_nouvelle_page_du_meme_nom() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.installer(&["1", "2"]);
    e.fictif.jeux.retenir.set(true);
    e.touche(Key::F5);
    assert!(crate::jeux::cherche());
    pages::changer(|p| {
        p.supprimer(&IdPage::jeux()).unwrap();
        p.creer("Jeux", Picto::Jeux, Couleur::Jeux).unwrap();
    })
    .unwrap();
    e.tourner();
    assert!(!e.sur_la_page());
    e.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
    e.fictif.jeux.finir(true);
    e.tourner();
    assert!(!crate::jeux::cherche());
    assert!(e.sur_la_page());
    assert!(e.montres().is_empty());
}

#[test]
fn ajouter_un_jeu_demande_son_dossier_puis_son_programme() {
    let e = Essai::aux_jeux(&["1"], &[]);
    let dossier = e.banc.chemin(AJOUTE);
    e.choisira(&[AJOUTE, r"b\autre\jeu.exe"]);
    e.action(Action::AjouterUnJeu);
    let boites = [
        (AChoisir::Dossier, None),
        (AChoisir::Programme, Some(dossier.clone())),
    ];
    assert_eq!(e.boites(), boites);
    assert_eq!(e.montres(), ["autre", "Phare 1"]);
    assert_eq!(e.avis(), "1 élément ajouté à la page « Jeux ».");
    e.choisir(&[0]);
    e.action(Action::LancerLeJeu);
    let lances = e.fictif.lances.take();
    let [Programme::Jeu(jeu)] = &lances[..] else {
        panic!("{lances:?}");
    };
    // Son dossier de travail est celui de son programme.
    let cible = Cible::Programme {
        programme: dossier.join("jeu.exe"),
        arguments: Vec::new(),
        dossier: dossier.clone(),
    };
    assert_eq!((&jeu.dossier, jeu.jeu.cible()), (&dossier, cible));
    e.texte("z", true, false);
    assert_eq!(e.montres(), ["Phare 1"]);
    assert!(e.demandes().is_empty());
}

#[test]
fn une_boite_fermee_sans_choix_n_ajoute_rien() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.action(Action::AjouterUnJeu);
    assert_eq!(e.boites().len(), 1);
    e.choisira(&[AJOUTE]);
    e.action(Action::AjouterUnJeu);
    assert_eq!(e.boites().len(), 2);
    assert_eq!(e.montres(), ["Phare 1"]);
    e.choisira(&[AJOUTE, r"b\note.txt"]);
    e.action(Action::AjouterUnJeu);
    assert_eq!(e.avis(), "« note.txt » n'est pas un programme (.exe).");
    assert_eq!(e.montres(), ["Phare 1"]);
    e.fictif.lancements_en_panne.set(true);
    e.action(Action::AjouterUnJeu);
    assert_eq!(e.avis(), "La boîte ne s'est pas ouverte (panne simulée).");
}

/// Le dossier d'un jeu que Récif connaît : son magasin le lance, aucun programme à choisir.
#[test]
fn ajouter_un_jeu_trouve_le_remontre() {
    let e = Essai::aux_jeux(&["1", "2"], &[]);
    e.choisir(&[0]);
    e.touche(Key::Delete);
    e.choisira(&[r"f\jeu 1"]);
    e.action(Action::AjouterUnJeu);
    assert_eq!(e.boites(), [(AChoisir::Dossier, None)]);
    assert_eq!(e.montres(), ["Phare 1", "Phare 2"]);
}

#[test]
fn les_sauvegardes_choisies_s_ouvrent() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.clic_droit(0);
    assert_eq!(e.au_menu(ActionUi::OuvrirLesSauvegardes), None);
    assert_eq!(
        e.au_menu(ActionUi::ChoisirLeProgramme),
        None,
        "Steam le lance"
    );
    e.choisira(&["f"]);
    e.action(Action::ChoisirLesSauvegardes);
    assert_eq!(e.boites(), [(AChoisir::Dossier, None)]);
    let sauvegardes = e.banc.chemin("f");
    assert_eq!(e.reglages("Phare 1").sauvegardes, Some(sauvegardes.clone()));
    let avis = "Dossier des sauvegardes choisi pour « Phare 1 ».";
    assert_eq!(e.avis(), avis);
    e.clic_droit(0);
    let ouvrir = e.au_menu(ActionUi::OuvrirLesSauvegardes);
    assert_eq!(ouvrir, Some(("Ouvrir les sauvegardes".to_owned(), true)));
    // Le choisir de nouveau part de lui.
    e.action(Action::ChoisirLesSauvegardes);
    assert_eq!(e.boites(), [(AChoisir::Dossier, Some(sauvegardes.clone()))]);
    e.action(Action::OuvrirLesSauvegardes);
    assert!(!e.sur_la_page());
    let montre = crate::liaison::essais::dossier_montre(e.numero).unwrap();
    // Le même dossier : Windows abrège parfois le nom du dossier temporaire.
    let [montre, attendu] = [montre, sauvegardes].map(|d| fs::canonicalize(d).unwrap());
    assert_eq!(montre, attendu);
}

/// Le disque des sauvegardes répond tard : l'onglet qui se montre à ce moment n'est plus celui du clic.
#[test]
fn des_sauvegardes_lentes_n_emmenent_pas_un_autre_onglet() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.choisir(&[0]);
    e.choisira(&["f"]);
    e.action(Action::ChoisirLesSauvegardes);
    let montre = || crate::liaison::essais::dossier_montre(e.numero);
    e.fictif.retenir_les_relectures.set(true);
    e.action(Action::OuvrirLesSauvegardes);
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    let autre = montre();
    assert!(autre.is_some());
    e.fictif.retenir_les_relectures.set(false);
    e.fictif.finir_les_relectures(true);
    e.tourner();
    assert_eq!(montre(), autre);
    // L'onglet du clic n'a pas bougé non plus.
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    assert!(e.sur_la_page());
}

#[test]
fn des_sauvegardes_sur_un_disque_muet_le_disent() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.choisir(&[0]);
    e.choisira(&["f"]);
    e.action(Action::ChoisirLesSauvegardes);
    e.fictif.retenir_les_relectures.set(true);
    e.action(Action::OuvrirLesSauvegardes);
    e.fictif.retenir_les_relectures.set(false);
    e.fictif.finir_les_relectures(false);
    e.tourner();
    assert!(e.sur_la_page());
    let avis = "Le disque de « f » n'a pas encore répondu : réessayez dans un instant.";
    assert_eq!(e.avis(), avis);
}

/// L'onglet ne part pas vers un dossier mort.
#[test]
fn des_sauvegardes_parties_le_disent() {
    let e = Essai::aux_jeux(&["1"], &[]);
    let dossier = e.banc.chemin("sauvegardes");
    fs::create_dir(&dossier).unwrap();
    e.choisir(&[0]);
    e.choisira(&["sauvegardes"]);
    e.action(Action::ChoisirLesSauvegardes);
    fs::remove_dir(&dossier).unwrap();
    e.action(Action::OuvrirLesSauvegardes);
    assert!(e.sur_la_page());
    assert_eq!(e.avis(), "Le dossier « sauvegardes » n'existe plus.");
}

#[test]
fn l_image_et_le_programme_se_choisissent_et_s_annulent() {
    let e = Essai::aux_jeux(&["1"], &[AJOUTE]);
    e.clic_droit(0);
    let lancer = e.au_menu(ActionUi::LancerLeJeu);
    assert_eq!(lancer, Some(("Lancer".to_owned(), false)));
    e.choisira(&[r"b\image.png"]);
    e.action(Action::ChoisirUneImage);
    assert_eq!(e.boites(), [(AChoisir::Image, None)]);
    assert_eq!(
        e.reglages("autre").image,
        Some(e.banc.chemin(r"b\image.png"))
    );
    e.choisira(&[r"b\autre\jeu.exe"]);
    e.action(Action::ChoisirLeProgramme);
    let depart = Some(e.banc.chemin(AJOUTE));
    assert_eq!(e.boites(), [(AChoisir::Programme, depart)]);
    assert!(e.reglages("autre").programme.is_some());
    e.clic_droit(0);
    let lancer = e.au_menu(ActionUi::LancerLeJeu);
    assert_eq!(lancer, Some(("Lancer".to_owned(), true)));
    e.texte("z", true, false);
    e.texte("z", true, false);
    assert_eq!(e.reglages("autre"), Default::default());
}
