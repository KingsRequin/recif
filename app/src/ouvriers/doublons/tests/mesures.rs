//! Ce que coûte une recherche, à lancer à la main : `cargo test -p recif -j 1 mesure_des_doublons -- --ignored
//! --nocapture`. Tout se fabrique dans un dossier temporaire (450 Mo environ).

use recif_core::doublons::{Exemplaire, Garder, Groupes};
use recif_core::entree::DateLocale;

use super::*;

const MO: usize = 1024 * 1024;

fn ms(quoi: &str, travail: impl FnOnce()) {
    let debut = Instant::now();
    travail();
    println!("{quoi} : {} ms", debut.elapsed().as_millis());
}

#[test]
#[ignore = "mesure, à lancer à la main"]
fn mesure_des_doublons() {
    let tmp = tempfile::tempdir().unwrap();
    let dans = |nom: String| tmp.path().join(nom);
    // 20 000 fichiers de tailles toutes différentes, 100 par dossier.
    for i in 0..20_000 {
        ecrire(&dans(format!(r"tailles\{}\{i}", i / 100)), &vec![1; i + 1]);
    }
    // 5 000 paires de 4 Kio, de même taille.
    for i in 0..10_000_usize {
        let mut contenu = vec![0; 4096];
        contenu[..8].copy_from_slice(&(i / 2).to_le_bytes());
        ecrire(&dans(format!(r"petits\{}\{i}", i / 100)), &contenu);
    }
    let gros = contenu(100 * MO, None);
    for i in 0..2 {
        ecrire(&dans(format!(r"gros\{i}")), &gros);
    }
    for tour in ["à froid pour Récif", "cache chaud"] {
        for (dossier, groupes) in [("tailles", 0), ("petits", 5_000), ("gros", 1)] {
            ms(&format!("{dossier}, {tour}"), || {
                assert_eq!(trouver(&dans(dossier.into())).0.len(), groupes);
            });
        }
    }

    // L'arrêt, du geste à la fin du fil, au milieu d'un gros fichier.
    let (demande, courante) = demande(&dans("gros".into()));
    let (dire, entendre) = mpsc::channel();
    chercher(demande, Arc::new(move |dit| drop(dire.send(dit))));
    while !matches!(entendre.recv(), Ok(DesDoublons::Lecture { faits, .. }) if faits > 0) {}
    ms("arrêt au milieu d'un fichier de 100 Mo", || {
        courante.store(2, Ordering::Release);
        // Le fil fini a lâché son retour.
        while entendre.recv().is_ok() {}
    });

    // Ce que fait l'interface, avec 100 000 groupes déjà là.
    let groupe = |i: u64| {
        let un = |numero: u64| Exemplaire {
            chemins: vec![format!(r"C:\un dossier\un autre\{i}\{numero}").into()],
            identite: (1, numero.into()),
            liens: 1,
            place: i,
            modifie: numero,
            change: numero,
            date: DateLocale::default(),
        };
        Groupe::nouveau(i * 7_919 % 100_003 + 1, vec![un(1), un(2)]).unwrap()
    };
    let mut groupes = Groupes::default();
    let lot: Vec<_> = (100_000..100_000 + envoi::LOT as u64).map(groupe).collect();
    for i in 0..100_000 {
        groupes.ajouter(groupe(i));
    }
    ms("un lot de plus parmi 100 000 groupes", || {
        for groupe in lot {
            groupes.ajouter(groupe);
        }
    });
    ms("tout cocher sauf un", || {
        groupes.cocher_sauf(Garder::Recent)
    });
    let mut copie = None;
    ms("copier pour l'ouvrier", || copie = Some(groupes.clone()));
    ms("rendre la copie", || drop(copie.take()));
    ms("compter ce qui part", || {
        assert_eq!(groupes.a_jeter().count(), 100_000 + envoi::LOT)
    });
    ms("oublier tous les groupes", || drop(groupes));
}
