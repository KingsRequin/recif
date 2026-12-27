//! Masquer, remontrer, nommer, ranger, trier et ajouter : ce que les gestes d'une page font aux jeux.

use slint::Model;

use super::*;
use crate::liaison::essais::place_de;

/// Le menu ouvert au clavier s'aligne sur la jaquette, au milieu d'une carte plus large qu'elle.
#[test]
fn le_menu_au_clavier_part_de_la_jaquette() {
    let e = Essai::aux_jeux(&["1", "2"], &[]);
    e.choisir(&[1]);
    e.touche(Key::Menu);
    let carte = place_de(e.numero, Cote::Premier, 1);
    let jaquette = carte.x + (carte.largeur - 168.0) / 2.0;
    assert!(carte.largeur > 190.0, "{}", carte.largeur);
    let menu = e.ui.get_menu_actions_place().x;
    assert!((menu - jaquette).abs() <= 1.0, "{menu} pour {jaquette}");
}

const AJOUTE: &str = r"b\autre";

fn oui(libelle: &str) -> Option<(String, bool)> {
    Some((libelle.to_owned(), true))
}

/// Le bouton de la barre du bas qui répond à Suppr : son libellé, et s'il promet de masquer.
fn bouton(e: &Essai) -> (String, bool, bool) {
    let barre = e.ui.get_actions_barre();
    let bouton = barre.iter().find(|l| l.action == ActionUi::Supprimer);
    let bouton = bouton.unwrap();
    (bouton.libelle.into(), bouton.masque, bouton.danger)
}

#[test]
fn suppr_masque_un_jeu_trouve_et_ctrl_z_le_rend() {
    let e = Essai::aux_jeux(&["1", "2", "3"], &[]);
    assert_eq!(e.montres(), ["Phare 1", "Phare 2", "Phare 3"]);
    let masquer = ("Masquer ce jeu".to_owned(), true, false);
    assert_eq!(bouton(&e), masquer, "rien n'est choisi");
    e.choisir(&[1]);
    assert_eq!(bouton(&e), masquer);
    e.clic_droit(1);
    assert_eq!(e.au_menu(ActionUi::Supprimer), oui("Masquer ce jeu"));
    for maj in [false, true] {
        e.texte(&char::from(Key::Delete).to_string(), false, maj);
        assert_eq!(e.montres(), ["Phare 1", "Phare 3"], "maj : {maj}");
        assert_eq!(e.avis(), "1 jeu masqué.");
        assert!(!e.boite_ouverte());
        // Un relevé de plus ne le rend pas.
        e.touche(Key::F5);
        assert_eq!(e.montres(), ["Phare 1", "Phare 3"]);
        e.texte("z", true, false);
        assert_eq!(e.montres(), ["Phare 1", "Phare 2", "Phare 3"]);
        e.choisir(&[1]);
    }
    assert!(e.jeux().is_empty(), "rien n'en reste dans pages.json");
    assert!(e.demandes().is_empty() && e.fictif.lances.borrow().is_empty());
    assert!(e.dossier_du_jeu("2").is_dir());
}

#[test]
fn suppr_retire_un_jeu_ajoute_et_dit_les_deux() {
    let e = Essai::aux_jeux(&["1", "2"], &[AJOUTE]);
    assert_eq!(e.montres(), ["autre", "Phare 1", "Phare 2"]);
    e.choisir(&[0]);
    assert_eq!(bouton(&e), ("Retirer de la page".to_owned(), false, false));
    e.touche(Key::Delete);
    assert_eq!(e.avis(), "1 élément retiré de la page.");
    e.texte("z", true, false);
    e.choisir(&[0, 1, 2]);
    assert_eq!(bouton(&e).0, "Masquer ces jeux");
    e.touche(Key::Delete);
    assert_eq!(e.montres(), [] as [&str; 0]);
    assert_eq!(e.avis(), "2 jeux masqués, 1 élément retiré de la page.");
    e.texte("z", true, false);
    assert_eq!(e.montres(), ["autre", "Phare 1", "Phare 2"]);
}

#[test]
fn les_jeux_masques_se_montrent_et_un_seul_se_rend() {
    let e = Essai::aux_jeux(&["1", "2", "3"], &[]);
    let fond = |e: &Essai| {
        e.geste(|p| p.invoke_menu_fond(UN, 10.0, 10.0, false));
        e.au_menu(ActionUi::MontrerLesMasques)
    };
    let eteinte = Some(("Montrer les jeux masqués".to_owned(), false));
    assert_eq!(fond(&e), eteinte, "aucun ne l'est");
    e.choisir(&[0, 1]);
    e.touche(Key::Delete);
    assert_eq!(fond(&e), oui("Montrer les jeux masqués"));
    e.action(Action::MontrerLesMasques);
    assert_eq!(e.montres(), ["Phare 1", "Phare 2", "Phare 3"]);
    assert_eq!(fond(&e), oui("Cacher les jeux masqués"));

    // Déjà masqué, il ne se masque plus ; il se rend.
    e.clic_droit(0);
    let masquer = e.au_menu(ActionUi::Supprimer);
    assert_eq!(masquer, None, "sa place est prise");
    assert_eq!(
        e.au_menu(ActionUi::Remontrer),
        oui("Montrer de nouveau ce jeu")
    );
    e.touche(Key::Delete);
    assert_eq!(e.avis(), "Déjà masqué.");
    e.action(Action::Remontrer);
    assert_eq!(e.avis(), "1 jeu de nouveau montré.");
    e.action(Action::MontrerLesMasques);
    assert_eq!(e.montres(), ["Phare 1", "Phare 3"]);
    e.texte("z", true, false);
    assert_eq!(e.montres(), ["Phare 3"]);
}

#[test]
fn f2_nomme_un_jeu_et_un_nom_vide_rend_celui_du_magasin() {
    let e = Essai::aux_jeux(&["1", "2"], &[]);
    e.choisir(&[0]);
    e.touche(Key::F2);
    assert_eq!(e.ui.get_texte_edite(), "Phare 1");
    e.geste(|p| p.invoke_valider_nom(UN, "Zénith".into()));
    assert_eq!(e.montres(), ["Phare 2", "Zénith"]);
    assert_eq!(chemins_choisis(e.numero), [e.dossier_du_jeu("1")]);
    e.touche(Key::F2);
    e.geste(|p| p.invoke_valider_nom(UN, "".into()));
    assert_eq!(e.montres(), ["Phare 1", "Phare 2"]);
    e.texte("z", true, false);
    assert_eq!(e.montres(), ["Phare 2", "Zénith"]);
}

#[test]
fn glisser_un_jeu_passe_a_l_ordre_choisi() {
    let e = Essai::aux_jeux(&["1", "2", "3"], &[AJOUTE]);
    let ici = |rang| centre_de(e.numero, Cote::Premier, rang);
    let par_nom = ["autre", "Phare 1", "Phare 2", "Phare 3"];
    assert_eq!(e.montres(), par_nom);
    e.glisser(3, ici(1), Touches::default());
    assert_eq!(e.montres(), ["autre", "Phare 3", "Phare 1", "Phare 2"]);
    // Vers l'avant, elle prend la place de celle qu'elle vise.
    e.glisser(0, ici(2), Touches::default());
    assert_eq!(e.montres(), ["Phare 3", "Phare 1", "autre", "Phare 2"]);
    e.glisser(0, vide_de(e.numero, Cote::Premier), Touches::default());
    assert_eq!(e.montres(), ["Phare 1", "autre", "Phare 2", "Phare 3"]);
    for _ in 0..3 {
        e.texte("z", true, false);
    }
    assert_eq!(e.montres(), par_nom);
    assert!(e.demandes().is_empty());
}

#[test]
fn alt_maj_et_une_fleche_rangent_un_jeu() {
    let e = Essai::aux_jeux(&["1", "2", "3"], &[]);
    e.choisir(&[0]);
    e.ranger(Key::RightArrow, 2);
    assert_eq!(e.montres(), ["Phare 2", "Phare 3", "Phare 1"]);
    assert_eq!(chemins_choisis(e.numero), [e.dossier_du_jeu("1")]);
    e.texte("z", true, false);
    assert_eq!(e.montres(), ["Phare 1", "Phare 2", "Phare 3"]);
}

#[test]
fn le_tri_par_nom_garde_l_ordre_choisi_pour_y_revenir() {
    let e = Essai::aux_jeux(&["1", "2", "3"], &[]);
    let fond = |e: &Essai| {
        e.geste(|p| p.invoke_menu_fond(UN, 10.0, 10.0, false));
        let ligne = e.au_menu(ActionUi::TrierLesJeux);
        // Le menu ouvert garde les touches.
        e.presser(Key::Escape);
        ligne
    };
    assert_eq!(fond(&e), oui("Trier par ordre choisi"));
    e.choisir(&[2]);
    e.ranger(Key::LeftArrow, 1);
    let choisi = ["Phare 1", "Phare 3", "Phare 2"];
    assert_eq!(e.montres(), choisi);
    assert_eq!(fond(&e), oui("Trier par nom"));
    e.action(Action::TrierLesJeux);
    assert_eq!(e.montres(), ["Phare 1", "Phare 2", "Phare 3"]);
    e.action(Action::TrierLesJeux);
    assert_eq!(e.montres(), choisi);
}

/// Une page du menu « Ajouter à une page » fait aux jeux ce que fait la page Jeux.
#[test]
fn cocher_et_decocher_la_page_jeux_rend_et_masque() {
    let e = Essai::aux_jeux(&["1", "2"], &[]);
    e.clic_droit(0);
    e.cocher(PAGE_JEUX);
    assert_eq!(e.montres(), ["Phare 2"]);
    assert_eq!(e.avis(), "1 jeu masqué.");
    // Lâché de nouveau sur la page, il revient.
    let page = crate::liaison::essais::page_de_la_barre(e.numero, PAGE_JEUX as usize);
    e.lacher_dehors(&[r"f\jeu 1"], page, Touches::default());
    assert_eq!(e.montres(), ["Phare 1", "Phare 2"]);
    e.lacher_dehors(&[r"f\jeu 1"], page, Touches::default());
    assert_eq!(e.avis(), "Déjà sur la page « Jeux ».");
}

/// Le menu d'un jeu : ce qui ne sert qu'à un dossier de travail n'y est pas.
#[test]
fn le_menu_d_un_jeu_commence_par_lui() {
    let e = Essai::aux_jeux(&["1"], &[]);
    e.clic_droit(0);
    let ouvrir = e.au_menu(ActionUi::Ouvrir);
    assert_eq!(ouvrir, oui("Ouvrir le dossier du jeu"));
    for absente in [
        ActionUi::Couper,
        ActionUi::ClaudeCode,
        ActionUi::Codex,
        ActionUi::Terminal,
        ActionUi::VsCode,
        ActionUi::Remontrer,
    ] {
        assert_eq!(e.au_menu(absente), None, "{absente:?}");
    }
    e.geste(|p| p.invoke_menu_fond(UN, 10.0, 10.0, false));
    assert_eq!(e.au_menu(ActionUi::Coller), None);
    // Ailleurs, rien de la page Jeux ne se propose.
    e.choix_du_menu(0, ActionUi::OuvrirLaPage);
    e.geste(|p| p.invoke_menu_fond(UN, 10.0, 10.0, false));
    for absente in [ActionUi::MontrerLesMasques, ActionUi::TrierLesJeux] {
        assert_eq!(e.au_menu(absente), None, "{absente:?}");
    }
}
