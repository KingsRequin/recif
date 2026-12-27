//! Un changement des réglages, vu par les fenêtres.

use recif_core::pages::Couleur;
use recif_core::reglages::{Changement, Favori, GesteDeFavori};
use slint::{ComponentHandle, Model};

use super::session::Banc;
use super::*;
use crate::incidents::boucle_d_essai;

/// La barre latérale, l'adresse et les favoris de chaque fenêtre, tout de suite.
#[test]
fn une_couleur_choisie_passe_avant_le_role() {
    let boucle = boucle_d_essai::tenir();
    let fictif = Rc::new(crate::exterieur::Fictif::default());
    crate::exterieur::poser(crate::exterieur::Exterieur::Fictif(fictif));
    let b = Banc::vide();
    reglages::poser_les_communs();
    b.ouvrir(Some("a"));
    b.naitre();
    let numero = b.montrees()[0];
    super::fiches::tourner(&boucle, numero);
    liaison::essais::aller(
        numero,
        recif_core::historique::Lieu::sur(PathBuf::from(r"D:\essai")),
    );
    super::fiches::tourner(&boucle, numero);
    let vues = || {
        let ui = b.fenetre();
        let disque = (ui.get_disques().iter())
            .find(|d| d.lettre == "D:")
            .unwrap();
        let favori = (ui.get_favoris().iter())
            .find(|f| f.nom == "Projets")
            .unwrap();
        let panneaux = ui.global::<recif_ui::Panneaux>();
        let adresse = panneaux.get_adresse_1().segments.row_data(0).unwrap();
        (disque.famille, favori.famille, adresse.famille)
    };
    use recif_ui::Famille::{Archive, Code};
    assert_eq!(vues(), (Code, Code, Code));
    reglages::changer(Changement::CouleurDuDisque('D', Some(Couleur::Ciel)));
    super::fiches::tourner(&boucle, numero);
    assert_eq!(vues(), (Archive, Archive, Archive));
    reglages::changer(Changement::CouleurDuDisque('D', None));
    super::fiches::tourner(&boucle, numero);
    assert_eq!(vues(), (Code, Code, Code));
}

#[test]
fn deux_fenetres_voient_le_meme_changement() {
    let boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    reglages::poser_les_communs();
    b.ouvrir(Some("a"));
    b.ouvrir(Some("b"));
    b.naitre();
    // Les disques, lus par un ouvrier de chaque fenêtre.
    let disques_lus = || {
        b.vie(|vie| {
            vie.fenetres
                .iter()
                .all(|f| f.ui.get_disques().row_count() > 0)
        })
    };
    while !disques_lus() {
        boucle.recv_timeout(Duration::from_secs(60)).unwrap()();
    }
    let vus = || {
        b.vie(|vie| {
            let montrees = vie.fenetres.iter().filter(|f| f.visible);
            let vus = montrees.map(|f| {
                let favori = f.ui.get_favoris().iter().last().unwrap();
                let disques = f.ui.get_disques();
                let e = disques.iter().find(|d| d.lettre == "E:").unwrap();
                (favori.nom.to_string(), e.nom.to_string())
            });
            vus.collect::<Vec<_>>()
        })
    };
    let avant = vus();
    assert_eq!(avant.len(), 2);
    assert_eq!(avant[0].0, "Projets");
    reglages::changer(Changement::Favoris(GesteDeFavori::Ajouter(Favori {
        nom: "Neuf".into(),
        chemin: r"D:\neuf".into(),
        picto: "folder".into(),
    })));
    reglages::changer(Changement::Role('E', Some("Musique".into())));
    let apres = vus();
    assert_eq!(apres[0].0, "Neuf");
    assert_ne!(apres[0].1, avant[0].1);
    assert_eq!(apres[0], apres[1]);
}
