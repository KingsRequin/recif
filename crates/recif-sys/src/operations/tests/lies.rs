//! Windows lie « page.html » et le dossier « page_files » : ce qu'on fait à l'un, il le fait à l'autre. Récif, lui, ne touche
//! qu'à ce qui est choisi.

use super::*;

/// La page et son dossier, dans « a ».
fn page() -> (Essai, PathBuf, PathBuf) {
    let t = essai();
    let page = t.fichier(r"a\page.html", "<html>");
    t.fichier(r"a\page_files\image.png", "image");
    t.dossier("b");
    let dossier = t.chemin(r"a\page_files");
    (t, page, dossier)
}

fn deplacer(t: &Essai, sources: Vec<PathBuf>) -> Bilan {
    let dossier = t.chemin("b");
    t.faire(Demande::Deplacer { sources, dossier })
}

fn defaire(t: &Essai, bilan: &Bilan) -> Bilan {
    let faite = bilan.faite.as_ref().unwrap();
    t.faire(Demande::Inverse(inverse(faite)))
}

fn les_deux() -> BTreeSet<OsString> {
    ensemble(["page.html", "page_files"])
}

#[test]
fn une_page_deplacee_laisse_son_dossier_et_revient() {
    let (t, page, _) = page();
    let bilan = deplacer(&t, vec![page]);
    assert_eq!(noms(&t.chemin("a")), ensemble(["page_files"]), "{bilan:?}");
    assert_eq!(noms(&t.chemin("b")), ensemble(["page.html"]));
    assert_eq!(defaire(&t, &bilan).erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin("a")), les_deux());
    assert!(t.chemin(r"a\page_files\image.png").exists());
}

/// Un dossier « page_files » déjà à l'arrivée n'est pas à la page : son retour ne l'emmène pas.
#[test]
fn le_retour_d_une_page_n_emporte_rien_d_autre() {
    let (t, page, dossier) = page();
    fs::remove_dir_all(&dossier).unwrap();
    let bilan = deplacer(&t, vec![page]);
    t.fichier(r"b\page_files\autre.png", "autre");
    assert_eq!(defaire(&t, &bilan).erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin("a")), ensemble(["page.html"]));
    assert_eq!(noms(&t.chemin("b")), ensemble(["page_files"]));
}

#[test]
fn un_dossier_de_page_part_sans_elle() {
    let (t, _, dossier) = page();
    let bilan = deplacer(&t, vec![dossier]);
    assert_eq!(noms(&t.chemin("a")), ensemble(["page.html"]), "{bilan:?}");
    assert_eq!(defaire(&t, &bilan).erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin("a")), les_deux());
}

#[test]
fn une_page_copiee_se_copie_seule() {
    let (t, page, _) = page();
    let bilan = t.faire(copier(vec![page], &t.chemin("b")));
    assert_eq!(noms(&t.chemin("b")), ensemble(["page.html"]), "{bilan:?}");
    let copies = vec![t.chemin(r"b\page.html")];
    assert_eq!(bilan.faite, Some(Faite::Copie { copies }));
}

#[test]
fn une_page_renommee_ne_renomme_qu_elle() {
    let (t, page, _) = page();
    let bilan = t.faire(Demande::Renommer {
        chemin: page,
        nom: "autre.html".into(),
    });
    let voulus = ensemble(["autre.html", "page_files"]);
    assert_eq!(noms(&t.chemin("a")), voulus, "{bilan:?}");
    assert_eq!(defaire(&t, &bilan).erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin("a")), les_deux());
}

#[test]
fn une_page_effacee_laisse_son_dossier() {
    for page_choisie in [true, false] {
        let (t, page, dossier) = page();
        let (choisi, reste) = match page_choisie {
            true => (page, "page_files"),
            false => (dossier, "page.html"),
        };
        let bilan = t.faire(Demande::Supprimer {
            cibles: vec![choisi],
        });
        assert_eq!(noms(&t.chemin("a")), ensemble([reste]), "{bilan:?}");
    }
}

/// Choisis ensemble, dans un ordre ou l'autre, chacun se fait une fois, et tout revient.
#[test]
fn une_page_et_son_dossier_choisis_ensemble_vont_et_reviennent() {
    for a_l_envers in [false, true] {
        let (t, page, dossier) = page();
        let mut sources = vec![page, dossier];
        if a_l_envers {
            sources.reverse();
        }
        let bilan = t.faire(copier(sources.clone(), &t.chemin("b")));
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        assert_eq!(noms(&t.chemin("b")), les_deux(), "{bilan:?}");
        fs::remove_dir_all(t.dossier("b")).unwrap();
        t.dossier("b");

        let bilan = deplacer(&t, sources.clone());
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        assert_eq!(noms(&t.chemin("b")), les_deux(), "{bilan:?}");
        assert!(noms(&t.chemin("a")).is_empty());
        assert_eq!(defaire(&t, &bilan).erreurs, Vec::<String>::new());
        assert_eq!(noms(&t.chemin("a")), les_deux());
        assert!(t.chemin(r"a\page_files\image.png").exists());

        let bilan = t.faire(Demande::Supprimer { cibles: sources });
        assert_eq!(bilan.erreurs, Vec::<String>::new());
        assert!(noms(&t.chemin("a")).is_empty());
    }
}
