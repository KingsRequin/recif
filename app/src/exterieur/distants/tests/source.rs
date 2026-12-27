//! Un hôte qui ment, change ou boucle pendant la copie.

use super::*;

/// Une source qui grossit, rétrécit, change de date ou part pendant qu'on la lit n'arrive pas ; les autres, si.
#[test]
fn la_source_change_pendant_la_copie() {
    type Change = fn(&Faux, &Hote);
    let changements: [(Change, Panne); 4] = [
        (|f, h| f.fichier(h, "/srv/d/a", "plus long"), Panne::AChange),
        (|f, h| f.fichier(h, "/srv/d/a", "x"), Panne::AChange),
        (
            |f, h| f.regler(h, "/srv/d/a", |etat| etat.modifie = Some(DATE + 1)),
            Panne::AChange,
        ),
        (|f, h| f.oter(h, "/srv/d/a"), Panne::Introuvable),
    ];
    for (rang, (changer, panne)) in changements.into_iter().enumerate() {
        let mut banc = Banc::new();
        banc.pour_deplacer = true;
        banc.fichier("d/a", "abcd");
        let hote = banc.hote.clone();
        (banc.faux).pendant(&banc.hote, Geste::Lire, move |faux| changer(faux, &hote));
        // Le faux liste à l'envers : `a` se lit en premier.
        banc.fichier("d/0", "b");
        let bilan = banc.rapporter(&["d"]);
        let distant = distant(&bilan);
        let arrives = banc.arrives();
        assert_eq!(arrives, arbre(&[("d", None), (r"d\0", Some("b"))]));
        assert_eq!((distant.rates, distant.incomplets), (1, 1), "{rang}");
        assert_eq!(distant.originaux.len(), 1, "{rang}");
        let dite = panne.phrase()[1..].to_owned();
        assert!(bilan.erreurs[0].ends_with(&dite), "{:?}", bilan.erreurs);
        assert!(bilan.erreurs[0].contains('a'));
    }
}

/// Une taille menteuse, dans les deux sens, ou un envoi sans fin : l'élément échoue, sans rien écrire de trop.
#[test]
fn une_taille_menteuse_n_arrive_pas() {
    for (vraie, dite, lus) in [(100, 10, 11), (10, 100, 10), (5, 0, 1), (u64::MAX, 7, 8)] {
        let banc = Banc::new();
        banc.faux.gros_fichier(&banc.hote, "/srv/f", vraie);
        banc.faux.mentir_sur_la_taille(&banc.hote, "/srv/f", dite);
        let bilan = banc.rapporter(&["f"]);
        assert_eq!(banc.arrives(), BTreeMap::new(), "{dite}");
        assert_eq!(distant(&bilan).rates, 1);
        assert!(bilan.faite.is_none());
        assert_eq!(banc.faux.octets_lus(), lus, "{dite}");
        assert_eq!(bilan.erreurs[0].contains("vraie taille"), dite == 0);
    }
}

/// Un lien vers son propre dossier, un dossier qui se contient, une liste sans fin : tout se termine.
#[test]
fn un_lien_en_boucle_se_termine() {
    let banc = Banc::new();
    banc.fichier("d/a", "a");
    banc.faux.lien(&banc.hote, "/srv/d/moi", "/srv/d");
    banc.faux.lien(&banc.hote, "/srv/d/casse", "nulle/part");
    banc.faux.special(&banc.hote, "/srv/d/prise");
    let bilan = banc.rapporter(&["d"]);
    assert_eq!(banc.arrives(), arbre(&[("d", None), (r"d\a", Some("a"))]));
    let dit = distant(&bilan);
    assert_eq!((dit.liens, dit.speciaux, dit.incomplets), (2, 1, 1));

    // Choisi directement, un lien ne se suit pas non plus.
    banc.faux.lien(&banc.hote, "/srv/l", "/srv/d/a");
    let bilan = banc.rapporter(&["l"]);
    assert_eq!((distant(&bilan).liens, bilan.faite), (1, None));

    let banc = Banc::new();
    banc.faux.boucler(&banc.hote, "/srv/d", "encore");
    let bilan = banc.rapporter(&["d"]);
    assert!(bilan.erreurs[0].contains("profondément"), "{bilan:?}");
    assert_eq!(banc.arrives(), BTreeMap::new());

    let banc = Banc::new();
    banc.faux.par_lots_de(10_000);
    banc.faux.lister_sans_fin(&banc.hote, "/srv/d");
    let bilan = banc.rapporter(&["d"]);
    assert!(bilan.erreurs[0].contains("trop d'éléments"), "{bilan:?}");
    assert_eq!(banc.arrives(), BTreeMap::new());
}

/// Un dossier, ou un fichier, illisible : le reste arrive, et le bilan dit ce qui manque.
#[test]
fn un_dossier_incomplet_arrive() {
    let banc = Banc::new();
    banc.fichier("d/a", "a");
    banc.fichier("d/secret/b", "b");
    banc.faux.interdire(&banc.hote, "/srv/d/secret");
    banc.fichier("ferme/x", "x");
    banc.faux.interdire(&banc.hote, "/srv/ferme");
    let bilan = banc.rapporter(&["d", "ferme", "absent"]);
    let attendu = [("d", None), (r"d\a", Some("a")), (r"d\secret", None)];
    assert_eq!(banc.arrives(), arbre(&attendu));
    let dit = distant(&bilan);
    assert_eq!((dit.incomplets, dit.rates), (1, 2), "{bilan:?}");
    assert_eq!(bilan.crees, [banc.arrivee().join("d")]);

    // La liste se coupe pour de bon : rien n'arrive.
    let banc = Banc::new();
    banc.fichier("d/a", "a");
    (banc.faux).couper_la_liste_apres(&banc.hote, 1, Panne::Coupee);
    let bilan = banc.rapporter(&["d"]);
    assert_eq!(bilan.erreurs, [Panne::Coupee.phrase()]);
    assert_eq!(banc.arrives(), BTreeMap::new());
}
