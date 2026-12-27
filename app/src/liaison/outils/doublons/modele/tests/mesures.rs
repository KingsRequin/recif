//! Ce que coûte la liste au fil de l'interface, avec 100 000 groupes de trois fichiers.
//! `cargo test --release -p recif --bin recif la_liste_des_doublons_mesuree -- --ignored --nocapture`.

use std::time::Instant;

use super::*;

#[test]
#[ignore = "mesure, à lancer à la main"]
fn la_liste_des_doublons_mesuree() {
    let ms = |quoi: &str, travail: &mut dyn FnMut()| {
        let debut = Instant::now();
        travail();
        println!("{quoi} : {:.2} ms", debut.elapsed().as_secs_f64() * 1000.0);
    };
    let neuf = |i: usize| groupe(i, (i as u64 * 7_919) % 100_003 + 1, &[(1, 0); 3]);
    let modele = ModeleDesDoublons::sur(DOSSIER.into());
    modele.ajouter((0..100_000).map(neuf).collect(), true);
    modele.trier();
    let mut lots = [1, 2].map(|n| {
        let lot = n * 200_000..n * 200_000 + 200;
        lot.map(neuf).collect::<Vec<_>>()
    });
    ms("un lot de 200, la liste tenue", &mut || {
        modele.ajouter(std::mem::take(&mut lots[0]), true);
    });
    ms("un lot de 200, rangé", &mut || {
        modele.ajouter(std::mem::take(&mut lots[1]), false);
    });
    ms("ce que l'écran montre (30 lignes)", &mut || {
        for i in 150_000..150_030 {
            assert!(modele.row_data(i).is_some());
        }
    });
    let vise = Vise::de(&modele.row_data(150_001).unwrap()).unwrap();
    ms("cocher une case", &mut || {
        modele.basculer(vise);
    });
    ms("tout cocher sauf un", &mut || {
        modele.regler(Some(Garder::Ancien));
    });
    let mut copie = None;
    ms("copier pour l'ouvrier", &mut || {
        copie = Some(modele.groupes().clone());
    });
    ms("rendre la copie, sur l'ouvrier", &mut || drop(copie.take()));
    let partis: Vec<_> = (0..25_000).collect();
    let fichiers: Vec<_> = (25_000..50_000).map(|g| (g, vec![0])).collect();
    let mut contenu = None;
    ms("copier la liste", &mut || contenu = Some(modele.copie()));
    ms(
        "retirer 50 000 groupes, puis ranger, sur l'ouvrier",
        &mut || {
            let contenu = contenu.as_mut().unwrap();
            contenu.retirer(&partis, &fichiers);
            contenu.trier();
        },
    );
    ms("montrer ce qui reste", &mut || {
        contenu = Some(modele.remplacer(contenu.take().unwrap()));
        modele.trier();
    });
    ms("lâcher ce qui est parti, sur l'ouvrier", &mut || {
        drop(contenu.take());
    });
    ms("fermer, sur le fil de l'interface", &mut || {
        contenu = Some(modele.remplacer(Contenu::default()));
    });
    ms("lâcher, sur l'ouvrier", &mut || drop(contenu.take()));
}
