//! Une recherche est un lieu de l'historique : partir de ses résultats la garde, y revenir la rend.

use recif_core::famille::Famille;

use super::*;

fn filtree(texte: &str, portee: Portee) -> Recherche {
    let mut recherche = Recherche {
        texte: texte.into(),
        portee,
        ..Recherche::default()
    };
    recherche.filtres.basculer(Famille::Document);
    recherche
}

#[test]
fn precedent_rend_texte_portee_filtres_et_choix_et_relance() {
    for portee in [Portee::Ici, Portee::Partout] {
        let mut b = banc(&["rapport.txt"]);
        let recherche = filtree("rap", portee);
        b.p.chercher(recherche.clone());
        let a = b.demande();
        let (endroit, trouves) = match portee {
            Portee::Ici => (SousDossiers, [r"sous\rapport 1.txt", r"sous\rapport 2.txt"]),
            Portee::Partout => (Courant, [r"C:\rapport 1.txt", r"C:\rapport 2.txt"]),
        };
        b.etage(&a, endroit, &trouves, true);
        b.choisir(trouves[1]);
        let sous = b.dossier().join("sous");
        b.p.aller(&sous);
        b.lire();
        assert_eq!(b.p.recherche(), None, "un dossier ouvert ne cherche rien");

        assert!(b.p.precedent());
        assert_eq!(b.p.recherche(), Some(&recherche));
        let a = b.demande();
        assert_eq!(a.demande.recherche, recherche);
        b.lire();
        b.etage(&a, endroit, &trouves, true);
        assert_eq!(choisis(&b.p), [trouves[1]]);
        assert!(b.p.prendre_voir_curseur());

        assert!(b.p.suivant());
        assert_eq!((b.p.recherche(), &b.p.emplacement()), (None, &sous));
        assert!(b.p.precedent());
        assert_eq!(b.p.recherche(), Some(&recherche));
        // Reparti avant la réponse, le choix attendu reste celui du lieu.
        assert!(b.p.suivant());
        assert!(b.p.precedent());
        let a = b.demandes().pop().unwrap();
        b.lire();
        b.etage(&a, endroit, &trouves, true);
        assert_eq!(choisis(&b.p), [trouves[1]]);
    }
}

#[test]
fn le_meme_dossier_sans_sa_recherche_est_un_autre_lieu() {
    let mut b = banc(&["rapport.txt", "image.png"]);
    let recherche = filtree("rap", Portee::Partout);
    b.p.chercher(recherche.clone());
    b.demande();
    let dossier = b.dossier();
    b.p.aller(&dossier);
    b.lire();
    assert_eq!(b.p.recherche(), None);
    assert_eq!(b.p.historique.pas().0.len(), 2);
    // Le même lieu se relit, sans pas de plus.
    b.p.aller(&dossier);
    b.lire();
    assert_eq!(b.p.historique.pas().0.len(), 2);
    assert!(b.p.precedent());
    assert_eq!(b.p.recherche(), Some(&recherche));
}

#[test]
fn precedent_rend_aussi_le_choix_d_un_dossier() {
    let mut b = banc(&["a.txt", "b.txt"]);
    b.choisir("b.txt");
    let sous = b.dossier().join("sous");
    b.p.aller(&sous);
    b.lire();
    b.p.precedent();
    b.lire();
    assert_eq!(choisis(&b.p), ["b.txt"]);
}

/// L'emplacement de l'élément `nom`, choisi seul.
fn emplacement_de(b: &mut Banc, nom: &str) -> Option<Lieu> {
    b.choisir(nom);
    b.p.emplacement_du_choix()
}

#[test]
fn l_emplacement_d_un_resultat() {
    let mut b = banc(&["rapport.txt"]);
    let dossier = b.dossier();
    assert_eq!(emplacement_de(&mut b, "rapport.txt"), None, "déjà là");
    let dans = |dossier: &Path, nom: &str| {
        Some(Lieu {
            choix: vec![nom.into()],
            ..Lieu::sur(dossier.to_path_buf())
        })
    };
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    assert_eq!(emplacement_de(&mut b, "rapport.txt"), None);
    let sous = emplacement_de(&mut b, r"sous\rapport.txt");
    assert_eq!(sous, dans(&dossier.join("sous"), "rapport.txt"));
    b.p.choisir(|s, entrees| s.tout(entrees));
    assert_eq!(b.p.emplacement_du_choix(), None, "un seul");

    // En « Partout », le dossier montré n'est pas celui de la liste.
    b.p.porter_la_recherche(Portee::Partout);
    let a = b.demande();
    let ici = dossier.join("rapport.txt");
    let ici = ici.to_str().unwrap();
    b.etage(&a, Courant, &[ici, r"C:\rapport.txt"], true);
    assert_eq!(
        emplacement_de(&mut b, r"C:\rapport.txt"),
        dans(Path::new(r"C:\"), "rapport.txt")
    );
    let lieu = emplacement_de(&mut b, ici).unwrap();
    assert_eq!(Some(&lieu), dans(&dossier, "rapport.txt").as_ref());

    // Le dossier déjà montré : un pas de plus, l'élément choisi et visible.
    b.p.aller_a(lieu);
    b.lire();
    assert_eq!(
        (b.p.recherche(), choisis(&b.p)),
        (None, vec!["rapport.txt".into()])
    );
    assert!(b.p.prendre_voir_curseur());
    assert_eq!(b.p.historique.pas().0.len(), 2);
    b.p.precedent();
    let a = b.demande();
    b.etage(&a, Courant, &[ici, r"C:\rapport.txt"], true);
    assert_eq!(choisis(&b.p), [ici]);
}
