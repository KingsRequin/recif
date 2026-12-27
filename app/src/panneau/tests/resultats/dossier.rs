//! Le dossier cherché change, se perd, se renomme ou se met à plat pendant la recherche.

use super::*;

#[test]
fn le_dossier_change_pendant_la_recherche() {
    let mut b = banc(&["rapport b.txt", "image.png"]);
    b.p.filtrer("rapport");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    b.ecarts();
    let arrive = |nom: &str| Changement::Ajoute(nom.into());
    let arrivees = vec![arrive("rapport a.txt"), arrive("autre.png")];
    assert!(b.salve(arrivees, &["rapport a.txt", "autre.png"]));
    assert_eq!(
        noms(&b.p),
        ["rapport a.txt", "rapport b.txt", r"sous\rapport.txt"]
    );
    assert_eq!(b.ecarts(), [Ecart::Ajoute(0)], "une ligne, pas la liste");
    // Le dernier du dossier reste au-dessus des sous-dossiers.
    b.salve(vec![arrive("z rapport.txt")], &["z rapport.txt"]);
    assert_eq!(noms(&b.p)[2..], ["z rapport.txt", r"sous\rapport.txt"]);
    b.salve(vec![Changement::Supprime("rapport b.txt".into())], &[]);
    b.p.fermer_recherche();
    let tout = [
        "sous",
        "autre.png",
        "image.png",
        "rapport a.txt",
        "z rapport.txt",
    ];
    assert_eq!(noms(&b.p), tout);
}

/// La recherche répond avant que le dossier soit lu : ses lots se rangent au-dessus.
#[test]
fn un_lot_tardif_se_range_dans_le_dossier() {
    for portee in [Portee::Ici, Portee::Partout] {
        let mut b = banc(&["rapport.txt", "image.png"]);
        let parent = b.dossier().parent().unwrap().to_path_buf();
        b.p.aller(&parent.join("nulle part"));
        let dossier = b.dossier();
        b.p.aller(&dossier);
        assert!(b.p.lit_encore());
        b.p.chercher(Recherche {
            texte: "rap".into(),
            portee,
            ..Recherche::default()
        });
        let a = b.demande();
        let (endroit, nom) = match portee {
            Portee::Ici => (SousDossiers, r"sous\rapport.txt"),
            Portee::Partout => (Courant, r"C:\rapport.txt"),
        };
        a.rendre(endroit, 1, trouves(&[nom]), true);
        let reponse = loop {
            // La réponse passe devant les lots, qui attendent dans le canal.
            match b.rx.recv().unwrap() {
                Lecture::Trouvailles(t) => break Lecture::Trouvailles(t),
                autre if autre.generation() != b.p.generation => {}
                autre => b.p.retour.clone()(autre),
            }
        };
        b.p.recevoir(reponse);
        assert_eq!(noms(&b.p), [nom]);
        b.lire();
        match portee {
            Portee::Ici => assert_eq!(noms(&b.p), ["rapport.txt", nom]),
            Portee::Partout => assert_eq!(noms(&b.p), [nom]),
        }
        b.p.fermer_recherche();
        assert_eq!(noms(&b.p), ["sous", "image.png", "rapport.txt"]);
    }
}

#[test]
fn a_plat_rien_ne_se_demande() {
    let mut b = banc(&["rapport.txt"]);
    fs::write(b.tmp.path().join(r"sous\rapport.png"), b"x").unwrap();
    b.p.filtrer("rapport");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.png"], true);
    b.p.mettre_a_plat(true);
    b.lire();
    assert!(b.demandes().is_empty());
    assert_eq!(
        noms(&b.p),
        [r"sous\rapport.png", "rapport.txt"],
        "une fois chacun"
    );
    b.p.filtrer("png");
    assert!(b.demandes().is_empty());
    assert!(b.p.un_seul_resultat());
    // Sortie de la vue à plat, la recherche repart.
    b.p.mettre_a_plat(false);
    assert_eq!(b.demande().demande.recherche.texte, "png");
}

#[test]
fn un_dossier_illisible_perd_ses_etages_et_les_retrouve() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    let fin = |p: &Panneau, resultat| Lecture::Fin {
        generation: p.generation,
        resultat,
        bilan: None,
    };
    let refus = ErreurListe::AccesRefuse;
    b.p.lire(true, false);
    let echec = fin(&b.p, Err(refus));
    b.p.recevoir(echec);
    assert_eq!(noms(&b.p), [""; 0]);
    assert_eq!(b.p.erreur_montree(), Some(refus));
    assert!(b.demandes().is_empty());
    b.p.lire(true, false);
    b.lire();
    assert_eq!(noms(&b.p), ["rapport.txt"]);
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    assert_eq!(noms(&b.p).len(), 2);
}

#[test]
fn le_dossier_renomme_repose_la_question() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    let (ancien, nouveau) = (b.dossier(), b.dossier().with_file_name("renommé"));
    b.p.chemin_deplace(&ancien, &nouveau);
    let suivante = b.demande();
    assert_eq!(suivante.demande.dossier.as_ref(), Some(&nouveau));
    assert!(!b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true));
    // Finie, ses noms partent du dossier où qu'il soit.
    b.etage(&suivante, SousDossiers, &[r"sous\rapport.txt"], true);
    b.p.chemin_deplace(&nouveau, &ancien);
    assert!(b.demandes().is_empty());
}

#[test]
fn les_caches_changent_ce_qui_se_cherche() {
    let mut b = banc(&["rapport.txt"]);
    let cache = |nom: &str| Entree {
        attributs: recif_core::entree::attr::CACHE,
        ..trouves(&[nom]).remove(0)
    };
    crate::caches::montrer(true);
    b.p.filtrer("rap");
    let a = b.demande();
    assert!(a.demande.voir_caches);
    a.rendre(SousDossiers, 1, vec![cache(r"sous\rapport.txt")], true);
    b.recevoir();
    crate::caches::montrer(false);
    b.p.suivre_les_caches();
    assert!(!b.demande().demande.voir_caches);
    b.lire();
    assert_eq!(noms(&b.p), ["rapport.txt"]);
}
