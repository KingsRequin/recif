//! Les boutons d'une carte et ceux de l'en-tête, par leurs vrais rappels.

use recif_core::magasins::releve::Jaquette;
use recif_sys::coquille::AChoisir;
use recif_ui::{BoutonDeJeu, EnteteJeuxUi};

use super::*;
use crate::liaison::essais::images_gardees;

const JAQUETTE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../outils/rendus/medias/jaquettes/phare.png"
));

impl Essai {
    fn bouton(&self, rang: i32, bouton: BoutonDeJeu) {
        self.geste(|p| p.invoke_bouton_de_jeu(UN, rang, bouton));
    }

    fn entete(&self) -> EnteteJeuxUi {
        self.ui.global::<Panneaux>().get_liste_1().jeux
    }

    fn de_l_entete(&self, action: ActionUi) {
        self.geste(|p| p.invoke_action_de_l_entete(UN, action));
    }
}

/// Un bouton agit sur son jeu : ni le choix, ni les autres ne changent.
#[test]
fn les_boutons_d_une_carte_visent_leur_jeu() {
    let e = Essai::aux_jeux(&["1", "2"], &[r"b\autre"]);
    e.choisir(&[1]);
    e.bouton(2, BoutonDeJeu::Lancer);
    assert_eq!(e.partis_vers(), [e.dossier_du_jeu("2")]);
    assert_eq!(chemins_choisis(e.numero), [e.dossier_du_jeu("1")]);
    e.bouton(0, BoutonDeJeu::Programme);
    let boites = e.fictif.boites.demandees.take();
    assert_eq!(boites[0].quoi, AChoisir::Programme);
    assert_eq!(boites[0].depart, Some(e.banc.chemin(r"b\autre")));
    e.fictif.boites.choix.replace([e.banc.chemin("f")].into());
    e.action(Action::ChoisirLesSauvegardes);
    e.bouton(1, BoutonDeJeu::Sauvegardes);
    assert!(!e.sur_la_page());
}

#[test]
fn le_bouton_du_dossier_l_ouvre() {
    let e = Essai::aux_jeux(&["1", "2"], &[]);
    e.bouton(1, BoutonDeJeu::Dossier);
    assert!(!e.sur_la_page());
    assert!(e.fictif.lances.borrow().is_empty());
}

/// Un jeu ajouté par son programme : Entrée ouvre le dossier de celui-ci, et ne le lance pas.
#[test]
fn d_un_programme_entree_ouvre_son_dossier() {
    let e = Essai::neuf();
    fs::write(e.banc.chemin(r"b\jeu.exe"), "").unwrap();
    let programme = Element::nouveau(e.banc.chemin(r"b\jeu.exe"), false);
    pages::changer(|p| p.ajouter(&IdPage::jeux(), vec![programme])).unwrap();
    e.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
    e.bouton(0, BoutonDeJeu::Lancer);
    assert_eq!(e.partis_vers(), [e.banc.chemin(r"b\jeu.exe")]);
    e.choisir(&[0]);
    e.touche(Key::Return);
    let montre = crate::liaison::essais::dossier_montre(e.numero).unwrap();
    assert_eq!(montre.file_name(), Some("b".as_ref()));
    assert!(e.fictif.lances.borrow().is_empty());
}

/// Un nom qui se valide range les jeux autrement : le bouton pressé garde le sien.
#[test]
fn un_nom_en_cours_ne_change_pas_la_cible_du_bouton() {
    let e = Essai::aux_jeux(&["1", "2"], &[]);
    e.choisir(&[0]);
    e.touche(Key::F2);
    e.ui.set_texte_edite("Zénith".into());
    e.bouton(1, BoutonDeJeu::Lancer);
    assert_eq!(e.montres(), ["Phare 2", "Zénith"]);
    assert_eq!(e.partis_vers(), [e.dossier_du_jeu("2")]);
}

/// Trois cents jeux, chacun sa jaquette : d'un bout à l'autre, seules se lisent celles des deux bouts.
#[test]
fn trois_cents_jeux_ne_lisent_que_les_jaquettes_montrees() {
    let e = Essai::neuf();
    let jeux: Vec<_> = (1..=300)
        .map(|n| (n.to_string(), e.banc.chemin(&format!(r"f\{n}"))))
        .collect();
    let vus: Vec<_> = (jeux.iter())
        .map(|(id, dossier)| (id.as_str(), dossier.clone()))
        .collect();
    e.fictif.jeux.installer(&vus, Presence::Presente);
    for jeu in &mut e.fictif.jeux.resultat.borrow_mut().trouvaille.jeux {
        let jaquette = jeu.jeu.dossier.with_extension("png");
        fs::write(&jaquette, JAQUETTE).unwrap();
        fs::create_dir(&jeu.jeu.dossier).unwrap();
        jeu.jaquette = Jaquette::Connue(Some(jaquette));
    }
    e.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
    assert_eq!(e.montres().len(), 300);
    let en_haut = images_gardees(e.numero);
    assert!((1..60).contains(&en_haut), "{en_haut}");
    e.touche(Key::End);
    assert_eq!(chemins_choisis(e.numero), [e.banc.chemin(r"f\300")]);
    let aux_deux_bouts = images_gardees(e.numero);
    assert!(
        aux_deux_bouts > en_haut && aux_deux_bouts < 120,
        "{en_haut} puis {aux_deux_bouts}"
    );
}

/// F5 relit une jaquette remplacée sur place, et celle qui ne s'était pas laissé lire.
#[test]
fn f5_relit_les_jaquettes() {
    const LARGE: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../outils/rendus/medias/jaquettes/plaine.png"
    ));
    let e = Essai::neuf();
    e.installer(&["1"]);
    let jaquette = e.banc.chemin(r"f\jaquette.png");
    for jeu in &mut e.fictif.jeux.resultat.borrow_mut().trouvaille.jeux {
        jeu.jaquette = Jaquette::Connue(Some(jaquette.clone()));
    }
    e.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
    // Debout ou couchée, celle de la carte ; `None` : le pictogramme.
    let montree = || {
        let cellules = e.ui.global::<Panneaux>().get_liste_1().cellules;
        let carte = slint::Model::iter(&cellules).find(|c| c.montree).unwrap();
        let taille = carte.ligne.image.size();
        (carte.ligne.a_image).then_some(taille.height > taille.width)
    };
    assert_eq!(montree(), None, "le fichier n'est pas là");
    fs::write(&jaquette, JAQUETTE).unwrap();
    e.touche(Key::F5);
    assert_eq!(montree(), Some(true));
    fs::write(&jaquette, LARGE).unwrap();
    e.touche(Key::F5);
    assert_eq!(montree(), Some(false));
}

#[test]
fn l_en_tete_dit_l_ordre_et_les_masques() {
    let e = Essai::aux_jeux(&["1", "2"], &[]);
    let entete = |par_nom, masques, masques_montres| EnteteJeuxUi {
        par_nom,
        masques,
        masques_montres,
    };
    assert_eq!(e.entete(), entete(true, 0, false));
    e.de_l_entete(ActionUi::TrierLesJeux);
    assert_eq!(e.entete(), entete(false, 0, false));
    e.choisir(&[0]);
    e.touche(Key::Delete);
    assert_eq!(e.entete(), entete(false, 1, false));
    e.de_l_entete(ActionUi::MontrerLesMasques);
    assert_eq!(e.entete(), entete(false, 1, true));
    assert_eq!(e.montres().len(), 2);
    e.de_l_entete(ActionUi::AjouterUnJeu);
    assert_eq!(e.fictif.boites.demandees.borrow().len(), 1);
}
