//! La ligne du journal de chaque lecture (R289, R310).

use super::*;

/// La ligne du journal de la lecture de `nom`, dans le rendu (`reelle` faux) ou dans l'appli.
fn ligne(
    nom: &str,
    genre: Genre,
    quoi: Quoi,
    lu: Result<Lu, Echec>,
    duree_ms: u32,
    reelle: bool,
) -> Option<String> {
    let reponse = ReponseApercu {
        demande: demande(Path::new(r"D:\Photos").join(nom), genre, quoi),
        lu,
        infos: Vec::new(),
        duree_ms,
    };
    reponse.ligne_du_journal(reelle)
}

const CADRE: Quoi = contenu((600, 400));

/// Aucun élément n'y a ni son nom, ni son dossier, même quand son lecteur panique.
#[test]
fn aucun_element_n_est_nomme_au_journal() {
    const SECRET: &str = "secret-du-journal";
    for element in [
        format!(r"C:\$Recycle.Bin\S-1\$RABCDEF\{SECRET}.jpg"),
        format!(r"C:\{SECRET}\{SECRET}.jpg"),
    ] {
        let mut b = Banc::new(|_| Conduite::Panique);
        b.montrer(&photo(&element));
        let _ = b.debut();
        let reponse = b.reponse();
        let ligne = reponse.ligne_du_journal(false).unwrap();
        assert!(ligne.contains(r"image « C:\…\*.jpg »"), "{ligne}");
    }
    assert!(!crate::journal::essai::lignes_avec("le lecteur a paniqué").is_empty());
    crate::liaison::essais::dire_sans_fenetre(format!(
        "1 élément n'a pas pu être restauré : {} (refus-du-journal).",
        recif_core::citation::citer(SECRET)
    ));
    assert_eq!(
        crate::journal::essai::lignes_avec("refus-du-journal").len(),
        1,
        "l'avis y est, sans le nom"
    );
    assert_eq!(
        crate::journal::essai::lignes_avec(SECRET),
        Vec::<String>::new()
    );
}

#[test]
fn chaque_lecture_au_journal_du_rendu_les_lentes_seulement_en_vrai() {
    let photo = "photo de vacances.jpg";
    assert_eq!(
        ligne(photo, Genre::Image, CADRE, Ok(Lu::Rien), 42, false).as_deref(),
        Some(r"aperçu : image « D:\…\*.jpg » lue en 42 ms")
    );
    // Dans l'appli réelle, seulement au-delà de 300 ms (R289).
    assert_eq!(
        ligne(photo, Genre::Image, CADRE, Ok(Lu::Rien), 42, true),
        None
    );
    assert_eq!(
        ligne("notes.txt", Genre::Texte, CADRE, Ok(Lu::Rien), 300, true),
        None
    );
    assert_eq!(
        ligne("notes.txt", Genre::Texte, CADRE, Ok(Lu::Rien), 301, true).as_deref(),
        Some(r"aperçu : texte « D:\…\*.txt » lu en 301 ms")
    );
    // Une image trop lourde montre sa vignette de Windows (R342).
    let vignette = Lu::Vignette {
        image: SharedPixelBuffer::new(600, 400),
        cadre: (600, 400),
    };
    assert_eq!(
        ligne("immense.jpg", Genre::Image, CADRE, Ok(vignette), 840, true).as_deref(),
        Some(r"aperçu : image « D:\…\*.jpg » lue en 840 ms (trop lourde : vignette de Windows)")
    );
}

#[test]
fn ligne_du_journal_d_une_annulation_d_un_echec_et_d_un_dossier() {
    assert_eq!(
        ligne(
            "film.mp4",
            Genre::Video,
            CADRE,
            Err(Echec::Annule),
            7,
            false
        )
        .as_deref(),
        Some(r"aperçu : vidéo « D:\…\*.mp4 » annulée après 7 ms")
    );
    assert_eq!(
        ligne("vide.txt", Genre::Texte, CADRE, Err(Echec::Vide), 1, false).as_deref(),
        Some(r"aperçu : texte « D:\…\*.txt » lu en 1 ms (Fichier vide)")
    );
    assert_eq!(
        ligne(
            "Projets",
            Genre::Autre,
            Quoi::Parcours,
            Ok(Lu::Rien),
            3,
            false
        )
        .as_deref(),
        Some(r"aperçu : dossier « D:\… » lu en 3 ms")
    );
}
