//! Les côtés d'une fenêtre et la place de ses panneaux (R603 à R605).

use super::*;

#[test]
fn cote_autre_et_rang() {
    assert_eq!(Cote::default(), Cote::Premier);
    assert_eq!(Cote::Premier.autre(), Cote::Second);
    assert_eq!(Cote::Second.autre(), Cote::Premier);
    // Le rang d'un côté est sa place dans `TOUS` : un tableau par côté se lit par lui.
    for (i, cote) in Cote::TOUS.into_iter().enumerate() {
        assert_eq!(cote.rang(), i);
        assert_eq!(Cote::TOUS[cote.autre().rang()], cote.autre());
    }
}

/// La barre latérale jusqu'au plan 5, puis son rail (R603).
const BARRE: f32 = 212.0;
const RAIL: f32 = 56.0;

/// Une fenêtre en double, l'aperçu ouvert, sans disposition forcée.
fn demande(largeur: f32, hauteur: f32) -> Demande {
    Demande {
        largeur,
        hauteur,
        barre: BARRE,
        double: true,
        force: None,
        apercu_ouvert: true,
        bandeau: false,
    }
}

fn rect(x: f32, y: f32, largeur: f32, hauteur: f32) -> RectLogique {
    RectLogique {
        x,
        y,
        largeur,
        hauteur,
    }
}

/// Les deux panneaux d'une mise en page en double.
fn les_deux(m: &MiseEnPage) -> [PlacePanneau; 2] {
    m.panneaux.map(|p| p.expect("deux panneaux"))
}

#[test]
fn arrangement_autre() {
    assert_eq!(Arrangement::CoteACote.autre(), Arrangement::Empiles);
    assert_eq!(Arrangement::Empiles.autre(), Arrangement::CoteACote);
}

#[test]
fn en_simple_rien_ne_change() {
    for (l, h) in [
        (640.0, 400.0),
        (960.0, 1030.0),
        (1280.0, 800.0),
        (1920.0, 1030.0),
        (1080.0, 1920.0),
        (3840.0, 2080.0),
    ] {
        for apercu_ouvert in [true, false] {
            let m = mettre_en_page(&Demande {
                double: false,
                apercu_ouvert,
                ..demande(l, h)
            });
            // Ce que `fenetre.slint` calculait : la carte entre la barre latérale et le bord, sous
            // le titre, moins l'aperçu ouvert et son écart.
            let apercu = place_de_l_apercu(l, h, BARRE);
            let (a_droite, en_bas) = match apercu {
                PlaceApercu::Droite(t) if apercu_ouvert => (t + 8.0, 0.0),
                PlaceApercu::Bas(t) if apercu_ouvert => (0.0, t + 8.0),
                _ => (0.0, 0.0),
            };
            let x = BARRE + 8.0;
            assert_eq!(m.disposition, Disposition::Simple, "{l} × {h}");
            assert_eq!(m.apercu, apercu, "{l} × {h}");
            assert_eq!(m.pont, None);
            assert_eq!(
                m.panneaux,
                [
                    Some(PlacePanneau {
                        onglets: rect(x + 8.0, 0.0, l - x - 8.0, 40.0),
                        carte: rect(x, 40.0, l - x - 8.0 - a_droite, h - 48.0 - en_bas),
                    }),
                    None
                ],
                "{l} × {h}, aperçu ouvert : {apercu_ouvert}"
            );
        }
    }
}

#[test]
fn a_1920_comme_la_maquette() {
    let m = mettre_en_page(&demande(1920.0, 1030.0));
    assert_eq!(m.disposition, Disposition::Double(Arrangement::CoteACote));
    assert_eq!(m.apercu, PlaceApercu::Droite(458.0));
    let [un, deux] = les_deux(&m);
    assert_eq!(un.carte, rect(220.0, 40.0, 581.0, 982.0));
    assert_eq!(m.pont, Some(rect(801.0, 40.0, 64.0, 982.0)));
    assert_eq!(deux.carte, rect(865.0, 40.0, 581.0, 982.0));
    // La première rangée d'onglets s'arrête à son panneau, la seconde a jusqu'au bord de la
    // fenêtre : Slint y retire le coin.
    assert_eq!(un.onglets, rect(228.0, 0.0, 573.0, 40.0));
    assert_eq!(deux.onglets, rect(873.0, 0.0, 1047.0, 40.0));
}

#[test]
fn empiles_a_960_par_1030() {
    let m = mettre_en_page(&demande(960.0, 1030.0));
    assert_eq!(m.disposition, Disposition::Double(Arrangement::Empiles));
    assert_eq!(m.apercu, PlaceApercu::Droite(300.0));
    let [un, deux] = les_deux(&m);
    // 489 px chacun, dont 40 d'onglets.
    assert_eq!(un.carte, rect(220.0, 40.0, 424.0, 449.0));
    assert_eq!(m.pont, Some(rect(220.0, 489.0, 424.0, 44.0)));
    assert_eq!(deux.onglets, rect(228.0, 533.0, 416.0, 40.0));
    assert_eq!(deux.carte, rect(220.0, 573.0, 424.0, 449.0));
}

#[test]
fn la_bascule_tombe_a_1707() {
    let disposition = |l| mettre_en_page(&demande(l, 1030.0)).disposition;
    assert_eq!(
        disposition(1706.0),
        Disposition::Double(Arrangement::Empiles)
    );
    assert_eq!(
        disposition(1707.0),
        Disposition::Double(Arrangement::CoteACote)
    );
}

#[test]
fn l_apercu_cede_avant_un_panneau() {
    let m = mettre_en_page(&demande(1200.0, 500.0));
    assert_eq!(m.disposition, Disposition::Double(Arrangement::CoteACote));
    assert_eq!(m.apercu, PlaceApercu::Cachee);
    // Empilés aussi : à 660 × 820, l'aperçu à droite laisserait 124 px aux panneaux.
    let m = mettre_en_page(&demande(660.0, 820.0));
    assert_eq!(m.disposition, Disposition::Double(Arrangement::Empiles));
    assert_eq!(m.apercu, PlaceApercu::Cachee);
}

#[test]
fn trop_petite_un_seul_panneau() {
    let m = mettre_en_page(&demande(640.0, 400.0));
    assert_eq!(m.disposition, Disposition::UnSeul);
    assert!(m.panneaux[0].is_some());
    assert_eq!(m.panneaux[1], None);
    assert_eq!(m.pont, None);
}

#[test]
fn la_disposition_forcee_se_tient_si_elle_tient() {
    let forcee = |l, force| {
        mettre_en_page(&Demande {
            force: Some(force),
            ..demande(l, 1030.0)
        })
        .disposition
    };
    assert_eq!(
        forcee(1920.0, Arrangement::Empiles),
        Disposition::Double(Arrangement::Empiles)
    );
    assert_eq!(
        forcee(960.0, Arrangement::CoteACote),
        Disposition::Double(Arrangement::Empiles)
    );
}

#[test]
fn la_disposition_forcee_passe_avant_l_apercu() {
    // À 1200 × 900, l'aperçu à droite ne laisse la place que de deux panneaux empilés : demandés
    // côte à côte, ils la lui prennent, et Ctrl+F10 se voit (R647).
    let m = mettre_en_page(&demande(1200.0, 900.0));
    assert_eq!(m.disposition, Disposition::Double(Arrangement::Empiles));
    assert_ne!(m.apercu, PlaceApercu::Cachee);
    let forcee = |force, apercu_ouvert| {
        mettre_en_page(&Demande {
            force: Some(force),
            apercu_ouvert,
            ..demande(1200.0, 900.0)
        })
    };
    let m = forcee(Arrangement::CoteACote, true);
    assert_eq!(m.disposition, Disposition::Double(Arrangement::CoteACote));
    assert_eq!(m.apercu, PlaceApercu::Cachee);
    let m = forcee(Arrangement::CoteACote, false);
    assert_eq!(m.disposition, Disposition::Double(Arrangement::CoteACote));
    // Là où il tient à côté de l'aperçu, il le laisse.
    assert_ne!(
        forcee(Arrangement::Empiles, true).apercu,
        PlaceApercu::Cachee
    );
}

#[test]
fn ferme_l_apercu_garde_la_place_qu_il_prendrait() {
    let ouvert = mettre_en_page(&demande(1920.0, 1030.0));
    let ferme = mettre_en_page(&Demande {
        apercu_ouvert: false,
        ..demande(1920.0, 1030.0)
    });
    assert_eq!(ferme.apercu, ouvert.apercu);
    // Les panneaux, eux, prennent toute la largeur : (1692 − 64) / 2.
    assert_eq!(les_deux(&ferme)[0].carte.largeur, 814.0);
}

#[test]
fn rien_ne_se_chevauche_ni_ne_deborde() {
    let disjoints = |a: &RectLogique, b: &RectLogique| {
        a.x + a.largeur <= b.x
            || b.x + b.largeur <= a.x
            || a.y + a.hauteur <= b.y
            || b.y + b.hauteur <= a.y
    };
    let forces = [
        None,
        Some(Arrangement::CoteACote),
        Some(Arrangement::Empiles),
    ];
    let demandes: Vec<_> = (forces.into_iter())
        .flat_map(|f| {
            [
                (f, true, BARRE),
                (f, false, BARRE),
                (f, true, RAIL),
                (f, false, RAIL),
            ]
        })
        .collect();
    for l in (640..=3840).step_by(37).map(|l| l as f32) {
        for h in (400..=2160).step_by(41).map(|h| h as f32) {
            for &(force, apercu_ouvert, barre) in &demandes {
                let m = mettre_en_page(&Demande {
                    force,
                    apercu_ouvert,
                    barre,
                    ..demande(l, h)
                });
                let cas =
                    format!("barre {barre}, {l} × {h}, {force:?}, aperçu ouvert : {apercu_ouvert}");
                let mut rects: Vec<RectLogique> = (m.panneaux.iter().flatten())
                    .flat_map(|p| [p.onglets, p.carte])
                    .chain(m.pont)
                    .collect();
                assert!(rects.len() >= 2, "aucun panneau, {cas}");
                // Fermé, l'aperçu ne se montre pas : sa place est celle qu'il prendrait, et les
                // panneaux la couvrent.
                match m.apercu {
                    PlaceApercu::Droite(t) if apercu_ouvert => {
                        rects.push(rect(l - 8.0 - t, 40.0, t, h - 48.0));
                    }
                    PlaceApercu::Bas(t) if apercu_ouvert => {
                        rects.push(rect(barre + 8.0, h - 8.0 - t, l - barre - 16.0, t));
                    }
                    _ => {}
                }
                if !apercu_ouvert {
                    let cartes = m.panneaux.iter().flatten().map(|p| p.carte);
                    let (droite, bas) = cartes.fold((0.0, 0.0), |(d, b): (f32, f32), c| {
                        (d.max(c.x + c.largeur), b.max(c.y + c.hauteur))
                    });
                    assert_eq!((droite, bas), (l - 8.0, h - 8.0), "place perdue, {cas}");
                }
                for (i, r) in rects.iter().enumerate() {
                    assert!(r.largeur > 0.0 && r.hauteur > 0.0, "vide, {cas} : {r:?}");
                    assert!(
                        [r.x, r.y, r.largeur, r.hauteur]
                            .iter()
                            .all(|v| v.fract() == 0.0),
                        "pas entier, {cas} : {r:?}"
                    );
                    assert!(
                        r.x >= barre && r.y >= 0.0 && r.x + r.largeur <= l && r.y + r.hauteur <= h,
                        "déborde, {cas} : {r:?}"
                    );
                    for autre in &rects[i + 1..] {
                        assert!(disjoints(r, autre), "chevauche {autre:?}, {cas} : {r:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn le_point_dit_son_panneau() {
    let ferme = Demande {
        apercu_ouvert: false,
        ..demande(1920.0, 1030.0)
    };
    let page = mettre_en_page(&ferme);
    let cote = |x, y| page.cote_au_point(1.0, (x, y));
    // Les cartes : 220 à 1034, puis 1098 à 1912 ; les onglets commencent 8 px plus loin.
    assert_eq!(cote(220, 500), Some(Cote::Premier));
    assert_eq!(cote(1033, 500), Some(Cote::Premier));
    assert_eq!(cote(1098, 500), Some(Cote::Second));
    assert_eq!(cote(1106, 20), Some(Cote::Second));
    for (x, y) in [(100, 500), (1066, 500), (1104, 20), (500, 1025)] {
        assert_eq!(cote(x, y), None, "({x}, {y})");
    }
    // Le point est en pixels physiques.
    assert_eq!(page.cote_au_point(1.5, (1647, 750)), Some(Cote::Second));
    // Un seul panneau montré : aucun à désigner.
    for d in [
        Demande {
            double: false,
            ..ferme
        },
        demande(640.0, 400.0),
    ] {
        assert_eq!(mettre_en_page(&d).cote_au_point(1.0, (400, 200)), None);
    }
}

#[test]
fn le_rail_sous_1400_et_sous_1800_en_double() {
    for (largeur, double, attendue) in [
        (1399.0, false, RAIL),
        (1400.0, false, BARRE),
        (1799.0, true, RAIL),
        (1800.0, true, BARRE),
    ] {
        let vue = barre_automatique(largeur, double);
        assert_eq!(vue, attendue, "{largeur}, double : {double}");
        assert_eq!(ChoixDeBarre::default().largeur(largeur, double), vue);
    }
}

#[test]
fn ctrl_b_inverse_puis_rend_l_automatique() {
    for (largeur, autre) in [(1280.0, BARRE), (1920.0, RAIL)] {
        let mut choix = ChoixDeBarre::default();
        choix.inverser(largeur, false);
        assert_eq!(choix.largeur(largeur, false), autre, "{largeur}");
        choix.inverser(largeur, false);
        assert_eq!(choix, ChoixDeBarre::default(), "{largeur}");
    }
    // Dépliée à 1280, la barre l'est aussi, d'elle-même, à 1920 : la replier là est un choix, et la
    // déplier rend l'automatique.
    let mut choix = ChoixDeBarre::default();
    choix.inverser(1280.0, false);
    choix.inverser(1920.0, false);
    assert_eq!(choix.largeur(1920.0, false), RAIL);
    choix.inverser(1920.0, false);
    assert_eq!(choix, ChoixDeBarre::default());
}

#[test]
fn un_choix_force_tient_quand_la_fenetre_change_de_taille() {
    for (depart, attendue) in [(1280.0, BARRE), (1920.0, RAIL)] {
        let mut choix = ChoixDeBarre::default();
        choix.inverser(depart, false);
        for largeur in [640.0, 1399.0, 1400.0, 1799.0, 1800.0, 2560.0] {
            for double in [false, true] {
                let vue = choix.largeur(largeur, double);
                assert_eq!(vue, attendue, "de {depart} à {largeur}, double : {double}");
            }
        }
    }
}

/// Ce que R603 attendait du rail : côte à côte dès 1600, l'aperçu ouvert.
#[test]
fn cote_a_cote_des_1600_avec_le_rail() {
    let page = |largeur| {
        mettre_en_page(&Demande {
            barre: ChoixDeBarre::default().largeur(largeur, true),
            ..demande(largeur, 900.0)
        })
    };
    let m = page(1600.0);
    assert_eq!(m.disposition, Disposition::Double(Arrangement::CoteACote));
    assert_ne!(m.apercu, PlaceApercu::Cachee);
    assert_eq!(les_deux(&m).map(|p| p.carte.largeur), [537.0; 2]);
    let m = page(1599.0);
    assert_eq!(m.disposition, Disposition::Double(Arrangement::Empiles));
}

/// Le bandeau vient sous les panneaux sans que rien d'autre ne bouge, même dans la plus petite fenêtre qui en a deux.
#[test]
fn le_bandeau_ne_prend_que_le_bas_des_panneaux() {
    for (largeur, hauteur) in [(1920.0, 1030.0), (1000.0, 1030.0), (1000.0, 573.0)] {
        for apercu_ouvert in [false, true] {
            let sans = Demande {
                barre: RAIL,
                apercu_ouvert,
                ..demande(largeur, hauteur)
            };
            let avec = mettre_en_page(&Demande {
                bandeau: true,
                ..sans
            });
            let sans = mettre_en_page(&sans);
            assert_eq!(sans.bandeau, None);
            assert_eq!(avec.disposition, sans.disposition);
            assert_eq!((avec.pont, avec.apercu), (sans.pont, sans.apercu));
            let bandeau = avec.bandeau.expect("deux panneaux");
            let bas = |r: RectLogique| r.y + r.hauteur;
            let [(un, un_avant), (deux, deux_avant)] =
                [0, 1].map(|i| (les_deux(&avec)[i].carte, les_deux(&sans)[i].carte));
            assert_eq!(bas(deux), bandeau.y);
            assert_eq!(bas(bandeau), bas(deux_avant) + ECART);
            assert_eq!((bandeau.x, deux.y), (un.x, deux_avant.y));
            assert_eq!(bandeau.largeur, deux.x + deux.largeur - un.x);
            let empiles = avec.disposition == Disposition::Double(Arrangement::Empiles);
            let attendu = if empiles { bas(un_avant) } else { bandeau.y };
            assert_eq!(bas(un), attendu);
        }
    }
    let simple = mettre_en_page(&Demande {
        double: false,
        bandeau: true,
        ..demande(1920.0, 1030.0)
    });
    assert_eq!(simple.bandeau, None);
}
