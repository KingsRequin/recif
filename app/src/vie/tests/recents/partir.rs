//! Ce qui part des Récents vers un vrai dossier, et ce qui a changé sous eux : le disque est relu à chaque fois.

use recif_core::depot::Touches;
use recif_core::disposition::Cote;
use recif_core::entree::Entree;
use recif_core::pages::{Element, IdPage};
use recif_ui::{ActionUi, GenreMenuUi, SectionLieux, SectionPages};

use super::gestes::{Trois, noter, photo};
use super::*;
use crate::liaison::depot::{Lache, lacher};
use crate::liaison::essais::{en_partout, garder_le_menu, vide_de};

const RIEN: Touches = Touches {
    ctrl: false,
    maj: false,
    alt: false,
    droit: false,
};
const MAJ: Touches = Touches { maj: true, ..RIEN };
const DROIT: Touches = Touches {
    droit: true,
    ..RIEN
};

#[test]
fn copier_en_face_laisse_les_originaux() {
    let e = Trois::nouveaux();
    e.dossier_en_face();
    let mut attendu = photo(&e.racine);
    attendu.push((e.chemin(r"c\d"), None));
    let dedans = fs::read(e.chemin(r"d\dedans.txt")).unwrap();
    attendu.push((e.chemin(r"c\d\dedans.txt"), Some(dedans)));
    attendu.push((e.chemin(r"c\un.txt"), Some(fs::read(&e.un).unwrap())));
    attendu.sort();
    e.choisir(&[&e.un, &e.dossier]);
    e.action(Action::CopierEnFace);
    assert_eq!(photo(&e.racine), attendu);
}

/// Le menu du bouton droit n'offre que la copie, et « Déplacer ici », même forcé, ne fait rien.
#[test]
fn au_bouton_droit_seule_la_copie_se_propose() {
    let e = Trois::nouveaux();
    e.dossier_en_face();
    let avant = photo(&e.racine);
    for (choix, copie) in [
        (ActionUi::DeplacerIci, false),
        (ActionUi::AbandonnerDepot, false),
        (ActionUi::CopierIci, true),
    ] {
        e.glisser(&e.un, vide_de(e.numero, Cote::Second), DROIT);
        let actions: Vec<_> = slint::Model::iter(&e.ui.get_menu_actions())
            .filter(|ligne| !ligne.separateur)
            .map(|ligne| ligne.action)
            .collect();
        assert_eq!(actions, [ActionUi::CopierIci, ActionUi::AbandonnerDepot]);
        assert_eq!(photo(&e.racine), avant);
        e.ui.invoke_choisir_action(choix);
        e.tourner();
        assert!(e.un.exists(), "{choix:?}");
        assert_eq!(e.chemin(r"c\un.txt").exists(), copie, "{choix:?}");
    }
}

/// Une autre fenêtre de Récif reçoit une copie ; Maj, qui déplacerait, n'y fait rien.
#[test]
fn vers_une_autre_fenetre_c_est_une_copie() {
    let e = Trois::nouveaux();
    e.banc.ouvrir(Some("c"));
    e.banc.naitre();
    let montrees = e.banc.montrees();
    let autre = *montrees.iter().find(|n| **n != e.numero).unwrap();
    tourner(&e.boucle, autre);
    let avant = photo(&e.racine);
    let rang = e.rang(&e.un);
    e.geste(|p| p.invoke_glisser_ligne(UN, rang, false));
    let depart = e.fictif.glisses.take().pop().expect("un glisser");
    for (touches, copie) in [(MAJ, false), (RIEN, true)] {
        let (x, y) = vide_de(autre, Cote::Premier);
        lacher(autre, &depart, Lache { x, y, touches });
        tourner(&e.boucle, autre);
        e.tourner();
        assert_eq!(e.chemin(r"c\un.txt").exists(), copie, "{touches:?}");
        fs::remove_file(e.chemin(r"c\un.txt")).unwrap_or_default();
        assert_eq!(photo(&e.racine), avant, "{touches:?}");
    }
}

/// Filtrée, la liste ne montre pas tout : seule la ligne choisie s'en va, et revient à sa place.
#[test]
fn dans_une_liste_filtree_suppr_ne_retire_que_le_choix() {
    let e = Trois::nouveaux();
    let avant = photo(&e.racine);
    e.geste(|p| p.invoke_chercher(UN, false));
    e.geste(|p| p.invoke_filtrer(UN, "txt".into()));
    assert_eq!(rang_de(e.numero, &e.dossier), None);
    e.texte("a", true, false);
    assert_eq!(chemins_choisis(e.numero).len(), 2);
    e.suppr(false);
    assert_eq!(retenus(), std::slice::from_ref(&e.dossier));
    assert_eq!(photo(&e.racine), avant);
    e.texte("z", true, false);
    assert_eq!(retenus(), e.tous());
    assert_eq!(photo(&e.racine), avant);
}

/// Un dossier a pris la place du fichier depuis qu'on l'a ouvert : il ne risque rien, et s'ouvre pour ce qu'il est.
#[test]
fn un_element_remplace_entre_temps_ne_risque_rien() {
    let e = Trois::nouveaux();
    fs::remove_file(&e.un).unwrap();
    fs::create_dir(&e.un).unwrap();
    fs::write(e.un.join("précieux.txt"), "là").unwrap();
    let avant = photo(&e.racine);
    for geste in [Action::Supprimer, Action::SupprimerDefinitivement] {
        noter(&e.un);
        e.tourner();
        e.choisir(&[&e.un]);
        e.action(geste);
        assert!(!e.boite().get_ouverte(), "{geste:?}");
        assert_eq!(photo(&e.racine), avant, "{geste:?}");
    }
    recents::noter(recents::maintenant(), &e.un, false);
    e.tourner();
    e.aux_recents();
    e.ouvrir(&e.un);
    let montre = crate::liaison::essais::dossier_montre(e.numero);
    assert_eq!(montre.as_ref(), Some(&e.un));
    assert!(e.fictif.lances.borrow().is_empty());
}

/// Les Récents, puis la page Projets : un menu s'y ouvre sur `un`, choisi aussi dans la recherche « Partout »
/// faite juste avant au même endroit.
fn du_lieu_a_partout(e: &Trois, essayer: impl Fn()) {
    let fiche = Element::nouveau(e.un.clone(), false);
    pages::changer(|p| p.ajouter(&IdPage::projets(), [fiche])).unwrap();
    let trouve = Entree {
        nom: e.un.clone().into(),
        ..Entree::default()
    };
    e.fictif.indexes.replace(vec![trouve]);
    for page in [false, true] {
        let ouvrir = || {
            match page {
                true => e.ui.global::<SectionPages>().invoke_ouvrir(0, false),
                false => e.ui.global::<SectionLieux>().invoke_ouvrir(0, false),
            }
            e.tourner();
        };
        ouvrir();
        e.geste(|p| p.invoke_filtrer(UN, "un".into()));
        e.geste(|p| p.invoke_changer_portee(UN, true));
        e.choisir(&[&e.un]);
        assert!(en_partout(e.numero));
        ouvrir();
        assert!(!en_partout(e.numero));
        let rang = e.rang(&e.un);
        e.geste(|p| p.invoke_menu_ligne(UN, rang, 300.0, 200.0, false));
        assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Actions);
        essayer();
    }
}

/// Le bouton « précédent » de la souris, sous un menu ouvert.
fn revenir_a_partout(e: &Trois) {
    e.geste(|p| p.invoke_precedent(UN));
    assert!(en_partout(e.numero));
    assert_eq!(chemins_choisis(e.numero), std::slice::from_ref(&e.un));
}

/// L'endroit est le même, seule la recherche change : « Retirer… » deviendrait « Supprimer » sous le pointeur.
#[test]
fn le_menu_se_ferme_au_retour_vers_partout() {
    let e = Trois::nouveaux();
    du_lieu_a_partout(&e, || {
        revenir_a_partout(&e);
        assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
    });
}

/// Le menu est resté ouvert à tort : ce qu'il propose ne vaut que pour la liste où il s'est ouvert.
#[test]
fn un_menu_reste_a_tort_ne_jette_rien() {
    let e = Trois::nouveaux();
    for action in [
        Action::Supprimer,
        Action::SupprimerDefinitivement,
        Action::Couper,
    ] {
        du_lieu_a_partout(&e, || {
            let avant = photo(&e.racine);
            garder_le_menu(e.numero, || revenir_a_partout(&e));
            assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Actions, "resté ouvert");
            e.action(action);
            assert_eq!(photo(&e.racine), avant, "{action:?}");
            assert!(!e.boite().get_ouverte(), "{action:?}");
            assert!(e.fictif.presse_papiers.borrow().is_none(), "{action:?}");
            assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
            assert!(e.avis().contains("rien n'a été fait"), "{}", e.avis());
        });
    }
}

/// Un filtre change ce que la liste montre : le menu ouvert avant lui se ferme.
#[test]
fn le_menu_se_ferme_quand_la_liste_se_filtre() {
    let e = Trois::nouveaux();
    e.choisir(&[&e.un]);
    let rang = e.rang(&e.un);
    e.geste(|p| p.invoke_menu_ligne(UN, rang, 300.0, 200.0, false));
    e.geste(|p| p.invoke_filtrer(UN, "un".into()));
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
}

/// « Retirer des Récents » est à l'écran quand l'onglet revient à un vrai dossier, où le même élément est choisi :
/// le menu se ferme, sans quoi sa ligne jetterait le fichier.
#[test]
fn le_menu_se_ferme_quand_l_onglet_change_de_lieu() {
    let e = Trois::nouveaux();
    let avant = photo(&e.racine);
    e.aller(&e.chemin("a"));
    e.choisir(&[&e.un]);
    e.aux_recents();
    let rang = e.rang(&e.un);
    e.geste(|p| p.invoke_menu_ligne(UN, rang, 300.0, 200.0, false));
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Actions);
    e.geste(|p| p.invoke_precedent(UN));
    assert_eq!(chemins_choisis(e.numero), std::slice::from_ref(&e.un));
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
    assert_eq!(photo(&e.racine), avant);
}
