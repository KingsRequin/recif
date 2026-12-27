//! Le parcours seul, sur de vrais dossiers temporaires.

use std::cell::RefCell;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use recif_core::famille::Famille;
use recif_core::requete::Recherche;
use recif_core::tri::Tri;
use recif_sys::essais::jonction;

use super::*;

fn demande(texte: &str, dossier: &Path) -> DemandeRecherche {
    DemandeRecherche {
        onglet: 1,
        fil: 1,
        generation: 1,
        insister: false,
        courante: Arc::new(AtomicU64::new(1)),
        recherche: Recherche {
            texte: texte.into(),
            ..Recherche::default()
        },
        dossier: Some(dossier.to_path_buf()),
        voir_caches: false,
        tri: Tri::default(),
    }
}

/// Ce que rend le parcours de `demande`, comme si son dossier était `reel` : ses éléments, puis sa fin.
fn parcours(
    demande: &DemandeRecherche,
    reel: &str,
    bornes: Bornes,
) -> (Vec<Entree>, BilanDuParcours) {
    let (trouves, fin) = (RefCell::new(Vec::new()), Cell::new(None));
    parcourir(
        demande,
        Some(Path::new(reel)),
        bornes,
        &|| true,
        &|t| match t {
            Trouvailles::Lot { entrees, .. } => trouves.borrow_mut().extend(entrees),
            Trouvailles::Parcouru { bilan, .. } => fin.set(Some(bilan)),
            autre => panic!("{autre:?}"),
        },
    )
    .unwrap();
    (trouves.into_inner(), fin.take().expect("une fin"))
}

fn remplir(racine: &Path, fichiers: &[&str]) {
    for fichier in fichiers {
        let chemin = racine.join(fichier);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, "x").unwrap();
    }
}

fn noms(entrees: &[Entree]) -> Vec<&str> {
    let mut noms: Vec<_> = entrees.iter().map(|e| e.nom.to_str().unwrap()).collect();
    noms.sort_unstable();
    noms
}

#[test]
fn chaque_element_a_son_etage_et_passe_le_meme_motif() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(
        tmp.path(),
        &[
            "note.txt",
            r"a\note.txt",
            r"a\Nöte du 5.png",
            r"a\autre.txt",
            r"a\node_modules\note.js",
            r"$Recycle.Bin\note.txt",
        ],
    );
    // Un lien se montre, sans qu'on le suive.
    jonction(&tmp.path().join(r"a\note liée"), tmp.path());
    let (trouves, bilan) = parcours(&demande("note", tmp.path()), r"D:\essai", BORNES);
    let endroit = |nom: &str| trouves.iter().find(|e| e.nom == nom).map(|e| e.endroit);
    assert_eq!(
        noms(&trouves),
        [
            r"a\Nöte du 5.png",
            r"a\node_modules\note.js",
            r"a\note liée",
            r"a\note.txt"
        ]
    );
    assert_eq!(endroit(r"a\note.txt"), Some(Endroit::SousDossiers));
    assert_eq!(endroit(r"a\node_modules\note.js"), Some(Endroit::Technique));
    assert_eq!(bilan, BilanDuParcours::default());

    // Un dossier technique n'a qu'un étage ; un filtre vaut comme chez Everything.
    let mut images = demande("", tmp.path());
    images.recherche.filtres.basculer(Famille::Image);
    let (trouves, _) = parcours(&images, r"D:\projet\target", BORNES);
    assert_eq!(noms(&trouves), [r"a\Nöte du 5.png"]);
    let (trouves, _) = parcours(&demande("js", tmp.path()), r"D:\projet\target", BORNES);
    assert_eq!(trouves[0].endroit, Endroit::SousDossiers);
}

#[test]
fn le_parcours_s_arrete_a_ses_bornes_et_le_dit() {
    let tmp = tempfile::tempdir().unwrap();
    // « AppData » vient avant « z » par le nom, mais ne prend rien à la limite.
    remplir(
        tmp.path(),
        &[
            r"AppData\1.txt",
            r"AppData\2.txt",
            r"z\1.txt",
            r"z\2.txt",
            r"z\3.txt",
        ],
    );
    let demande = demande("txt", tmp.path());
    let borner = |resultats, regardes| {
        let bornes = Bornes {
            resultats,
            regardes,
        };
        let (trouves, bilan) = parcours(&demande, r"D:\essai", bornes);
        (noms(&trouves).join(" "), bilan.arret)
    };
    let trois = r"z\1.txt z\2.txt z\3.txt";
    assert_eq!(borner(100, 5), (trois.into(), Some(Arret::Regardes(5))));
    assert_eq!(borner(3, 100), (trois.into(), Some(Arret::Resultats)));
    // Juste ce qu'il y a.
    assert_eq!(borner(5, 7).1, None);
}

#[test]
fn perime_le_parcours_se_tait_et_n_entre_plus_nulle_part() {
    let tmp = tempfile::tempdir().unwrap();
    let fichiers: Vec<String> = (0..50).map(|i| format!(r"{i}\note.txt")).collect();
    remplir(
        tmp.path(),
        &fichiers.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let (lots, apres) = (Cell::new(0), Cell::new(0));
    let a_jour = || {
        let a_jour = lots.get() == 0;
        apres.set(apres.get() + usize::from(!a_jour));
        a_jour
    };
    parcourir(&demande("note", tmp.path()), None, BORNES, &a_jour, &|t| {
        assert!(matches!(t, Trouvailles::Lot { .. }), "{t:?}");
        lots.set(lots.get() + 1);
    })
    .unwrap();
    // Le premier lot part tout de suite ; puis un regard arrête la lecture, un autre tait la fin.
    assert_eq!((lots.get(), apres.get()), (1, 2));
}
