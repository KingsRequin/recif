//! L'essai qui mesure une page (`essai::page`), mené en entier sur l'horloge du banc : ce qu'il fait, ce qu'il
//! laisse, et ce qu'il écrit. Ses durées ne se jugent pas ici.

use super::*;
use crate::apercu::horloge;
use crate::essai;
use crate::essai::page::fabrique::Fabrique;
use crate::liaison::essais::retenir_une_image;

/// Les lignes que l'essai de `page` écrit, à partir d'un dossier vide.
fn mesurer(e: &Essai, page: &IdPage) -> Vec<String> {
    let heure = Rc::<Cell<Duration>>::default();
    horloge::poser(Rc::new({
        let heure = Rc::clone(&heure);
        move || heure.get()
    }));
    let ou = tempfile::tempdir().unwrap();
    let fabrique = Fabrique::nouvelle(ou.path(), page, essai::page::FICHES).unwrap();
    let depart = Depart::Dossier(fabrique.depart.clone());
    liaison::recommencer(e.numero, depart, false);
    e.tourner();
    e.oublier();
    let avant = e.disque();

    let lignes = Rc::<RefCell<Vec<String>>>::default();
    // Aucune fenêtre du banc ne naît chez Windows : la garde la lâcherait au bout de 2 s.
    let barre = e.banc.vie(|vie| {
        vie.garde_naissance.stop();
        Rc::clone(&vie.fenetres[0].barre)
    });
    let demande = essai::page::Demande {
        page: page.clone(),
        fabriques: fabrique.elements.clone(),
        dire: Box::new({
            let lignes = Rc::clone(&lignes);
            move |ligne| lignes.borrow_mut().push(ligne)
        }),
    };
    essai::page::lancer(e.numero, e.ui.as_weak(), &barre, demande);
    let pas = Duration::from_millis(100);
    // Le garde-fou du vrai essai borne aussi celui-ci.
    while lignes.borrow().len() < 4 && heure.get() < essai::page::GARDE_FOU {
        heure.set(heure.get() + pas);
        e.banc.passer(pas);
        e.tourner();
    }
    assert!(!essai::a_echoue());

    assert!(e.fictif.lances.take().is_empty(), "rien ne se lance");
    assert!(e.fictif.demandes.take().is_empty(), "aucune opération");
    assert_eq!(e.disque(), avant);
    drop(fabrique);
    assert_eq!(fs::read_dir(ou.path()).unwrap().count(), 0);
    lignes.take()
}

/// Quatre lignes, dans l'ordre des mesures, sans aucun chemin ni nom de fiche.
fn sans_nom(lignes: &[String], noms: &[&str]) {
    let debuts = ["à froid", "retenue, 5 ouvertures", "défilement", "repos"];
    assert_eq!(lignes.len(), debuts.len(), "{lignes:#?}");
    for (ligne, debut) in lignes.iter().zip(debuts) {
        assert!(ligne.contains(debut), "{ligne}");
        assert!(!ligne.contains('\\'), "{ligne}");
        for nom in noms {
            assert!(!ligne.contains(nom), "{ligne}");
        }
    }
}

/// La marge se lit après la vue, et son arrivée ne redessine rien : la page est complète sans elle.
#[test]
fn une_image_sous_la_vue_ne_retient_pas_la_page() {
    let e = Essai::neuf();
    let ou = tempfile::tempdir().unwrap();
    let fabrique = Fabrique::nouvelle(ou.path(), &IdPage::jeux(), essai::page::FICHES).unwrap();
    let elements = fabrique.elements.clone();
    pages::changer(|pages| pages.ajouter(&IdPage::jeux(), elements)).unwrap();
    liaison::ouvrir_une_page(e.numero, IdPage::jeux());
    e.tourner();
    let attend = || liaison::page_vue(e.numero).unwrap().attend;
    assert!(!attend(), "tout est là");
    retenir_une_image(e.numero, true);
    assert!(!liaison::au_repos(e.numero), "la marge manque");
    assert!(!attend(), "elle ne se voit pas");
    retenir_une_image(e.numero, false);
    assert!(attend(), "celle-ci se voit");
}

#[test]
fn la_page_projets_se_mesure_completee_des_le_depart() {
    let e = Essai::neuf();
    let lignes = mesurer(&e, &IdPage::projets());
    sans_nom(&lignes, &["projet-", "autre", "note", "parti"]);
    assert!(
        lignes[0].contains("50 fiches, dont 46 fabriquées"),
        "{}",
        lignes[0]
    );
    assert!(
        lignes[1].contains("50 fiches, dont 46 fabriquées"),
        "{}",
        lignes[1]
    );
}

#[test]
fn la_page_jeux_se_mesure_a_froid_avec_les_seuls_vrais_jeux() {
    let e = Essai::neuf();
    let jeux = ["10", "20", "30"].map(|id| (id, e.banc.chemin(&format!(r"f\jeu {id}"))));
    for (_, dossier) in &jeux {
        fs::create_dir_all(dossier).unwrap();
    }
    e.fictif.jeux.installer(&jeux, Presence::Presente);
    let lignes = mesurer(&e, &IdPage::jeux());
    sans_nom(&lignes, &["Phare", "jeu-", "jeu "]);
    assert!(
        lignes[0].contains("3 fiches, dont 0 fabriquées"),
        "{}",
        lignes[0]
    );
    assert!(
        lignes[1].contains("50 fiches, dont 47 fabriquées"),
        "{}",
        lignes[1]
    );
}
