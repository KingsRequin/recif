mod endroits;
mod modele;
mod regles;

use super::*;
use crate::entree::attr;
use modele::{Element, repond};

const DOSSIER: &str = r"D:\Travail";

fn recherche(texte: &str, portee: Portee, filtres: &[Famille]) -> Recherche {
    let mut allumes = Filtres::default();
    for &famille in filtres {
        allumes.basculer(famille);
    }
    Recherche {
        texte: texte.to_owned(),
        portee,
        filtres: allumes,
    }
}

/// L'étage où Everything rend `chemin` (un dossier s'il finit par « \ »), s'il le rend.
fn endroit_de(etages: &[Etage], chemin: &str, attributs: u32) -> Option<Endroit> {
    let est_dossier = chemin.ends_with('\\');
    let element = Element {
        chemin: chemin.trim_end_matches('\\').to_owned(),
        est_dossier,
        attributs,
    };
    let mut rendu = etages
        .iter()
        .filter(|e| e.endroit != Endroit::Dossier && repond(&e.requete, &element))
        .map(|e| e.endroit);
    let premier = rendu.next();
    assert_eq!(rendu.next(), None, "{chemin} : dans deux étages");
    premier
}

#[track_caller]
fn verifier(texte: &str, portee: Portee, trouves: &[&str], ignores: &[&str]) {
    let etages = etages(&recherche(texte, portee, &[]), Path::new(DOSSIER), false);
    for chemin in trouves {
        assert!(
            endroit_de(&etages, chemin, 0).is_some(),
            "{texte} : {chemin} manque"
        );
    }
    for chemin in ignores {
        assert_eq!(endroit_de(&etages, chemin, 0), None, "{texte} : {chemin}");
    }
}

#[test]
fn la_requete_des_tailles_rend_les_dossiers_directs() {
    let requete = requete_des_tailles(Path::new(r"\\?\D:\Été")).unwrap();
    assert_eq!(
        requete,
        r#"folder: diacritics:"D:\Été\*" !diacritics:"D:\Été\*\*""#
    );
    let rend = |chemin: &str, est_dossier| {
        let element = Element {
            chemin: chemin.into(),
            est_dossier,
            attributs: 0,
        };
        repond(&requete, &element)
    };
    assert!(rend(r"D:\Été\sous", true));
    for (chemin, est_dossier) in [
        (r"D:\Été", true),
        (r"D:\Été\sous\encore", true),
        (r"D:\Été\sous", false),
        (r"D:\Été 2\sous", true),
        (r"D:\Ete\sous", true),
    ] {
        assert!(!rend(chemin, est_dossier), "{chemin}");
    }
    let racine = requete_des_tailles(Path::new(r"D:\")).unwrap();
    assert_eq!(racine, r#"folder: diacritics:"D:\*" !diacritics:"D:\*\*""#);
    // La corbeille garde ses comptes ; un joker chercherait ailleurs.
    for sans in [r"D:\$Recycle.Bin\S-1-5", r"\\?\Volume{a}\b", r"relatif"] {
        assert_eq!(requete_des_tailles(Path::new(sans)), None, "{sans}");
    }
}

#[test]
fn les_requetes_telles_qu_elles_partent() {
    let ici = etages(
        &recherche("été", Portee::Ici, &[]),
        Path::new(r"D:\Mes notes [1] !"),
        false,
    );
    let technique = concat!(
        r#"<"?:\windows\*"|"?:\program files\*"|"?:\program files (x86)\*"|"?:\programdata\*""#,
        r#"|"\appdata\"|"\node_modules\"|"\target\"|"\.git\""#,
        r#"|"?:\windows"|"?:\program files"|"?:\program files (x86)"|"?:\programdata""#,
        r#"|wfn:"appdata"|wfn:"node_modules"|wfn:"target"|wfn:".git">"#,
    );
    let commun = concat!(
        r#""ete" diacritics:"D:\Mes notes [1] !\*\*" !attrib:h"#,
        r#" !"\$recycle.bin\" !"\system volume information\""#,
    );
    let attendu = [
        (Endroit::Dossier, String::new()),
        (Endroit::SousDossiers, format!("{commun} !{technique}")),
        (Endroit::Technique, format!("{commun} {technique}")),
    ];
    let attendu = attendu.map(|(endroit, requete)| Etage { requete, endroit });
    assert_eq!(ici, attendu);

    let partout = etages(
        &recherche("été", Portee::Partout, &[]),
        Path::new(DOSSIER),
        true,
    );
    let commun = concat!(
        r#""ete" !wfn:"?:" !attrib:hs"#,
        r#" !"\$recycle.bin\" !"\system volume information\""#,
    );
    let attendu = [
        (Endroit::Courant, format!("{commun} !{technique}")),
        (Endroit::Technique, format!("{commun} {technique}")),
    ];
    let attendu = attendu.map(|(endroit, requete)| Etage { requete, endroit });
    assert_eq!(partout, attendu);
}

#[test]
fn les_mots_et_les_jokers() {
    use Portee::{Ici, Partout};
    verifier(
        "rapport",
        Ici,
        &[r"D:\Travail\a\Mon Rapport.pdf"],
        &[r"D:\Travail\rapport\b.pdf"],
    );
    verifier(
        "rapport",
        Partout,
        &[r"E:\Rapport.pdf", r"C:\Windows\rapport.log"],
        &[r"E:\rapport\b"],
    );
    verifier(
        "2026 rapport",
        Partout,
        &[r"E:\rapport 2026.pdf"],
        &[r"E:\rapport.pdf", r"E:\2026"],
    );
    verifier(
        "*.pdf",
        Partout,
        &[r"E:\a.PDF"],
        &[r"E:\a.pdf.bak", r"E:\x.pdf\b"],
    );
    verifier(
        "r?pport*",
        Partout,
        &[r"E:\répport 3"],
        &[r"E:\rpport", r"E:\un rapport"],
    );
}

#[test]
fn chaque_signe_de_la_syntaxe_est_litteral() {
    for mot in [
        "!a", "a|b", "<a>", "(1)", "a;b", "a&b", "#a", "a%b", "ext:png", "folder:", "dm:today",
        "a,b", "regex:a", "$a", "a=b", "[a]", "{a}", "a'b", "~a", "@a", "a/b",
    ] {
        let nom = format!(r"E:\x{mot}y");
        verifier(
            mot,
            Portee::Partout,
            &[&nom],
            &[r"E:\a", r"E:\b.png", r"E:\1\"],
        );
    }
}

#[test]
fn un_guillemet_ou_un_signe_invisible_tape_est_retire() {
    let requete = |texte: &str| {
        etages(
            &recherche(texte, Portee::Partout, &[]),
            Path::new(DOSSIER),
            false,
        )
    };
    assert_eq!(
        requete("\"mon \"rap\"port\" \0\u{7}"),
        requete("mon rapport")
    );
    assert_eq!(requete("mon rapport").len(), 2);
    assert_eq!(requete("\" \""), []);
}

#[test]
fn un_mot_a_barre_se_compare_au_chemin_depuis_le_dossier() {
    use Portee::{Ici, Partout};
    let photo = r"D:\Travail\x\Photos\Été\plage.jpg";
    verifier(
        r"photos\ete",
        Ici,
        &[photo],
        &[r"D:\Travail\x\photos\hiver.jpg"],
    );
    verifier(
        r"photos\*.jpg",
        Ici,
        &[photo],
        &[r"D:\Travail\x\photos\a.png"],
    );
    verifier(
        r"photos\*.jpg",
        Partout,
        &[photo, r"C:\Photos\a.jpg"],
        &[r"C:\a.jpg"],
    );
    // Le chemin du dossier montré n'en est pas : « travail\x » n'y trouve rien.
    verifier(r"travail\x", Ici, &[], &[photo]);
    verifier(r"travail\x", Partout, &[photo], &[]);
}

#[test]
fn les_lettres_liees_se_cherchent_sous_leurs_deux_formes() {
    let requete = |texte: &str| {
        etages(
            &recherche(texte, Portee::Partout, &[]),
            Path::new(DOSSIER),
            false,
        )
    };
    let debut = |texte: &str| {
        requete(texte)[0]
            .requete
            .split(" !")
            .next()
            .unwrap()
            .to_owned()
    };
    let coeur = r#"<"coeur"|<"cœur" diacritics:"œ">>"#;
    assert_eq!(debut("coeur"), coeur);
    assert_eq!(debut("CŒUR"), coeur);
    assert_eq!(
        debut("laetitia"),
        r#"<"laetitia"|<"lætitia" diacritics:"æ">>"#
    );
    assert_eq!(debut("strasse"), r#"<"strasse"|"straße">"#);
    assert_eq!(debut("*coeur"), r#"<"*coeur"|<"*cœur" diacritics:"œ">>"#);
    // Trop de formes : un joker les couvre toutes.
    assert_eq!(debut("oeoeoeoeoex"), r#""*x*""#);
    // Un accent qui change la lettre reste avec elle, comme les noms l'écrivent.
    assert_eq!(debut("ガイド"), r#""ガイド""#);
    use Portee::{Ici, Partout};
    // Everything replie « œ » en « o » : « cœur » seul y trouverait tous les « cours ».
    verifier(
        "coeur",
        Partout,
        &[r"E:\Cœur", r"E:\coeur"],
        &[r"E:\cours", r"E:\Œ\cours"],
    );
    verifier("oedeme", Partout, &[r"E:\Œdème"], &[r"E:\odeme"]);
    verifier(
        r"coeurs\",
        Ici,
        &[r"D:\Travail\Cœurs\a"],
        &[r"D:\Travail\cours\a"],
    );
    verifier(
        "soeur",
        Partout,
        &[r"E:\Sœur.jpg", r"E:\soeur.jpg"],
        &[r"E:\seur.jpg"],
    );
    verifier(
        "sss",
        Partout,
        &[r"E:\sß", r"E:\ßs", r"E:\sss"],
        &[r"E:\ss"],
    );
}

#[test]
fn texte_vide() {
    use Portee::{Ici, Partout};
    let endroits = |texte, portee, filtres: &[Famille]| -> Vec<Endroit> {
        etages(
            &recherche(texte, portee, filtres),
            Path::new(DOSSIER),
            false,
        )
        .iter()
        .map(|e| e.endroit)
        .collect()
    };
    assert_eq!(endroits(" ", Ici, &[]), [Endroit::Dossier]);
    assert_eq!(endroits(" ", Partout, &[]), []);
    let image = [Famille::Image];
    let ici = [Endroit::Dossier, Endroit::SousDossiers, Endroit::Technique];
    assert_eq!(endroits("", Ici, &image), ici);
    assert_eq!(
        endroits("", Partout, &image),
        [Endroit::Courant, Endroit::Technique]
    );
}

#[test]
fn plusieurs_filtres_s_ajoutent_dossiers_compris() {
    let voulue = recherche(
        "",
        Portee::Partout,
        &[Famille::Image, Famille::Son, Famille::Dossier],
    );
    let etages = etages(&voulue, Path::new(DOSSIER), false);
    for chemin in [r"E:\a.PNG", r"E:\b.flac", r"E:\c\", r"E:\d.pdf\"] {
        assert_eq!(
            endroit_de(&etages, chemin, 0),
            Some(Endroit::Courant),
            "{chemin}"
        );
    }
    for chemin in [r"E:\a.pdf", r"E:\b", r"E:\png"] {
        assert_eq!(endroit_de(&etages, chemin, 0), None, "{chemin}");
    }
}

#[test]
fn les_filtres() {
    let mut filtres = Filtres::default();
    assert!(filtres.est_vide());
    let entree = |nom: &str, est_dossier| Entree {
        nom: nom.into(),
        est_dossier,
        ..Entree::default()
    };
    assert!(
        filtres.montre(&entree("a.rs", false)),
        "aucun filtre ne cache rien"
    );
    filtres.basculer(Famille::Image);
    filtres.basculer(Famille::Dossier);
    assert!(filtres.contient(Famille::Image) && !filtres.contient(Famille::Video));
    assert!(filtres.montre(&entree(r"sous\a.PNG", false)));
    assert!(filtres.montre(&entree("a.mp4", true)));
    assert!(!filtres.montre(&entree("a.mp4", false)));
    filtres.basculer(Famille::Image);
    assert!(!filtres.montre(&entree("a.png", false)));
    filtres.basculer(Famille::Dossier);
    assert!(filtres.est_vide());
    // Une famille sans filtre n'en allume aucun.
    filtres.basculer(Famille::Code);
    assert!(filtres.est_vide() && !filtres.contient(Famille::Code));
}
