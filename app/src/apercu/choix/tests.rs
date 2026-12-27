//! Les gestes sur le texte montré, sans fenêtre : des rangées annoncées comme la `ListView` les annonce.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use recif_apercu::texte::{lire_markdown, lire_texte};
use recif_core::apercu::{Genre, Jeton};

use super::*;

const LIGNE: f32 = 20.0;

fn montrer(nom: &str, contenu: &str) -> ChoixDuTexte {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join(nom);
    fs::write(&chemin, contenu).unwrap();
    let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
    let montre = if nom.ends_with(".md") {
        TexteMontre::Blocs(Arc::new(lire_markdown(&chemin, &jeton).unwrap()))
    } else {
        TexteMontre::Lignes(Arc::new(lire_texte(&chemin, Genre::Texte, &jeton).unwrap()))
    };
    let mut choix = ChoixDuTexte::default();
    choix.poser(Some(&montre), false);
    choix
}

/// Un texte dont chaque ligne est une rangée de 20 px.
fn texte(contenu: &str) -> ChoixDuTexte {
    let mut choix = montrer("a.txt", contenu);
    for rang in 0..contenu.lines().count() {
        choix.ranger(false, rang, rang as f32 * LIGNE, rangee(LIGNE));
    }
    choix
}

fn rangee(hauteur: f32) -> Rangee {
    Rangee {
        hauteur,
        lignes: 0.0,
    }
}

fn a(ligne: usize, colonne: f32) -> Point {
    Point {
        y: ligne as f32 * LIGNE + 10.0,
        colonne,
        h_ligne: LIGNE,
        ..Point::default()
    }
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn copie(choix: &ChoixDuTexte) -> String {
    choix.copie().map_or_else(String::new, |copie| copie.texte)
}

#[test]
fn un_deux_trois_appuis_prennent_un_point_un_mot_une_ligne() {
    let mut choix = texte("let mot = 1;\nfin");
    choix.appuyer(a(0, 5.0), false, ms(0));
    assert_eq!(copie(&choix), "");
    assert!(choix.relacher(), "un simple clic peut ouvrir un lien");
    choix.appuyer(a(0, 5.2), false, ms(200));
    assert_eq!(copie(&choix), "mot");
    assert!(!choix.relacher());
    choix.appuyer(a(0, 5.2), false, ms(400));
    assert_eq!(copie(&choix), "let mot = 1;");
    choix.appuyer(a(0, 5.2), false, ms(600));
    assert_eq!(copie(&choix), "", "un quatrième recommence");
    // Trop tard, ou trop loin, ce n'est pas un double.
    choix.appuyer(a(0, 5.2), false, ms(1200));
    assert_eq!(copie(&choix), "");
    choix.appuyer(a(0, 8.0), false, ms(1300));
    assert_eq!(copie(&choix), "");
}

#[test]
fn glisser_puis_maj_clic_repartent_du_meme_point() {
    let mut choix = texte("abcdef\n\tghi\njkl");
    choix.appuyer(a(1, 4.0), false, ms(0));
    choix.glisser(a(2, 2.0));
    assert_eq!(copie(&choix), "ghi\r\njk");
    assert!(!choix.relacher());
    choix.appuyer(a(0, 3.0), true, ms(100));
    assert_eq!(copie(&choix), "def\r\n\t");
    // Le bouton relâché, la souris passe sans rien changer.
    choix.relacher();
    choix.glisser(a(2, 3.0));
    assert_eq!(copie(&choix), "def\r\n\t");
}

#[test]
fn un_autre_texte_pendant_le_glisser_n_en_garde_rien() {
    let mut choix = texte("abc\ndef");
    choix.prendre_le_clavier();
    choix.appuyer(a(0, 0.0), false, ms(0));
    choix.glisser(a(1, 2.0));
    let autre = texte("autre\ntexte");
    choix.poser(autre.lignes.montre.as_ref(), false);
    choix.ranger(false, 0, 0.0, rangee(LIGNE));
    choix.glisser(a(0, 3.0));
    assert_eq!(copie(&choix), "");
    assert!(!choix.a_le_clavier());
    assert!(!choix.relacher(), "et le relâché n'y ouvre aucun lien");
}

#[test]
fn un_texte_coupe_le_dit_quand_on_en_copie_la_fin() {
    let mut choix = montrer("a.txt", &"x\n".repeat(2500));
    choix.tout();
    let tout = choix.copie().unwrap();
    assert_eq!(tout.texte.lines().count(), 2000);
    assert_eq!(tout.coupe, Coupe::Lignes { total: Some(2500) });
    // La rangée qui dit ce qui manque vaut la fin du texte.
    choix.ranger(false, 1999, 39_980.0, rangee(LIGNE));
    choix.ranger(false, 2000, 40_000.0, rangee(32.0));
    choix.appuyer(a(1999, 0.0), false, ms(0));
    choix.glisser(a(2000, 4.0));
    let fin = choix.copie().unwrap();
    assert_eq!(fin.texte, "x");
    assert_eq!(fin.coupe, Coupe::Lignes { total: Some(2500) });
    choix.lacher();
    assert_eq!(choix.copie(), None);
}

#[test]
fn un_markdown_se_choisit_par_blocs_et_son_code_par_signes() {
    // Un code de vingt lignes vient en deux rangées.
    let code: String = (0..20).map(|n| format!("\tligne {n}\n")).collect();
    let mut choix = montrer(
        "a.md",
        &format!("# Titre\n\nUn [lien](b).\n\n```\n{code}```\n\nFin.\n"),
    );
    let mut haut = 0.0;
    for (rang, (hauteur, lignes)) in [
        (30.0, 8.0),
        (25.0, 8.0),
        (336.0, 16.0),
        (88.0, 0.0),
        (25.0, 8.0),
    ]
    .into_iter()
    .enumerate()
    {
        choix.ranger(false, rang, haut, Rangee { hauteur, lignes });
        haut += hauteur;
    }
    let au = |y: f32, colonne: f32| Point { y, ..a(0, colonne) };
    assert!(!choix.a_un_lien(au(10.0, 1.0)));
    assert!(choix.a_un_lien(au(40.0, 1.0)));
    choix.appuyer(au(40.0, 9.0), false, ms(0));
    assert_eq!(copie(&choix), "", "un clic, et non un choix");
    // La deuxième ligne du code, à sa colonne 4 : après la tabulation.
    choix.glisser(au(55.0 + 16.0 + 30.0, 4.0));
    assert_eq!(copie(&choix), "Un lien.\r\n\r\n\tligne 0\r\n\t");
    // Sa dix-huitième, dans la deuxième rangée.
    choix.glisser(au(55.0 + 336.0 + 30.0, 99.0));
    assert!(copie(&choix).ends_with("\r\n\tligne 17"));
    // Le code défilé de 6 colonnes : le même point est 6 colonnes plus loin.
    choix.appuyer(au(75.0, 4.0), false, ms(5000));
    let decale = Point {
        decale: Some((2, -6.0)),
        ..au(75.0, 5.0)
    };
    choix.glisser(decale);
    assert_eq!(copie(&choix), "ligne 0");
    choix.tout();
    let tout = copie(&choix);
    assert!(tout.starts_with("Titre\r\n\r\nUn lien.\r\n\r\n\tligne 0\r\n"));
    assert!(tout.ends_with("\tligne 19\r\n\r\nFin."));
}

/// Le même fichier se relit (un journal, un programme qui l'écrit) : le choix reste si son texte est le même.
#[test]
fn une_relecture_garde_un_choix_dont_le_texte_n_a_pas_change() {
    let relire = |choix: &mut ChoixDuTexte, contenu: &str| {
        let autre = texte(contenu);
        let reste = choix.poser(autre.lignes.montre.as_ref(), true);
        for rang in 0..contenu.lines().count() {
            choix.ranger(false, rang, rang as f32 * LIGNE, rangee(LIGNE));
        }
        reste
    };
    let mut choix = texte("un\ndeux\ntrois");
    choix.prendre_le_clavier();
    choix.appuyer(a(0, 1.0), false, ms(0));
    choix.glisser(a(1, 2.0));
    // Des lignes de plus, et la fin de la dernière ligne choisie : rien ne change sous le choix, et le bouton
    // tenu continue.
    assert!(relire(&mut choix, "un\ndeuxieme\ntrois\nquatre"));
    assert_eq!(copie(&choix), "n\r\nde");
    assert!(choix.a_le_clavier());
    choix.glisser(a(3, 3.0));
    assert_eq!(copie(&choix), "n\r\ndeuxieme\r\ntrois\r\nqua");
    choix.relacher();
    // Une ligne change dessous, ou s'en va.
    assert!(!relire(&mut choix, "un\nDEUX\ntrois\nquatre"));
    assert_eq!(copie(&choix), "");
    assert!(!choix.a_le_clavier());
    choix.appuyer(a(1, 0.0), false, ms(5000));
    choix.glisser(a(2, 5.0));
    assert!(!relire(&mut choix, "un\nDEUX"));
    // Rien de choisi : le point d'où repart Maj+clic reste avec sa ligne.
    choix.prendre_le_clavier();
    choix.appuyer(a(1, 1.0), false, ms(9000));
    assert!(relire(&mut choix, "zero\nDEUX\nfin"));
    assert!(choix.a_le_clavier());
    choix.appuyer(a(2, 3.0), true, ms(9900));
    assert_eq!(copie(&choix), "EUX\r\nfin");
    // Un autre fichier au même texte n'en garde rien.
    let autre = texte("zero\nDEUX\nfin");
    assert!(!choix.poser(autre.lignes.montre.as_ref(), false));
}

#[test]
fn un_bloc_coupe_se_dit_s_il_est_choisi() {
    let mut choix = montrer("a.md", &format!("court\n\n{}\n\nfin", "mot ".repeat(3000)));
    for rang in 0..3 {
        choix.ranger(false, rang, rang as f32 * LIGNE, rangee(LIGNE));
    }
    choix.tout();
    assert!(choix.copie().unwrap().bloc_coupe);
    choix.appuyer(a(0, 0.0), false, ms(0));
    choix.glisser(a(0, 3.0));
    assert!(!choix.copie().unwrap().bloc_coupe);
}

/// Ce que coûtent les plus gros textes montrés, à lancer seul et à la main.
#[test]
#[ignore = "une mesure"]
fn combien_coute_le_plus_gros_texte() {
    let ligne = format!("\t{}\n", "é日 mot ".repeat(125));
    let paragraphe = format!("{} **gras** [lien](b)\n\n", "mot ".repeat(450));
    for (nom, contenu) in [
        ("a.txt", ligne.repeat(2000)),
        ("a.md", paragraphe.repeat(1000)),
    ] {
        let mut choix = montrer(nom, &contenu);
        let lignes = choix.lignes.nombre();
        choix.ranger(false, 0, 0.0, rangee(LIGNE));
        choix.ranger(false, 1, LIGNE, rangee(LIGNE));
        let mesurer = |quoi: &str, geste: &mut dyn FnMut()| {
            let debut = std::time::Instant::now();
            geste();
            eprintln!("{nom} ({lignes} lignes) : {quoi} en {:?}", debut.elapsed());
        };
        mesurer("un appui", &mut || {
            choix.appuyer(a(0, 900.0), false, ms(0));
        });
        mesurer("un pas du glisser", &mut || choix.glisser(a(1, 900.0)));
        mesurer("Ctrl+A", &mut || choix.tout());
        let mut copie = String::new();
        mesurer("la copie", &mut || {
            copie = choix.copie().unwrap().texte;
        });
        eprintln!("{} octets copiés", copie.len());
    }
}
