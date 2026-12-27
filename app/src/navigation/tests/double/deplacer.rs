//! Un onglet qui change de rang ou de panneau : le même, sans relecture.

use super::*;

/// Le dossier de chaque onglet de ce côté, et le rang de celui qui se montre.
fn rangee(b: &Banc, cote: Cote) -> (Vec<String>, usize) {
    let rangee = b.nav.rangee(cote).unwrap();
    let nom = |p: &Panneau| nom_du_dossier(&p.emplacement());
    (rangee.panneaux().map(nom).collect(), rangee.onglet_actif())
}

fn attendue(dossiers: &[&str], montre: usize) -> (Vec<String>, usize) {
    (dossiers.iter().map(|d| (*d).to_owned()).collect(), montre)
}

/// `a`, `b`, `c` à gauche, `c` montré ; `d` à droite, qui est l'actif.
fn banc_de_quatre() -> Banc {
    let mut b = banc(&[
        ("a", &["a.txt"]),
        ("b", &["1.txt", "2.txt"]),
        ("c", &[]),
        ("d", &[]),
    ]);
    for dossier in ["b", "c"] {
        b.nav.nouvel_onglet_sur(&b.racine.join(dossier));
    }
    b.en_double_sur("d");
    b
}

#[test]
fn un_onglet_change_de_rang_dans_sa_rangee() {
    let mut b = banc_de_quatre();
    let montre = b.nav.rangee(Cote::Premier).unwrap().numero_onglet();
    // Lâché avant l'onglet de ce rang ; au bout, leur nombre.
    for (de, vers, attendus, actif) in [
        (0, 2, ["b", "a", "c"], 2),
        (2, 0, ["c", "b", "a"], 0),
        (0, 3, ["b", "a", "c"], 2),
        // Juste avant ou après lui-même : il ne bouge pas.
        (1, 1, ["b", "a", "c"], 2),
        (1, 2, ["b", "a", "c"], 2),
    ] {
        let ferme = (b.nav).deplacer_onglet((Cote::Premier, de), (Cote::Premier, vers));
        assert!(!ferme);
        assert_eq!(rangee(&b, Cote::Premier), attendue(&attendus, actif));
        let premier = b.nav.rangee(Cote::Premier).unwrap();
        assert_eq!(
            premier.numero_onglet(),
            montre,
            "le montré se montre toujours"
        );
    }
    assert_eq!(b.nav.actif(), Cote::Premier, "le panneau du geste");
    assert!(!b.nav.tous_les_panneaux().any(Panneau::lit_encore));
}

#[test]
fn d_un_panneau_a_l_autre_l_onglet_n_est_pas_relu() {
    let mut b = banc_de_quatre();
    b.nav.activer_cote(Cote::Premier);
    b.nav.activer_onglet(1);
    b.nav.cliquer(1, Modificateurs::default());
    let numero = b.nav.numero_onglet();
    let generation = b.nav.panneau().generation;

    let ferme = (b.nav).deplacer_onglet((Cote::Premier, 1), (Cote::Second, 0));
    assert!(!ferme);
    assert_eq!(rangee(&b, Cote::Premier), attendue(&["a", "c"], 1));
    assert_eq!(rangee(&b, Cote::Second), attendue(&["b", "d"], 0));
    assert_eq!(b.nav.actif(), Cote::Second);
    assert_eq!(b.nav.numero_onglet(), numero, "le même onglet");
    assert_eq!(b.nav.segments().last().unwrap().lieu.chemin, b.t("b"));
    assert!(!b.nav.panneau().lit_encore());
    assert_eq!(
        b.nav.panneau().generation,
        generation,
        "aucune lecture neuve"
    );
    assert!(b.est_choisi(Cote::Second, "2.txt"));
    // Un onglet qui n'existe pas ne va nulle part.
    assert!(!b.nav.deplacer_onglet((Cote::Premier, 9), (Cote::Second, 0)));
    assert_eq!(rangee(&b, Cote::Second), attendue(&["b", "d"], 0));
}

#[test]
fn une_lecture_en_cours_suit_l_onglet_en_face() {
    let mut b = banc_de_quatre();
    b.nav.activer_cote(Cote::Premier);
    b.nav.aller(&b.racine.join("b"));
    // Il part en face avant que son dossier ne soit lu : la réponse le retrouve.
    b.nav.deplacer_onglet((Cote::Premier, 2), (Cote::Second, 1));
    b.finir();
    assert_eq!(b.noms(Cote::Second), ["1.txt", "2.txt"]);
    assert_eq!(rangee(&b, Cote::Second), attendue(&["d", "b"], 1));
}

#[test]
fn le_seul_onglet_d_un_panneau_parti_en_face_ferme_ce_panneau() {
    // Celui de droite va à gauche.
    let mut b = banc_de_quatre();
    let numero = b.nav.numero_onglet();
    assert!(b.nav.deplacer_onglet((Cote::Second, 0), (Cote::Premier, 1)));
    assert!(!b.nav.double());
    assert_eq!(
        rangee(&b, Cote::Premier),
        attendue(&["a", "d", "b", "c"], 1)
    );
    assert_eq!(b.nav.numero_onglet(), numero);
    assert!(!b.nav.panneau().lit_encore());

    // Celui de gauche va à droite : ce qui était à droite prend toute la place.
    let mut b = banc(&[("a", &["a.txt"]), ("b", &["b.txt"])]);
    b.en_double_sur("b");
    b.nav.nouvel_onglet();
    b.finir();
    assert!(b.nav.deplacer_onglet((Cote::Premier, 0), (Cote::Second, 2)));
    assert!(!b.nav.double());
    assert_eq!(b.nav.actif(), Cote::Premier);
    assert_eq!(rangee(&b, Cote::Premier), attendue(&["b", "b", "a"], 2));
    assert_eq!(b.noms(Cote::Premier), ["a.txt"], "sans relire");
    // F10 rouvre un second panneau, neuf.
    b.nav.ouvrir_le_second();
    assert_eq!(rangee(&b, Cote::Second), attendue(&["a"], 0));
    b.finir();
}
