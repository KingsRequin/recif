//! L'aperçu dans le rendu : sa bascule et Alt+P (R264), ses états (dessin A), et chaque
//! lecture notée au journal (R289), une seule par sujet. Sa place (R263) est dans `place`, les
//! images dans `image`, le texte et le Markdown dans `texte`, la liste d'une archive dans
//! `archive`, l'échantillon d'une police dans `police`, les pages d'un PDF dans `pdf`, un son dans
//! `son`, une vidéo dans `video`, un document Office dans `office`, un modèle 3D dans `modele3d`, la vue
//! en grand dans `en_grand`.

mod animation;
mod archive;
mod choix;
mod elements;
mod en_grand;
mod image;
mod modele3d;
mod office;
mod pdf;
mod place;
mod police;
mod son;
mod texte;
mod video;

use super::*;

/// `Balise.ecran`, `Balise.trait` et `Balise.trait-net` (app/ui/theme.slint), en sombre.
pub const ECRAN_SOMBRE: u32 = 0x101113;
const TRAIT_SOMBRE: u32 = 0x26292E;
const TRAIT_NET_SOMBRE: u32 = 0x33373D;

/// Alt+P : ferme ou rouvre l'aperçu.
const ALT_P: &str = r#"{ touche = "p", alt = true }"#;

/// Rend le scénario `nom` de l'essai : `taille`, `Photos/` et `notes.txt`, puis `gestes`.
fn rendre(essai: &Essai, nom: &str, taille: (u32, u32), gestes: &str) -> Rendu {
    let scenario = essai.scenario_de(
        nom,
        taille,
        &format!("{PHOTOS_ET_NOTES}gestes = [{gestes}]"),
    );
    let rendu = essai.rendre(&scenario, &format!("{nom}.png"), &[]);
    rendu.reussi();
    rendu
}

/// [`rendre`], puis l'image.
fn image(essai: &Essai, nom: &str, taille: (u32, u32), gestes: &str) -> Image {
    Image::lire(&rendre(essai, nom, taille, gestes).image)
}

/// Rend le scénario `nom` de l'essai : `taille`, `Captures/`, `notes.txt` et le média d'essai
/// `source` (`outils/rendus/medias/`) nommé `media`, choisi, puis `gestes` (TOML, sans
/// crochets, chacun précédé d'une virgule).
fn rendre_le_media(
    essai: &Essai,
    nom: &str,
    taille: (u32, u32),
    (media, source): (&str, &str),
    gestes: &str,
) -> Rendu {
    rendre_les_medias(
        essai,
        nom,
        taille,
        &[(media, source)],
        &format!("{{ choisir = \"{media}\" }}{gestes}"),
    )
}

/// Rend le scénario `nom` de l'essai : `taille`, `Captures/`, `notes.txt` et les médias d'essai
/// `medias` (chacun nommé, de sa source dans `outils/rendus/medias/`), puis `gestes` (TOML,
/// sans crochets).
pub(super) fn rendre_les_medias(
    essai: &Essai,
    nom: &str,
    taille: (u32, u32),
    medias: &[(&str, &str)],
    gestes: &str,
) -> Rendu {
    let dossier = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias");
    let medias: Vec<String> = medias
        .iter()
        .map(|(media, source)| {
            format!(
                "{{ nom = \"{media}\", source = '{}' }}",
                dossier.join(source).display()
            )
        })
        .collect();
    let contenu = format!(
        "fichiers = [\"Captures/\", \"notes.txt:2048\"]\n\
         medias = [{}]\n\
         gestes = [{gestes}]",
        medias.join(", ")
    );
    let scenario = essai.scenario_de(nom, taille, &contenu);
    let rendu = essai.rendre(&scenario, &format!("{nom}.png"), &[]);
    rendu.reussi();
    rendu
}

/// Les bandes de texte du rectangle `gauche..droite` × `haut..bas` sur le fond de l'aperçu :
/// chaque suite de lignes de pixels où quelque chose est dessiné, de son haut à son bas exclu.
fn bandes(image: &Image, (gauche, droite): (u32, u32), (haut, bas): (u32, u32)) -> Vec<(u32, u32)> {
    let mut bandes: Vec<(u32, u32)> = Vec::new();
    for y in haut..bas {
        if (gauche..droite).any(|x| image.pixel(x, y) != ECRAN_SOMBRE) {
            match bandes.last_mut() {
                Some((_, fin)) if *fin == y => *fin = y + 1,
                _ => bandes.push((y, y + 1)),
            }
        }
    }
    bandes
}

/// Les lignes d'avertissement ou d'erreur du journal.
fn alertes(journal: &str) -> Vec<&str> {
    journal
        .lines()
        .filter(|l| l.contains("AVERT") || l.contains("ERREUR"))
        .collect()
}

#[test]
fn le_journal_du_rendu_note_la_lecture_du_fichier_choisi() {
    // 1000 × 700 : l'aperçu se voit, à droite, sur 300 px (R263).
    let essai = Essai::avec_apercu();
    let journal = rendre(
        &essai,
        "apercu-journal",
        (1000, 700),
        r#"{ choisir = "notes.txt" }"#,
    )
    .journal;
    let lectures: Vec<&str> = journal
        .lines()
        .filter(|l| l.contains("aperçu : "))
        .collect();
    // La barre d'état se remontre plusieurs fois pendant le rendu : le même sujet n'est lu
    // qu'une fois.
    assert_eq!(lectures.len(), 1, "{journal}");
    assert!(
        lectures[0].contains("aperçu : texte « notes.txt » lu en "),
        "{journal}"
    );
}

#[test]
fn l_apercu_ferme_ne_lit_rien() {
    // 1000 × 700, où l'aperçu ouvert se voit et lit (le test du journal ci-dessus) : fermé au
    // départ, rien ne se lit.
    let journal = rendre(
        &Essai::nouveau(),
        "apercu-ferme",
        (1000, 700),
        r#"{ choisir = "notes.txt" }"#,
    )
    .journal;
    assert!(!journal.contains("aperçu : "), "{journal}");
}

#[test]
fn apercu_vide_quand_rien_n_est_choisi() {
    // 1920 × 1030 : la colonne de droite fait 535 px (R263), de 1377 à 1912, sous la barre de
    // titre et 8 px au-dessus du bas ; la liste finit 8 px avant, à 1369 (capture-simple-1920).
    let essai = Essai::avec_apercu();
    let image = image(&essai, "apercu-vide", (1920, 1030), "");
    assert_eq!(
        image.pixel(1368, 500),
        TRAIT_SOMBRE,
        "le bord droit de la liste"
    );
    assert_eq!(
        image.pixel(1369, 500),
        BOITIER_SOMBRE,
        "l'écart avant l'aperçu"
    );
    assert_eq!(
        image.pixel(1376, 500),
        BOITIER_SOMBRE,
        "l'écart avant l'aperçu"
    );
    assert_eq!(
        image.pixel(1377, 500),
        TRAIT_SOMBRE,
        "le bord gauche de l'aperçu"
    );
    assert_eq!(
        image.pixel(1911, 500),
        TRAIT_SOMBRE,
        "le bord droit de l'aperçu"
    );
    assert_eq!(image.pixel(1912, 500), BOITIER_SOMBRE, "la marge droite");
    assert_eq!(image.pixel(1600, 40), TRAIT_SOMBRE, "le haut de l'aperçu");
    assert_eq!(image.pixel(1600, 1021), TRAIT_SOMBRE, "le bas de l'aperçu");
    // Ni tête, ni infos, ni pied : la carte n'est que le média, uniforme hors de la phrase,
    // centrée.
    let milieu = (40 + 1022) / 2;
    let mut phrase = false;
    for y in 60..1000 {
        for x in 1380..1909 {
            let p = image.pixel(x, y);
            if y.abs_diff(milieu) < 24 {
                phrase |= p != ECRAN_SOMBRE;
            } else {
                assert_eq!(p, ECRAN_SOMBRE, "({x}, {y}) hors de la phrase");
            }
        }
    }
    assert!(phrase, "la phrase « Sélectionne un fichier… » manque");
}

/// Le haut de la liste, sous la barre d'adresse : le nom du dossier d'essai, qui suit celui du
/// scénario, n'y paraît pas.
const SOUS_L_ADRESSE: u32 = 40 + 46 + 2;

#[test]
fn alt_p_ferme_puis_rouvre() {
    let essai = Essai::avec_apercu();
    let ouvert = image(&essai, "ouvert", (1920, 1030), "");
    let ferme = image(&essai, "ferme", (1920, 1030), ALT_P);
    let rouvert = image(
        &essai,
        "rouvert",
        (1920, 1030),
        &format!("{ALT_P}, {ALT_P}"),
    );
    assert!(
        ferme.zone(41, 1030, 1369, 1920) != ouvert.zone(41, 1030, 1369, 1920),
        "la bande de droite n'a pas changé"
    );
    assert_eq!(ferme.pixel(1377, 500), ECRAN_SOMBRE, "la liste s'élargit");
    assert_eq!(
        ferme.pixel(1911, 500),
        TRAIT_SOMBRE,
        "jusqu'au bord de la fenêtre"
    );
    // La bascule (son voyant) et tout ce qui est sous l'adresse reviennent comme au départ.
    let bascule = |image: &Image| image.zone(0, 40, 1600, 1920);
    assert!(
        bascule(&ferme) != bascule(&ouvert),
        "le voyant ne s'éteint pas"
    );
    assert!(
        bascule(&rouvert) == bascule(&ouvert),
        "le voyant ne se rallume pas"
    );
    assert!(
        rouvert.bande(SOUS_L_ADRESSE, 1030) == ouvert.bande(SOUS_L_ADRESSE, 1030),
        "rouvert, l'aperçu n'est pas celui du départ"
    );
}

#[test]
fn fiche_d_un_fichier_sans_lecteur() {
    // « x.bin » n'a pas de lecteur : la fiche, son pictogramme de 96 px seul au milieu du
    // média, et les infos que la liste sait (Type, Taille, Modifié, Emplacement).
    let essai = Essai::avec_apercu();
    let scenario = essai.scenario_de(
        "fiche",
        (1920, 1030),
        "fichiers = [\"x.bin:1234\"]\ngestes = [{ choisir = \"x.bin\" }]",
    );
    let rendu = essai.rendre(&scenario, "fiche.png", &[]);
    rendu.reussi();
    let image = Image::lire(&rendu.image);
    assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    // Le média, sous la tête (40 + 46) et au-dessus des infos : seul le pictogramme y est
    // dessiné, au milieu.
    let dessinee = |y: u32| (1378..1911).any(|x| image.pixel(x, y) != ECRAN_SOMBRE);
    let lignes: Vec<u32> = (100..800).filter(|&y| dessinee(y)).collect();
    let (haut, bas) = (lignes[0], *lignes.last().unwrap());
    assert!(
        (70..=96).contains(&(bas - haut)),
        "le pictogramme fait 96 px de haut : de {haut} à {bas}"
    );
    assert!(
        haut.abs_diff(450 - (bas - haut) / 2) < 120,
        "le pictogramme est au milieu du média : de {haut} à {bas}"
    );
    // Les infos : quatre lignes de texte (Type, Taille, Modifié, Emplacement) en bas de la carte,
    // entre leur trait (856) et le pied (981) : une ligne de 19 px tous les 26 px, depuis 870.
    let lignes = bandes(&image, (1378, 1910), (857, 981));
    assert_eq!(lignes.len(), 4, "{lignes:?}");
    for (i, &(haut, bas)) in lignes.iter().enumerate() {
        let ligne = 870 + 26 * i as u32;
        assert!(
            haut >= ligne && bas <= ligne + 19,
            "ligne {i} : de {haut} à {bas}"
        );
    }
}

#[test]
fn bascule_annoncee_cliquable() {
    // 1280 × 720 : la bascule est dans le bloc cliquable annoncé à Windows (R264), qui part de
    // son bord gauche, au plus à 1280 − 3 × 46 − 4 − 32 = 1106, et finit au bord de la fenêtre.
    let essai = Essai::avec_apercu();
    let journal = rendre(&essai, "bascule", (1280, 720), "").journal;
    let derniere = journal
        .lines()
        .rev()
        .find_map(|l| l.split_once("zones du titre : ").map(|(_, zones)| zones))
        .unwrap_or_else(|| panic!("aucune annonce des zones du titre :\n{journal}"));
    let actives = derniere
        .split_once("actives ")
        .map(|(_, a)| a)
        .unwrap_or_else(|| panic!("{derniere}"));
    let blocs: Vec<(f32, f32)> = actives
        .split_whitespace()
        .map(|bloc| {
            let (debut, fin) = bloc.split_once("..").unwrap();
            (debut.parse().unwrap(), fin.parse().unwrap())
        })
        .collect();
    assert!(
        blocs
            .iter()
            .any(|&(debut, fin)| debut <= 1106.0 && fin == 1280.0),
        "{derniere}"
    );
}
