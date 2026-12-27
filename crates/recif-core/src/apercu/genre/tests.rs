use super::*;

#[test]
fn la_table_n_a_pas_de_doublon() {
    assert_eq!(PAR_EXTENSION.len(), EXTENSIONS.len());
    assert_eq!(PAR_NOM.len(), NOMS_ENTIERS.len());
}

#[test]
fn la_table_est_en_minuscules() {
    for (cle, _) in EXTENSIONS.iter().chain(NOMS_ENTIERS) {
        assert_eq!(*cle, cle.to_lowercase(), "{cle}");
    }
}

/// La liste nomme et colore ce que l'aperçu sait montrer (R503).
#[test]
fn chaque_genre_a_sa_famille() {
    use crate::famille::{Famille, famille_de, nom_de_type};
    let extensions = EXTENSIONS
        .iter()
        .map(|&(extension, genre)| (format!("a.{extension}"), genre));
    let entiers = NOMS_ENTIERS
        .iter()
        .map(|&(nom, genre)| (nom.to_owned(), genre));
    let doubles = DOUBLES_EXTENSIONS
        .iter()
        .map(|fin| (format!("a{fin}"), Archive));
    let mut manquants = Vec::new();
    for (nom, genre) in extensions.chain(entiers).chain(doubles) {
        let famille = famille_de(&nom, false);
        let juste = match genre {
            Image | Animation | Vectoriel => famille == Famille::Image,
            Texte | Markdown | Pdf | Police | Office => famille == Famille::Document,
            Code => famille == Famille::Code,
            Video => famille == Famille::Video,
            Son => famille == Famille::Son,
            Modele3d => famille == Famille::Modele3d,
            Raccourci => famille == Famille::Executable,
            // Une bibliothèque ou un pilote ne se lance pas.
            Programme => matches!(famille, Famille::Executable | Famille::Autre),
            // Une appli et un livre sont des zip.
            Archive => matches!(
                famille,
                Famille::Archive | Famille::Executable | Famille::Document
            ),
            Autre => false,
        };
        if !juste || nom_de_type(&nom, false).is_none() {
            manquants.push(nom);
        }
    }
    assert!(manquants.is_empty(), "sans leur famille : {manquants:?}");
}

#[test]
fn les_zip_d_un_autre_nom_les_sous_titres_et_le_registre_ont_leur_genre() {
    for nom in ["a.apk", "a.jar", "a.epub", "a.cbz", "a.cbr", "a.cb7"] {
        assert_eq!(genre_de(OsStr::new(nom)), Archive, "{nom}");
    }
    assert_eq!(genre_de(OsStr::new("film.SRT")), Texte);
    assert_eq!(genre_de(OsStr::new("reglage.reg")), Code);
}
