//! Ce que montre le panneau (dessin A) : la vue tirée de l'état de l'aperçu, et les pictogrammes
//! fins de la fiche.

use recif_apercu::programme::Raccourci;
use recif_core::apercu::Plusieurs;
use recif_core::famille::pictos_des_familles;
use recif_ui::GenreVue;

use super::*;
use crate::apercu::modele::{DOSSIER_DANS_LE_NUAGE, DOSSIER_ILLISIBLE, RIEN_DE_CHOISI, Vue, vue};

fn etat(sujet: Sujet, lu: Option<Result<Lu, Echec>>) -> EtatApercu {
    let infos = match &sujet {
        Sujet::Fichier { element, .. }
        | Sujet::Dossier(element)
        | Sujet::Absent { element, .. } => recif_core::apercu::infos_immediates(element, TYPE_JPEG),
        Sujet::Plusieurs(plusieurs) => recif_core::apercu::infos_de_plusieurs(plusieurs),
        Sujet::Rien => Vec::new(),
    };
    EtatApercu {
        sujet,
        infos,
        lu,
        ..EtatApercu::default()
    }
}

#[test]
fn rien_de_choisi_le_media_seul_et_sa_phrase() {
    let v = vue(&etat(Sujet::Rien, None));
    assert_eq!(v.genre, GenreVue::Rien);
    assert_eq!(v.message, RIEN_DE_CHOISI);
    assert!(v.nom.is_empty(), "pas de tête");
    assert!(v.infos.is_empty(), "pas d'infos");
    assert!(!v.peut_ouvrir && !v.peut_agrandir, "pas de pied");
}

#[test]
fn pendant_la_lecture_le_media_reste_vide() {
    // La tête, les infos et le pied, mais rien dans le média tant que la lecture ne dure pas (R820).
    let e = etat(photo("a.jpg"), None);
    let v = vue(&e);
    assert_eq!(v.genre, GenreVue::Rien);
    assert_eq!(v.message, "");
    assert_eq!(v.nom, "a.jpg");
    assert_eq!(v.famille, Famille::Image);
    assert_eq!(v.picto, Some("image"));
    assert_eq!(v.infos, e.infos);
    assert!(v.peut_ouvrir);
    assert!(v.peut_agrandir);
}

/// L'élément d'une page dit son état, et ne montre ni taille ni date que son disque n'a pas dites.
#[test]
fn un_absent_dit_son_etat_sans_rien_inventer() {
    let absent = |etat, modifie_ms| Sujet::Absent {
        element: Element {
            present: false,
            modifie_ms,
            ..element("a.jpg", false)
        },
        etat,
    };
    let libelles = |v: &Vue| -> Vec<&str> { v.infos.iter().map(|i| i.libelle).collect() };
    let v = vue(&etat(absent("Introuvable", 0), None));
    assert_eq!((v.genre, v.grand_picto), (GenreVue::Fiche, Some("image")));
    assert_eq!(v.message, "Introuvable");
    assert_eq!(libelles(&v), ["Type", "Emplacement"]);
    assert!(!v.peut_agrandir);
    // Muet après avoir été là : ce qu'on en savait reste.
    let v = vue(&etat(absent("En attente", 1), None));
    assert_eq!(libelles(&v), ["Type", "Taille", "Modifié", "Emplacement"]);
    // Pas encore de réponse : rien ne clignote.
    let v = vue(&etat(absent("", 0), None));
    assert_eq!((v.genre, v.grand_picto), (GenreVue::Rien, None));
    assert_eq!(v.message, "");
}

#[test]
fn fiche_apres_une_lecture_sans_contenu() {
    let v = vue(&etat(photo("a.jpg"), Some(Ok(Lu::Rien))));
    assert_eq!(v.genre, GenreVue::Fiche);
    assert_eq!(v.message, "");
    let v = vue(&etat(
        Sujet::Dossier(element("Vacances", true)),
        Some(Ok(Lu::Rien)),
    ));
    assert_eq!(v.genre, GenreVue::Dossier);
    assert_eq!(v.picto, Some("folder"));
    assert_eq!(v.famille, Famille::Dossier);
    assert!(v.peut_ouvrir, "un dossier s'ouvre aussi");
    assert!(!v.peut_agrandir, "un dossier ne se voit pas en grand");
}

#[test]
fn un_echec_dit_pourquoi_sous_la_fiche() {
    let v = vue(&etat(photo("a.jpg"), Some(Err(Echec::Vide))));
    assert_eq!(v.genre, GenreVue::Fiche);
    assert_eq!(v.message, "Fichier vide.");
    // Sans lecteur, la fiche seule, sans phrase (R269).
    let v = vue(&etat(photo("a.jpg"), Some(Err(Echec::SansLecteur))));
    assert_eq!(v.genre, GenreVue::Fiche);
    assert_eq!(v.message, "");
}

#[test]
fn un_dossier_illisible_se_dit_dossier() {
    let sujet = Sujet::Dossier(element("Interdit", true));
    for (echec, phrase) in [
        (Echec::Illisible, DOSSIER_ILLISIBLE),
        (Echec::DansLeNuage, DOSSIER_DANS_LE_NUAGE),
    ] {
        let v = vue(&etat(sujet.clone(), Some(Err(echec))));
        assert_eq!(v.genre, GenreVue::Dossier);
        assert_eq!(v.message, phrase);
    }
}

#[test]
fn seul_un_raccourci_qui_mene_quelque_part_va_a_sa_cible() {
    let sujet = Sujet::Fichier {
        element: element("a.lnk", false),
        genre: Genre::Raccourci,
    };
    let peut_aller =
        |raccourci| vue(&etat(sujet.clone(), Some(Ok(Lu::Raccourci(raccourci))))).peut_aller;
    let vers = |cible: &str| Raccourci {
        cible: Some(cible.into()),
        ..Raccourci::default()
    };
    let internet = |adresse: &str| Raccourci {
        adresse: Some(adresse.into()),
        ..Raccourci::default()
    };
    assert!(peut_aller(vers(r"D:\Applis\a.exe")));
    assert!(!peut_aller(vers("a.exe")), "un chemin incomplet");
    assert!(!peut_aller(Raccourci::default()), "une appli du Store");
    assert!(peut_aller(internet("https://exemple.fr")));
    assert!(!peut_aller(internet("steam://rungameid/1")));
}

#[test]
fn plusieurs_disent_leur_nombre_en_tete() {
    let plusieurs = Plusieurs {
        nombre: 3,
        taille: Some(3 * 2_516_582),
        dossiers_mesures: 0,
        familles: vec![(Famille::Image, 3)],
        premiers: vec![
            element("a.jpg", false),
            element("b.jpg", false),
            element("c.jpg", false),
        ],
    };
    let v = vue(&etat(Sujet::Plusieurs(plusieurs), None));
    assert_eq!(v.genre, GenreVue::Plusieurs);
    assert_eq!(v.nom, "3 éléments");
    assert_eq!(v.picto, None, "Slint pose le leur");
    // R284 : leur taille et leurs familles, sans lecture.
    let libelles: Vec<&str> = v.infos.iter().map(|i| i.libelle).collect();
    assert_eq!(libelles, ["Taille totale", "Types"]);
    assert_eq!(v.message, "");
    assert!(!v.peut_ouvrir && !v.peut_agrandir);
}

/// Le texte d'un SVG, fins de ligne ramenées à `\n` (Git peut les changer à l'extraction).
fn svg(chemin: &Path) -> String {
    std::fs::read_to_string(chemin)
        .unwrap_or_else(|e| panic!("{} illisible : {e}", chemin.display()))
        .replace("\r\n", "\n")
}

#[test]
fn chaque_picto_fin_est_celui_de_sa_famille_au_trait_de_1() {
    let icones = Path::new(env!("CARGO_MANIFEST_DIR")).join("icones");
    let mut attendus: Vec<String> = Vec::new();
    for &nom in pictos_des_familles() {
        let base = svg(&icones.join("lucide").join(format!("{nom}.svg")));
        assert!(
            base.contains(r#"stroke-width="2""#),
            "{nom} : trait de 2 attendu"
        );
        assert_eq!(
            svg(&icones.join("lucide-fin").join(format!("{nom}.svg"))),
            base.replace(r#"stroke-width="2""#, r#"stroke-width="1""#),
            "{nom} : le pictogramme fin n'est pas celui de la famille au trait de 1"
        );
        attendus.push(format!("{nom}.svg"));
    }
    let mut presents: Vec<String> = std::fs::read_dir(icones.join("lucide-fin"))
        .expect("app/icones/lucide-fin")
        .map(|e| {
            e.expect("entrée")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    presents.sort();
    attendus.sort();
    assert_eq!(presents, attendus, "un pictogramme fin de trop ou de moins");
}

#[test]
fn chaque_picto_fin_est_connu_de_slint_et_inversement() {
    let slint = include_str!("../../../ui/apercu-vue.slint").replace("\r\n", "\n");
    let pictos_fins = slint
        .split("export global PictosFins")
        .nth(1)
        .and_then(|reste| reste.split("\n}\n").next())
        .expect("PictosFins dans app/ui/apercu-vue.slint");
    let connus: Vec<&str> = pictos_fins
        .split(r#"nom == ""#)
        .skip(1)
        .filter_map(|reste| reste.split('"').next())
        .collect();
    for &nom in pictos_des_familles() {
        if nom == "file" {
            // Le pictogramme des inconnus : celui que `PictosFins.de` rend par défaut.
            assert!(
                pictos_fins.contains(r#": @image-url("../icones/lucide-fin/file.svg");"#),
                "file n'est plus le défaut de PictosFins.de"
            );
            continue;
        }
        let image = format!(r#"nom == "{nom}" ? @image-url("../icones/lucide-fin/{nom}.svg")"#);
        assert!(
            pictos_fins.contains(&image),
            "{nom} manque dans PictosFins.de"
        );
    }
    for nom in connus {
        assert!(
            pictos_des_familles().contains(&nom),
            "{nom} est dans PictosFins.de mais aucune famille ne le rend"
        );
    }
}
