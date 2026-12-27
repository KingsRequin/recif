//! La liste d'une archive dans l'aperçu (R281, dessin E) : elle défile à la molette dans le
//! panneau et en grand, son résumé en place ; une relecture garde la place, une autre archive
//! repart du haut, une seule lecture quelle que soit la vue, et rien n'est extrait.

use super::texte::{Dossier, ECHAP, ESPACE, MOLETTE, choisir, defile, lectures, zone};
use super::*;

/// À 1920 × 1030, la liste (quatre lignes d'infos), sous son résumé et sans sa poignée : haut,
/// bas, gauche, droite.
const PANNEAU: (u32, u32, u32, u32) = (125, 840, 1391, 1889);
/// Celle de la vue en grand, de même.
const EN_GRAND: (u32, u32, u32, u32) = (64, 1014, 64, 1848);
/// Le résumé, dans le panneau.
const RESUME: (u32, u32, u32, u32) = (101, 118, 1391, 1889);

/// Un tar de `nombre` fichiers, « mot 1.txt », « mot 2.txt »…, de tailles différentes.
fn tar(mot: &str, nombre: usize) -> Vec<u8> {
    let mut archive = tar::Builder::new(Vec::new());
    for n in 1..=nombre {
        let mut entete = tar::Header::new_gnu();
        entete.set_size(n as u64);
        let nom = format!("{mot} {n}.txt");
        archive
            .append_data(&mut entete, nom, &vec![b'x'; n][..])
            .unwrap();
    }
    archive.into_inner().unwrap()
}

#[test]
fn une_archive_defile_a_la_molette_dans_le_panneau_et_en_grand() {
    let dossier = Dossier::nouveau(&[("a.tar", tar("fichier", 200))]);
    let choix = choisir("a.tar");
    let (haut, _) = dossier.rendre(&[&choix]);
    let (bas, _) = dossier.rendre(&[&choix, MOLETTE]);
    assert!(defile(&haut, &bas, PANNEAU), "dans le panneau");
    assert!(
        zone(&haut, RESUME) == zone(&bas, RESUME),
        "le résumé reste en haut"
    );
    let encre = bandes(&haut, (RESUME.2, RESUME.3), (RESUME.0, RESUME.1));
    assert!(!encre.is_empty(), "un résumé");
    let (haut, _) = dossier.rendre(&[&choix, ESPACE]);
    let (bas, _) = dossier.rendre(&[&choix, ESPACE, MOLETTE]);
    assert!(defile(&haut, &bas, EN_GRAND), "en grand");
}

#[test]
fn une_archive_ne_se_lit_qu_une_fois() {
    let dossier = Dossier::nouveau(&[("a.tar", tar("fichier", 200))]);
    let (_, journal) = dossier.rendre(&[
        &choisir("a.tar"),
        ESPACE,
        "{ taille = [1500, 900] }",
        ECHAP,
        "{ taille = [1920, 1030] }",
    ]);
    assert_eq!(lectures(&journal, "a.tar"), 1, "{journal}");
}

#[test]
fn une_archive_modifiee_se_relit_a_la_meme_place() {
    let dossier = Dossier::nouveau(&[
        ("a.tar", tar("fichier", 200)),
        ("b.tar", tar("autre version", 210)),
    ]);
    let remplace = "{ remplace = ['a.tar', 'b.tar'] }";
    let (image, journal) = dossier.rendre(&[&choisir("a.tar"), MOLETTE, remplace]);
    assert_eq!(lectures(&journal, "a.tar"), 2, "{journal}");
    let (attendue, _) = dossier.rendre(&[&choisir("b.tar"), MOLETTE]);
    assert!(
        zone(&image, PANNEAU) == zone(&attendue, PANNEAU),
        "le nouveau contenu, défilé comme avant"
    );
    let (haut, _) = dossier.rendre(&[&choisir("b.tar")]);
    assert!(defile(&haut, &image, PANNEAU), "et pas depuis le haut");
}

#[test]
fn une_autre_archive_repart_du_haut() {
    let dossier = Dossier::nouveau(&[
        ("a.tar", tar("fichier", 200)),
        ("b.tar", tar("fichier", 199)),
    ]);
    let (image, _) = dossier.rendre(&[&choisir("a.tar"), MOLETTE, &choisir("b.tar")]);
    let (directe, _) = dossier.rendre(&[&choisir("b.tar")]);
    assert!(zone(&image, PANNEAU) == zone(&directe, PANNEAU));
    let encre = bandes(&image, (PANNEAU.2, PANNEAU.3), (PANNEAU.0, PANNEAU.1));
    assert!(encre.len() > 20, "des lignes : {}", encre.len());
}

/// Un chemin trop long abrège son dossier, pas son nom (R412) ; un nom trop long à lui seul garde
/// son extension. Dans le panneau comme en grand, et sans bouger sous la molette.
#[test]
fn un_chemin_trop_long_garde_son_nom() {
    // Le texte des lignes, sans leur pictogramme.
    let textes = [
        (PANNEAU.0, PANNEAU.1, 1417, PANNEAU.3),
        (EN_GRAND.0, EN_GRAND.1, 600, EN_GRAND.3),
    ];
    let long = "Réservations et confirmations ".repeat(6);
    for (un, deux) in [
        (format!("{long}/chalet"), format!("{long}/refuge")),
        (format!("{long}un.txt"), format!("{long}un.jpg")),
    ] {
        let archive = |nom: &str| {
            let mut entete = tar::Header::new_gnu();
            entete.set_size(0);
            let mut archive = tar::Builder::new(Vec::new());
            archive.append_data(&mut entete, nom, &[][..]).unwrap();
            archive.into_inner().unwrap()
        };
        let dossier = Dossier::nouveau(&[("a.tar", archive(&un)), ("b.tar", archive(&deux))]);
        for (texte, gestes) in textes.into_iter().zip([&[][..], &[ESPACE]]) {
            let rendre = |nom: &str| {
                let choix = choisir(nom);
                let gestes: Vec<&str> = [&choix[..]].into_iter().chain(gestes.to_vec()).collect();
                zone(&dossier.rendre(&gestes).0, texte)
            };
            assert!(rendre("a.tar") != rendre("b.tar"), "{un} : {gestes:?}");
        }
    }

    let dossier = Dossier::nouveau(&[("a.tar", tar(&format!("{long}/fichier"), 200))]);
    let choix = choisir("a.tar");
    let (haut, _) = dossier.rendre(&[&choix]);
    let (bas, _) = dossier.rendre(&[&choix, MOLETTE]);
    assert!(defile(&haut, &bas, PANNEAU));
}

/// Un chemin sans dossier commence à la même abscisse que les autres.
#[test]
fn les_chemins_s_alignent() {
    let dossier = Dossier::nouveau(&[("a.tar", tar("Photos/plage", 1))]);
    let (image, _) = dossier.rendre(&[&choisir("a.tar")]);
    // « Photos/ », puis « Photos/plage 1.txt » : leur « Photos ».
    let ligne = |n: u32| zone(&image, (125 + 26 * n, 151 + 26 * n, 1412, 1450));
    assert!(ligne(0) == ligne(1));
    assert!(ligne(0) != ligne(2), "une ligne écrite");
}
