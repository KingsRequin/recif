//! Les étiquettes et la pochette d'un son.

use super::fabriques::{id3v1, id3v2, image, latin1, mp3_nu, utf16};
use super::*;
use crate::com::ComDuFil;
use crate::image::tests::fabriques::png;

/// Les étiquettes d'un MP3 : celles de `avant`, le son, puis celles de `apres`.
fn lues(avant: &[u8], apres: &[u8]) -> Etiquettes {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = poser(dossier.path(), "a.mp3", [avant, &mp3_nu(), apres].concat());
    etiquettes(&chemin, 96, &jeton())
}

/// Un PNG d'une couleur.
fn couverture(largeur: u32, hauteur: u32, couleur: [u8; 4]) -> Vec<u8> {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.png");
    png(&chemin, largeur, hauteur, |_, _| couleur);
    fs::read(chemin).unwrap()
}

fn taille(etiquettes: &Etiquettes) -> Option<(u32, u32)> {
    let pochette = etiquettes.pochette.as_ref()?;
    Some((pochette.largeur, pochette.hauteur))
}

#[test]
fn etiquettes_titre_artiste_pochette() {
    let _com = ComDuFil::initialiser().unwrap();
    for cote in [96, 144] {
        let vues = etiquettes(&media("chanson.mp3"), cote, &jeton());
        assert_eq!(vues.titre.as_deref(), Some("Générique"));
        assert_eq!(vues.artiste.as_deref(), Some("Récif"));
        assert_eq!((vues.album.as_ref(), vues.annee), (None, None));
        assert_eq!(taille(&vues), Some((cote, cote)));
    }
}

#[test]
fn les_accents_de_chaque_codage() {
    let vues = lues(
        &id3v2(&[
            ("TIT2", latin1("Été à Noël")),
            ("TPE1", utf16("Zoé et l'œuvre")),
            ("TALB", utf16("Forêt")),
            ("TYER", latin1("1998")),
        ]),
        &[],
    );
    assert_eq!(vues.titre.as_deref(), Some("Été à Noël"));
    assert_eq!(vues.artiste.as_deref(), Some("Zoé et l'œuvre"));
    assert_eq!(vues.album.as_deref(), Some("Forêt"));
    assert_eq!(vues.annee, Some(1998));
}

#[test]
fn des_etiquettes_id3v1_seules() {
    let vues = lues(&[], &id3v1("Été", "Zoé", "Forêt", "1987"));
    assert_eq!(vues.titre.as_deref(), Some("Été"));
    assert_eq!(vues.artiste.as_deref(), Some("Zoé"));
    assert_eq!(vues.album.as_deref(), Some("Forêt"));
    assert_eq!(vues.annee, Some(1987));
}

/// ID3v1 coupe à trente signes : il ne sert que pour ce qui manque ailleurs.
#[test]
fn id3v1_complete_id3v2() {
    let long = "Un titre bien plus long que les trente signes d'ID3v1";
    let vues = lues(
        &id3v2(&[("TIT2", latin1(long)), ("TPE1", latin1("  "))]),
        &id3v1(long, "Zoé", "", ""),
    );
    assert_eq!(vues.titre.as_deref(), Some(long));
    assert_eq!(vues.artiste.as_deref(), Some("Zoé"));
    assert_eq!((vues.album, vues.annee), (None, None));
}

#[test]
fn un_titre_tient_sur_une_ligne_bornee() {
    let vues = lues(
        &id3v2(&[
            ("TIT2", latin1("Deux\r\nlignes\tet  plus")),
            ("TPE1", latin1(&"a".repeat(100_000))),
        ]),
        &[],
    );
    assert_eq!(vues.titre.as_deref(), Some("Deux lignes et plus"));
    assert_eq!(vues.artiste.map(|a| a.len()), Some(300));
}

/// Le devant passe avant les autres images ; ce qui n'est pas une image laisse sa place à la suivante.
#[test]
fn la_pochette_est_le_devant_qui_se_lit() {
    let rouge = couverture(200, 200, [200, 0, 0, 255]);
    let vert = couverture(200, 200, [0, 200, 0, 255]);
    let vues = lues(
        &id3v2(&[("APIC", image(4, &rouge)), ("APIC", image(3, &vert))]),
        &[],
    );
    assert_eq!(vues.pochette.unwrap().pixels[..3], [0, 200, 0]);
    let abimee = id3v2(&[("APIC", image(3, &[7; 60])), ("APIC", image(4, &rouge))]);
    assert_eq!(
        lues(&abimee, &[]).pochette.unwrap().pixels[..3],
        [200, 0, 0]
    );
}

/// Entière dans son carré, qu'elle touche : Slint ne l'agrandit ni ne la réduit.
#[test]
fn la_pochette_touche_son_carre() {
    for (source, attendue) in [
        ((40, 40), (96, 96)),
        ((400, 200), (96, 48)),
        ((3, 6), (48, 96)),
    ] {
        let octets = couverture(source.0, source.1, [9, 9, 9, 255]);
        let vues = lues(&id3v2(&[("APIC", image(3, &octets))]), &[]);
        assert_eq!(taille(&vues), Some(attendue), "{source:?}");
    }
}

/// Un téléchargement en cours : ses étiquettes, puis des zéros, qui ne se lisent pas tous.
#[test]
fn des_zeros_sans_fin_ne_se_lisent_pas_tous() {
    const PART: u64 = 256 << 10;
    let dossier = tempfile::tempdir().unwrap();
    for (debut, titre) in [
        (id3v2(&[("TIT2", latin1("Marées"))]), true),
        (vec![], false),
    ] {
        let mut octets = debut;
        octets.resize(8 << 20, 0);
        octets.extend(id3v1("Fin", "Zoé", "", ""));
        let chemin = poser(dossier.path(), "a.mp3", octets);
        for images in [true, false] {
            let source = Source::ouvrir(&chemin, &jeton()).unwrap();
            let mut source = Bornee::nouvelle(source, PART);
            let lu = etiquete(&chemin, &mut source, images);
            assert_eq!(source.fin, 0, "arrêté avant la fin des zéros");
            let lu = lu.filter(|_| titre);
            assert_eq!(lu.is_some(), titre);
            if let Some(lu) = lu {
                assert_eq!(lu.primary_tag().unwrap().title().as_deref(), Some("Marées"));
                assert_eq!(lu.tags().len(), 2, "celles de la fin aussi");
            }
        }
    }
}

/// Trop d'images à garder : les textes viennent sans elles.
#[test]
fn des_images_sans_fin_laissent_les_textes() {
    let lourde = vec![7; 15 << 20];
    let mut cadres = vec![("TIT2", latin1("Lourd"))];
    cadres.extend((0..6).map(|_| ("APIC", image(4, &lourde))));
    let vues = lues(&id3v2(&cadres), &[]);
    assert_eq!(vues.titre.as_deref(), Some("Lourd"));
    assert_eq!(vues.pochette, None);
}
