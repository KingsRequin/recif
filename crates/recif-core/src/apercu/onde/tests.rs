use super::*;

#[test]
fn onde_reduite_en_colonnes() {
    let rampe: Vec<f32> = (0..1000).map(|i| i as f32 / 999.0).collect();
    let onde = reduire(&rampe, 10);
    assert_eq!(onde.len(), 10);
    assert!(onde.windows(2).all(|c| c[0] < c[1]), "{onde:?}");
    // Le pic de chaque dixième : 0,1, 0,2… à une case près.
    for (i, &pic) in onde.iter().enumerate() {
        assert!(pic.abs_diff((25.5 * (i + 1) as f32) as u8) <= 2, "{onde:?}");
    }
    assert_eq!(onde[9], 255);
}

#[test]
fn silence_donne_des_zeros() {
    assert_eq!(reduire(&[0.0; 1000], 10), [0; 10]);
    assert_eq!(reduire(&[], 10), [0; 10], "aucun échantillon");
    assert!(reduire(&[1.0], 0).is_empty(), "aucune colonne");
}

#[test]
fn onde_au_fil_egale_onde_d_un_coup() {
    let bruit: Vec<f32> = (0..100_003u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 8) as f32 / (1 << 24) as f32 - 0.5)
        .zip((0..).map(|i| 1.0 + (i / 9000) as f32))
        .map(|(v, force)| v * force)
        .collect();
    let mut onde = Onde::nouvelle(400);
    for bloc in bruit.chunks(37) {
        onde.ajouter(bloc);
    }
    let au_fil = onde.finir();
    assert_eq!(au_fil, reduire(&bruit, 400));
    assert!(au_fil[0] < 40 && au_fil[399] > 200, "elle suit la force");
}

#[test]
fn le_pic_compte_des_deux_cotes_et_se_ramene_a_255() {
    assert_eq!(reduire(&[0.1, -0.2, 0.05, 0.0], 4), [128, 255, 64, 0]);
}

#[test]
fn un_son_plus_court_que_l_onde_la_remplit() {
    assert_eq!(reduire(&[1.0, 0.5], 6), [255, 255, 255, 128, 128, 128]);
}

#[test]
fn la_duree_ne_s_annonce_pas_et_ne_compte_pas() {
    // Fort sur le premier quart, quel que soit le nombre d'échantillons.
    for total in [7_001, 64_000, 1_234_567] {
        let mut onde = Onde::nouvelle(400);
        for i in 0..total {
            onde.ajouter(&[if i < total / 4 { 1.0 } else { 0.25 }]);
        }
        let onde = onde.finir();
        assert_eq!((onde[0], onde[98]), (255, 255), "{total}");
        assert_eq!((onde[101], onde[399]), (64, 64), "{total}");
    }
}

#[test]
fn un_echantillon_impossible_ne_compte_pas() {
    let onde = reduire(&[f32::NAN, 0.5, f32::INFINITY, 1.0], 4);
    assert_eq!(onde, [0, 128, 0, 255]);
}
