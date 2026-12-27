//! Ce qui n'arrive pas, ou pas tel quel, se dit ; le reste arrive.

use std::time::Instant;

use super::*;

/// Le dossier où ce banc écrit, tant que la copie dure.
pub(super) fn en_cours(banc: &Banc) -> Option<PathBuf> {
    let entrees = fs::read_dir(banc.arrivee()).unwrap();
    let noms = entrees.map(|e| e.unwrap().path());
    let provisoire = |chemin: &PathBuf| {
        let nom = chemin.file_name().unwrap();
        recif_core::extraction::est_un_provisoire(nom)
    };
    noms.into_iter().find(provisoire).map(|p| p.join("contenu"))
}

/// Un antivirus retire un fichier, dans un dossier ou seul, après qu'il s'est écrit : il est dit manquant, et le reste arrive.
#[test]
fn un_fichier_retire_avant_la_mise_en_place_se_dit() {
    let mut banc = Banc::new();
    banc.pour_deplacer = true;
    banc.fichier("d/x", "x");
    banc.fichier("d/y", "y");
    banc.fichier("a", "a");
    banc.fichier("b", "b");
    let bilan = banc.mener(&["d", "a", "b"], &GRANDE, &|_| {
        let Some(contenu) = en_cours(&banc) else {
            return;
        };
        if contenu.join("b").exists() {
            let _ = fs::remove_file(contenu.join("a"));
        }
        if contenu.join(r"d\x").exists() && contenu.join(r"d\y").exists() {
            fs::remove_file(contenu.join(r"d\x")).unwrap();
        }
    });
    let attendu = [("b", Some("b")), ("d", None), (r"d\y", Some("y"))];
    assert_eq!(banc.arrives(), arbre(&attendu), "{bilan:?}");
    let dit = distant(&bilan);
    assert_eq!((dit.rates, dit.incomplets), (2, 1), "{bilan:?}");
    let mut vus: Vec<_> = dit
        .originaux
        .iter()
        .map(|o| o.original.chemin.affiche())
        .collect();
    vus.sort();
    assert_eq!(vus, ["/srv/b", "/srv/d/y"]);
}

/// Un sous-dossier que Windows ne crée pas n'arrête pas les autres.
#[test]
fn un_sous_dossier_qui_ne_se_cree_pas_n_arrete_rien() {
    let banc = Banc::new();
    banc.fichier("d/e/x", "x");
    banc.fichier("f/y", "y");
    let ote = Cell::new(false);
    let bilan = banc.mener(&["d", "f"], &GRANDE, &|_| {
        if let Some(contenu) = en_cours(&banc)
            && !ote.get()
            && contenu.join("f").exists()
        {
            fs::remove_dir(contenu.join("d")).unwrap();
            ote.set(true);
        }
    });
    assert!(ote.get());
    let attendu = [("f", None), (r"f\y", Some("y"))];
    assert_eq!(banc.arrives(), arbre(&attendu), "{bilan:?}");
    // `d` et `d/e`.
    assert_eq!(distant(&bilan).dossiers_rates, 2);
}

#[test]
fn un_dossier_garde_sa_date() {
    let banc = Banc::new();
    banc.fichier("d/e/x", "x");
    banc.rapporter(&["d"]);
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(DATE as u64);
    for nom in ["d", r"d\e"] {
        let vu = fs::metadata(banc.arrivee().join(nom)).unwrap();
        assert_eq!(vu.modified().unwrap(), date, "{nom}");
    }
}

#[test]
fn les_noms_d_un_dossier_se_forcent_sur_le_disque() {
    let banc = Banc::new();
    banc.poser("a", "a");
    crate::exterieur::distants::forcage::forcer_le_dossier(&banc.arrivee()).unwrap();
}

/// `cargo test --release -p recif --bin recif mesure_de_l_ecriture_forcee -- --ignored --nocapture` ; `TMP` choisit le disque.
#[test]
#[ignore = "mesure, à lancer à la main"]
fn mesure_de_l_ecriture_forcee() {
    let octets = vec![7_u8; 20 << 10];
    let ecrire = |dossier: &Path, force: bool| {
        for i in 0..1000 {
            let mut fichier = fs::File::create_new(dossier.join(i.to_string())).unwrap();
            std::io::Write::write_all(&mut fichier, &octets).unwrap();
            if force {
                fichier.sync_all().unwrap();
            }
        }
    };
    let ouvrir = |chemin: PathBuf| fs::File::options().write(true).open(chemin).unwrap();
    for tour in 0..3 {
        let [sans, un_a_un, par_lot] = [(); 3].map(|()| tempfile::tempdir().unwrap());
        let debut = Instant::now();
        ecrire(sans.path(), false);
        let duree_sans = debut.elapsed();
        let debut = Instant::now();
        ecrire(un_a_un.path(), true);
        let duree_un_a_un = debut.elapsed();
        let debut = Instant::now();
        ecrire(par_lot.path(), false);
        std::thread::scope(|fils| {
            for fil in 0..8 {
                let dossier = par_lot.path();
                fils.spawn(move || {
                    for i in (fil..1000).step_by(8) {
                        ouvrir(dossier.join(i.to_string())).sync_all().unwrap();
                    }
                });
            }
        });
        println!(
            "MESURE {tour} : sans {duree_sans:?}, un à un {duree_un_a_un:?}, par lot de 8 fils {:?}",
            debut.elapsed()
        );
    }
}

/// La copie entière de 1 000 petits fichiers, forçage compris : `TMP` choisit le disque.
#[test]
#[ignore = "mesure, à lancer à la main"]
fn mesure_d_une_copie_de_mille_fichiers() {
    let banc = Banc::new();
    for i in 0..1000 {
        banc.fichier(&format!("d/{i}"), &"x".repeat(20 << 10));
    }
    let debut = Instant::now();
    let bilan = banc.rapporter(&["d"]);
    println!("MESURE copie de 1000 fichiers : {:?}", debut.elapsed());
    assert!(distant(&bilan).est_sans_defaut());
}

/// Peu de noms, mais énormes : les listes de travail les portent plusieurs fois.
#[test]
fn des_noms_enormes_ne_remplissent_pas_la_memoire() {
    let banc = Banc::new();
    for i in 0..28 {
        let nom = format!("/srv/d/{i}{}", "x".repeat(1 << 20));
        banc.faux.fichier(&banc.hote, nom, "x");
    }
    let bilan = banc.rapporter(&["d"]);
    assert_eq!(banc.arrives(), BTreeMap::new());
    assert!(bilan.erreurs[0].contains("trop d'éléments"));
}
