//! Une vidéo dans l'aperçu (dessin D, R275 à R278) : l'affiche que Windows en donne et la barre
//! dessous, dans le panneau et en grand, et ce que le lecteur reçoit. mpv n'est pas là (R297) : la
//! vidéo ne remplace jamais son affiche.

use super::*;
use crate::contraste::lc;

/// `Balise.piste-lecture` en sombre : la piste vide.
pub(super) const PISTE: u32 = 0x7E8691;
/// À 1920 × 1030, le média du panneau, de ce bord à l'autre exclu.
pub(super) const MEDIA: (u32, u32) = (1391, 1898);

/// Rend, à 1920 × 1030, la vidéo d'essai (640 × 360, 2 s) choisie, puis `gestes`.
fn rendre_l_extrait(essai: &Essai, nom: &str, gestes: &str) -> (Image, String) {
    let media = ("extrait.mp4", "extrait.mp4");
    let rendu = rendre_le_media(essai, nom, (1920, 1030), media, gestes);
    assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    (Image::lire(&rendu.image), rendu.journal)
}

/// Les ordres donnés au lecteur, tels que le journal les dit.
pub(super) fn ordres(journal: &str) -> Vec<&str> {
    journal
        .lines()
        .filter_map(|l| l.split_once("rien ne se lit : "))
        .map(|(_, ordre)| ordre)
        .collect()
}

/// Le haut et le bas (exclu) de la barre, trait compris, au milieu de la colonne `x`.
fn barre(image: &Image, x: u32) -> (u32, u32) {
    let trait_net = |y: u32| image.pixel(x, y) == TRAIT_NET_SOMBRE;
    let dedans = |y: u32| image.pixel(x, y) == BOITIER_SOMBRE;
    let haut = (60..image.hauteur - 40)
        .find(|&y| trait_net(y) && dedans(y + 1) && trait_net(y + 39))
        .expect("la barre");
    (haut, haut + 40)
}

/// La vidéo d'essai choisie, son affiche montrée. Le rendu attend la réponse de Windows, quel que soit son
/// temps ; mais sur une machine chargée, Windows répond parfois sans image : l'essai la redemande, et dit
/// combien de fois (`.config/nextest.toml` le montre même quand il réussit).
fn l_extrait_et_son_affiche() -> (Image, String) {
    let affichee = |image: &Image| {
        let (haut, _) = barre(image, MEDIA.0 + 40);
        image.pixel(MEDIA.0 + 200, haut - 150) != ECRAN_SOMBRE
    };
    let rendre = |_| rendre_l_extrait(&Essai::avec_apercu(), "video", ", { attendre = 200 }");
    let (reprises, rendu) = (0..5)
        .map(rendre)
        .enumerate()
        .find(|(_, (image, _))| affichee(image))
        .expect("Windows ne donne pas l'affiche, malgré 4 reprises");
    println!("Affiche de la vidéo : {reprises} reprise(s)");
    rendu
}

#[test]
fn apercu_d_une_video() {
    let (image, journal) = l_extrait_et_son_affiche();
    let lue = journal
        .matches("aperçu : vidéo « extrait.mp4 » lue en ")
        .count();
    assert_eq!(lue, 1, "{journal}");
    // Lue une fois, muette : aucun autre ordre que `Charger`.
    let ordres = ordres(&journal);
    assert_eq!(ordres.len(), 1, "{journal}");
    assert!(ordres[0].starts_with("Charger"), "{}", ordres[0]);
    // La barre prend la largeur du média, l'affiche 8 px au-dessus d'elle, aux proportions de la
    // vidéo : 507 × 285.
    let (gauche, droite) = MEDIA;
    let (haut, bas) = barre(&image, gauche + 40);
    assert_eq!(image.pixel(gauche - 1, haut + 20), ECRAN_SOMBRE);
    assert_eq!(image.pixel(gauche, haut + 20), TRAIT_NET_SOMBRE);
    assert_eq!(image.pixel(droite - 1, haut + 20), TRAIT_NET_SOMBRE);
    let dessinees = |y: u32| {
        (gauche..droite)
            .filter(|&x| image.pixel(x, y) != ECRAN_SOMBRE)
            .count()
    };
    for y in haut - 8..haut {
        assert_eq!(dessinees(y), 0, "l'écart, à {y}");
    }
    for y in [haut - 9, haut - 150, haut - 8 - 285] {
        assert_eq!(dessinees(y), 507, "l'affiche, à {y}");
    }
    assert_eq!(dessinees(haut - 8 - 286), 0, "au-dessus d'elle");
    // Le groupe est centré dans le média, au pixel près.
    let au_dessus = haut - 8 - 285 - 101;
    let dessous = (bas..1000)
        .find(|&y| image.pixel(gauche + 200, y) == TRAIT_SOMBRE)
        .unwrap()
        - 14
        - bas;
    assert!(au_dessus.abs_diff(dessous) <= 1, "{au_dessus} et {dessous}");
    // La piste, de 3 px, vide, entre les deux boutons.
    let milieu = gauche + 200;
    let piste: Vec<u32> = (haut..bas)
        .filter(|&y| image.pixel(milieu, y) == PISTE)
        .collect();
    assert_eq!(piste.len(), 3, "{piste:?}");
}

/// La piste se voit sur le boîtier, et la part lue sur la piste, dans les deux thèmes (R498).
#[test]
fn la_part_lue_se_distingue_de_la_piste() {
    for (theme, boitier) in [("sombre", BOITIER_SOMBRE), ("clair", 0xF1_F2F4)] {
        let essai = Essai::avec_apercu();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias");
        let scenario = essai.scenario_de(
            "piste",
            (1920, 1030),
            &format!(
                "medias = [{{ nom = 'extrait.mp4', source = '{}' }}]\n\
                 gestes = [{{ choisir = 'extrait.mp4' }}, {{ attendre = 200 }}, \
                 {{ position = [1.0, 2.0] }}]",
                source.join("extrait.mp4").display()
            ),
        );
        let rendu = essai.rendre(&scenario, "piste.png", &["--theme", theme]);
        rendu.reussi();
        let image = Image::lire(&rendu.image);
        // Au début et à la fin de la piste, la ligne de pixels de son milieu.
        let (lue, reste) = (MEDIA.0 + 60, MEDIA.1 - 160);
        let y = (400..700)
            .find(|&y| {
                image.pixel(lue, y) != image.pixel(reste, y)
                    && (1..=2).all(|d| image.pixel(lue, y + d) == image.pixel(lue, y))
                    && image.pixel(lue, y - 1) == boitier
                    && image.pixel(lue, y + 3) == boitier
            })
            .expect("une piste de 3 px, lue à moitié");
        let (lue, piste) = (image.pixel(lue, y), image.pixel(reste, y));
        let (sur_la_piste, sur_le_boitier) = (lc(lue, piste), lc(piste, boitier));
        assert!(
            sur_la_piste >= 27.0,
            "{theme} : #{lue:06X} sur #{piste:06X}, Lc {sur_la_piste:.1}"
        );
        assert!(
            sur_le_boitier >= 30.0,
            "{theme} : #{piste:06X} sur le boîtier, Lc {sur_le_boitier:.1}"
        );
    }
}

#[test]
fn une_video_sans_image_se_presente_comme_un_son() {
    let media = ("son-seul.mp4", "son-seul.mp4");
    let gestes = r#", { attendre = 200 }, { lecteur = "rien_a_lire" }"#;
    let essai = Essai::avec_apercu();
    let rendu = rendre_le_media(&essai, "video-sans-image", (1920, 1030), media, gestes);
    assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    let ordres = ordres(&rendu.journal);
    assert_eq!(ordres.len(), 2, "{}", rendu.journal);
    assert_eq!(ordres[1], "Arreter");
    let onde = "forme d'onde « son-seul.mp4 » lue en";
    assert_eq!(rendu.journal.matches(onde).count(), 1, "{}", rendu.journal);
    // L'onde va d'un bord à l'autre du média, sous le pictogramme de la vidéo.
    let image = Image::lire(&rendu.image);
    let ligne = (440..510).any(|y| (MEDIA.0..MEDIA.1).all(|x| image.pixel(x, y) != ECRAN_SOMBRE));
    assert!(ligne);
    assert_eq!(image.pixel(MEDIA.0 + 20, 382), 0xFF9CC6, "Balise.c-musique");
}

#[test]
fn sans_fenetre_enfant_la_video_echoue_une_fois() {
    let gestes = ", { attendre = 200 }, { attendre = 5000 }, { attendre = 60000 }";
    let essai = Essai::avec_apercu();
    let rendu = rendre_les_medias(
        &essai,
        "video-sans-fenetre",
        (1920, 1030),
        &[("extrait.mp4", "extrait.mp4")],
        &format!("{{ video_sans_fenetre = true }}, {{ choisir = \"extrait.mp4\" }}{gestes}"),
    );
    // Dit une fois au journal, sans qu'un `Charger` parte : le lecteur n'a rien à lire.
    let dites = alertes(&rendu.journal);
    assert_eq!(dites.len(), 1, "{}", rendu.journal);
    assert!(dites[0].contains("la vidéo n'a pas de fenêtre où se dessiner"));
    assert_eq!(ordres(&rendu.journal), ["Arreter", "Liberer"]);
    // Le message prend la place de la barre.
    let image = Image::lire(&rendu.image);
    let piste = (101..640).any(|y| image.pixel(MEDIA.0 + 200, y) == PISTE);
    assert!(!piste, "plus de barre");
}

#[test]
fn une_video_en_grand_garde_ses_pixels() {
    let (image, journal) = rendre_l_extrait(
        &Essai::avec_apercu(),
        "video-grand",
        r#", { attendre = 200 }, { touche = "Espace" }, { attendre = 200 }"#,
    );
    assert_eq!(ordres(&journal).len(), 1, "la même lecture : {journal}");
    // 640 × 360 : elle ne s'agrandit pas. Sa barre a sa largeur, de 640 à 1280.
    let (haut, _) = barre(&image, 700);
    let dessinees = |y: u32| {
        let xs = (100..1820).filter(|&x| image.pixel(x, y) != ECRAN_SOMBRE);
        xs.collect::<Vec<_>>()
    };
    for y in [haut - 9, haut - 368, haut + 20] {
        let xs = dessinees(y);
        assert_eq!((xs[0], xs[xs.len() - 1]), (640, 1279), "à {y}");
    }
    assert!(dessinees(haut - 369).is_empty(), "360 px de haut");
}

#[test]
fn un_menu_recouvre_la_video_puis_la_rend() {
    let cherchees = |journal: &str| -> Vec<bool> {
        let lignes = journal
            .lines()
            .filter(|l| l.contains("aperçu recouvert : "));
        lignes.map(|l| l.ends_with("oui")).collect()
    };
    let menu = r#", { touche = "Menu" }, { attendre = 50 }"#;
    let (_, journal) = rendre_l_extrait(&Essai::avec_apercu().detaille(), "video-menu", menu);
    assert_eq!(cherchees(&journal), [true], "{journal}");
    let ferme = format!(r#"{menu}, {{ touche = "Echap" }}, {{ attendre = 50 }}"#);
    let (_, journal) =
        rendre_l_extrait(&Essai::avec_apercu().detaille(), "video-menu-ferme", &ferme);
    assert_eq!(cherchees(&journal), [true, false], "{journal}");
}
