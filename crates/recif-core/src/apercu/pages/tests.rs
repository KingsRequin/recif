use super::*;

const PORTRAIT: (f32, f32) = (595.0, 842.0);

/// Quatre pages : A4, paysage, ticket, A4, dans 608 px : 600 px de large sans la poignée.
fn melange() -> Pile {
    Pile::poser(
        &[PORTRAIT, (842.0, 595.0), (100.0, 300.0), PORTRAIT],
        608.0,
        1.0,
    )
}

#[test]
fn chaque_page_garde_sa_proportion() {
    let pile = melange();
    let tailles: Vec<(u32, u32)> = (0..4).map(|n| pile.page(n).unwrap().taille).collect();
    assert_eq!(tailles, [(600, 849), (600, 424), (600, 1800), (600, 849)]);
    let hauts: Vec<u64> = (0..4).map(|n| pile.page(n).unwrap().haut).collect();
    assert_eq!(hauts, [0, 861, 1297, 3109], "12 px entre deux pages");
    assert_eq!(pile.hauteur(), 3958);
    assert_eq!(pile.page(4), None);
}

#[test]
fn une_page_prend_les_pixels_de_l_ecran() {
    // À 1,5, la même place a 1,5 fois plus de pixels, l'écart aussi.
    let pile = Pile::poser(&[PORTRAIT, PORTRAIT], 608.0, 1.5);
    assert_eq!(pile.page(0).unwrap().taille, (900, 1274));
    assert_eq!(pile.page(1).unwrap().haut, 1274 + 18);
}

#[test]
fn une_page_ne_s_elargit_pas_sans_fin() {
    let page = |media, taille| {
        let pile = Pile::poser(&[taille], media, 1.0);
        pile.page(0).unwrap()
    };
    let large = page(3000.0, PORTRAIT);
    assert_eq!((large.taille.0, large.x), (1200, 896), "au milieu");
    // Un rouleau sans fin tient dans ses bornes, à sa proportion.
    let rouleau = page(3000.0, (100.0, 100_000.0)).taille;
    assert_eq!(rouleau, (16, 16_000));
    let grande = Pile::poser(&[(100.0, 300.0)], 3000.0, 3.0);
    let (l, h) = grande.page(0).unwrap().taille;
    assert!(l * h <= 12_000_000 && h.abs_diff(3 * l) <= 1, "{l} × {h}");
    // Un trait garde un pixel, une taille absurde vaut une A4.
    assert_eq!(page(608.0, (10_000.0, 1.0)).taille, (600, 1));
    for absurde in [(0.0, 10.0), (f32::NAN, 10.0), (10.0, f32::INFINITY)] {
        assert_eq!(page(608.0, absurde).taille, (600, 849));
    }
}

#[test]
fn les_pages_qui_se_voient() {
    let pile = melange();
    assert_eq!(pile.visibles(0.0, 500), Some((0, 0)));
    assert_eq!(pile.visibles(0.0, 861), Some((0, 0)), "l'écart seul");
    assert_eq!(pile.visibles(0.0, 862), Some((0, 1)));
    assert_eq!(pile.visibles(849.0, 1000), Some((1, 2)));
    assert_eq!(pile.visibles(3458.0, 500), Some((3, 3)));
    assert_eq!(Pile::default().visibles(0.0, 500), None);
}

#[test]
fn le_defilement_s_arrete_aux_bouts() {
    let pile = melange();
    let defile = |ancre, pas| pile.defiler(ancre, pas, 500);
    let haut = |ancre| pile.defilement(ancre, 500);
    let depart = Ancre::default();
    assert_eq!(haut(defile(depart, -200.0)), 0.0);
    assert_eq!(haut(defile(depart, 200.0)), 200.0);
    assert_eq!(haut(defile(defile(depart, 200.0), 0.25)), 200.25);
    let fin = defile(depart, 1e9);
    assert_eq!(haut(fin), 3458.0);
    assert_eq!(haut(defile(fin, -58.0)), 3400.0, "de la fin, aussitôt");
    // Tout tient dans la vue : rien ne défile.
    assert_eq!(pile.defiler(depart, 200.0, 5000), depart);
    assert_eq!(Pile::default().defiler(depart, 200.0, 500), depart);
}

#[test]
fn la_page_vue_reste_quand_la_largeur_change() {
    let pages = [PORTRAIT, (842.0, 595.0), PORTRAIT, PORTRAIT];
    let (etroite, large) = (
        Pile::poser(&pages, 308.0, 1.0),
        Pile::poser(&pages, 1208.0, 1.0),
    );
    // Au tiers de la page 2.
    let page = etroite.page(2).unwrap();
    let ancre = etroite.defiler(
        Ancre::default(),
        page.haut as f64 + f64::from(page.taille.1) / 3.0,
        200,
    );
    let page = large.page(2).unwrap();
    let attendu = page.haut as f64 + f64::from(page.taille.1) / 3.0;
    assert!((large.defilement(ancre, 200) - attendu).abs() < 0.001);
    // Un aller et retour par une vue où la fin l'arrête ne la perd pas.
    let haute = large.defilement(ancre, 100_000);
    assert_eq!(haute, 0.0);
    assert!((large.defilement(ancre, 200) - attendu).abs() < 0.001);
    // Un document raccourci montre sa fin.
    let court = Pile::poser(&pages[..1], 1208.0, 1.0);
    assert_eq!(court.defilement(ancre, 200), court.hauteur() as f64 - 200.0);
}

#[test]
fn pages_passees_en_ordre_inverse() {
    let rien = |_| false;
    assert_eq!(pages_a_demander(0, 2, rien, 0), [2, 1, 0]);
    assert_eq!(pages_a_demander(0, 2, rien, 2), [0]);
    assert_eq!(pages_a_demander(0, 9, |n| n < 2, 0), [4, 3, 2]);
    assert_eq!(pages_a_demander(0, 9, rien, 3), [0_u32; 0]);
    assert_eq!(pages_a_demander(0, 2, |_| true, 0), [0_u32; 0]);
}

#[test]
fn la_page_la_plus_loin_se_lache_d_abord() {
    let rendues: Vec<(u32, usize)> = (0..10).map(|n| (n, 10)).collect();
    assert_eq!(pages_a_lacher(&rendues, (4, 5), 100), [0_u32; 0]);
    assert_eq!(pages_a_lacher(&rendues, (4, 5), 70), [9, 0, 8]);
    // Celles qui se voient restent, même au-delà du budget.
    let lachees = pages_a_lacher(&rendues, (4, 5), 0);
    assert_eq!(lachees.len(), 8);
    assert!(!lachees.contains(&4) && !lachees.contains(&5));
}
