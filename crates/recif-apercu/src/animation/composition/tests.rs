use super::*;

#[test]
fn lignes_entrelacees_remises_en_ordre() {
    // 8 lignes : 0, puis 4, puis 2 et 6, puis 1, 3, 5, 7.
    let ordre: Vec<u32> = (0..8).map(|rang| ligne_entrelacee(rang, 8)).collect();
    assert_eq!(ordre, [0, 4, 2, 6, 1, 3, 5, 7]);
    // 5 lignes : 0, 4, 2, 1, 3 ; une seule : 0.
    let ordre: Vec<u32> = (0..5).map(|rang| ligne_entrelacee(rang, 5)).collect();
    assert_eq!(ordre, [0, 4, 2, 1, 3]);
    assert_eq!(ligne_entrelacee(0, 1), 0);
    // Chaque ligne d'une image entrelacée de 1 à 40 lignes revient une fois, et une seule.
    for hauteur in 1..=40 {
        let mut lignes: Vec<u32> = (0..hauteur).map(|r| ligne_entrelacee(r, hauteur)).collect();
        lignes.sort_unstable();
        assert_eq!(lignes, (0..hauteur).collect::<Vec<_>>(), "{hauteur}");
    }
}

#[test]
fn image_qui_deborde_coupee_aux_bords_de_la_toile() {
    let rect = |x, y, largeur, hauteur| Region {
        x,
        y,
        largeur,
        hauteur,
    };
    assert_eq!(
        dans_la_toile(rect(2, 1, 10, 10), (4, 4)),
        Some(rect(2, 1, 2, 3))
    );
    assert_eq!(
        dans_la_toile(rect(0, 0, 4, 4), (4, 4)),
        Some(rect(0, 0, 4, 4))
    );
    assert_eq!(dans_la_toile(rect(4, 0, 2, 2), (4, 4)), None);
    assert_eq!(dans_la_toile(rect(0, 0, 0, 2), (4, 4)), None);

    // Une image de 3 × 1 posée en x = 2 sur une toile de 4 de large : seul son premier pixel
    // tombe dedans ; le transparent (0) laisse le fond, un indice hors palette aussi.
    let mut toile = vec![9u8; 4 * 4];
    let calque = Calque {
        rect: rect(2, 0, 3, 1),
        palette: &[0, 0, 0, 10, 20, 30],
        transparent: Some(0),
    };
    let mut zone = Zone {
        octets: &mut toile[2 * 4..],
        pas: 16,
        rect: dans_la_toile(calque.rect, (4, 1)).unwrap(),
    };
    poser_la_ligne(&mut zone, &calque, 0, &[1, 0, 1]);
    assert_eq!(toile, [9, 9, 9, 9, 9, 9, 9, 9, 10, 20, 30, 255, 9, 9, 9, 9]);
    let mut zone = Zone {
        octets: &mut toile[..],
        pas: 16,
        rect: rect(0, 0, 4, 1),
    };
    let calque = Calque {
        rect: rect(0, 0, 4, 1),
        palette: &[10, 20, 30],
        transparent: None,
    };
    poser_la_ligne(&mut zone, &calque, 0, &[0, 7, 0, 7]);
    assert_eq!(
        toile,
        [10, 20, 30, 255, 9, 9, 9, 9, 10, 20, 30, 255, 9, 9, 9, 9]
    );
}

#[test]
fn zone_copiee_effacee_puis_remise() {
    // Une toile de 3 × 2 ; la zone est sa colonne du milieu.
    let mut toile: Vec<u8> = (0..24).collect();
    let mut zone = Zone {
        octets: &mut toile[4..],
        pas: 12,
        rect: Region {
            x: 1,
            y: 0,
            largeur: 1,
            hauteur: 2,
        },
    };
    let copie = zone.copie();
    assert_eq!(copie, [4, 5, 6, 7, 16, 17, 18, 19]);
    zone.effacer();
    let effacee: Vec<u8> = (0..24)
        .map(|i| {
            if (4..8).contains(&i) || (16..20).contains(&i) {
                0
            } else {
                i
            }
        })
        .collect();
    assert_eq!(toile, effacee);
    let mut zone = Zone {
        octets: &mut toile[4..],
        pas: 12,
        rect: Region {
            x: 1,
            y: 0,
            largeur: 1,
            hauteur: 2,
        },
    };
    zone.remettre(&copie);
    assert_eq!(toile, (0..24).collect::<Vec<u8>>());
}
