//! Les noms des entrées : encodages, séparateurs, signes trompeurs.

use super::fabriques::{ZipBrut, blocs, entete_tar, zip_brut};
use super::*;

/// Les chemins montrés d'un zip aux noms bruts.
fn montres(noms: &[&[u8]]) -> Vec<String> {
    let entrees: Vec<ZipBrut> = noms.iter().map(|n| ZipBrut::new(n, 1)).collect();
    let octets = zip_brut(&entrees, noms.len() as u64);
    chemins(&listee("a.zip", &octets).unwrap())
}

fn chemins(liste: &ListeArchive) -> Vec<String> {
    liste.entrees.iter().map(|e| e.chemin.clone()).collect()
}

/// Sans le drapeau UTF-8, un nom est dans la page de codes OEM (« Dossier compressé » de Windows,
/// en 850 comme en 437 pour ces lettres) ; ou en UTF-8 quand même (macOS).
#[test]
fn un_nom_sans_drapeau_utf8_garde_ses_accents() {
    // « été.txt » : é = 0x82 dans les pages 437, 850 et 858.
    assert_eq!(montres(&[b"\x82t\x82.txt"]), ["été.txt"]);
    assert_eq!(montres(&["été.txt".as_bytes()]), ["été.txt"]);
    // Le drapeau posé, des octets invalides se remplacent.
    let entree = ZipBrut {
        utf8: true,
        ..ZipBrut::new(b"\x82t\x82.txt", 1)
    };
    let liste = listee("a.zip", &zip_brut(&[entree], 1)).unwrap();
    assert_eq!(chemins(&liste), ["\u{FFFD}t\u{FFFD}.txt"]);
}

#[test]
fn les_separateurs_de_windows_se_lisent() {
    let liste = listee(
        "a.zip",
        &zip_brut(
            &[
                ZipBrut::new(b"Photos\\", 0),
                ZipBrut::new(b"Photos\\a.jpg", 7),
            ],
            2,
        ),
    )
    .unwrap();
    assert_eq!(
        liste.entrees,
        [dossier("Photos/"), fichier("Photos/a.jpg", 7)]
    );
}

/// Un chemin qui sort du dossier se montre : c'est ce qu'il faut voir avant d'extraire.
#[test]
fn un_chemin_qui_sort_se_montre_tel_quel() {
    assert_eq!(
        montres(&[b"../../secret.txt", b"/etc/passwd", b"C:/Windows/a.dll"]),
        [
            "/etc/",
            "C:/Windows/",
            "/etc/passwd",
            "../../secret.txt",
            "C:/Windows/a.dll"
        ]
    );
}

#[test]
fn un_nom_trompeur_tient_sur_une_ligne() {
    let trompeur = "facture\u{202E}fdp.exe\r\n\u{2066}b\u{2028}\u{7}";
    let vus = montres(&[trompeur.as_bytes()]);
    let r = '\u{FFFD}';
    assert_eq!(vus, [format!("facture{r}fdp.exe{r}{r}{r}b{r}{r}")]);
}

/// Un nom de 60 000 octets garde son début et sa fin.
#[test]
fn un_nom_demesure_s_abrege() {
    let long = format!("debut{}fin.txt", "é".repeat(30_000));
    let vus = montres(&[long.as_bytes()]);
    assert!(vus[0].chars().count() <= NOM_MAX, "{}", vus[0].len());
    assert!(vus[0].starts_with("debut") && vus[0].ends_with("fin.txt"));
    assert!(vus[0].contains('…'));
}

/// Un nom invisible à l'œil se voit : deux noms différents ne se montrent pas identiques. Un émoji
/// composé garde ses liaisons.
#[test]
fn un_signe_invisible_se_voit() {
    let r = '\u{FFFD}';
    for c in [
        '\u{200B}', '\u{200C}', '\u{200D}', '\u{2060}', '\u{FEFF}', '\u{AD}', '\u{3164}',
    ] {
        let vus = montres(&[format!("a{c}b.txt").as_bytes()]);
        assert_eq!(vus, [format!("a{r}b.txt")], "{c:?}");
    }
    let composes = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} \u{1F469}\u{1F3FD}\u{200D}\u{1F680} \
                    \u{1F3F3}\u{FE0F}\u{200D}\u{1F308} \u{1F926}\u{200D}\u{2642}\u{FE0F}.png";
    assert_eq!(montres(&[composes.as_bytes()]), [composes]);
    // Une liaison au bord d'un émoji ne lie rien.
    assert_eq!(
        montres(&["\u{1F468}\u{200D}.txt".as_bytes()]),
        [format!("\u{1F468}{r}.txt")]
    );
}

/// Ce que montre un zip de ces noms, et son total.
fn montre(noms: &[&str]) -> (Vec<String>, Option<u64>) {
    let entrees: Vec<ZipBrut> = noms.iter().map(|n| ZipBrut::new(n.as_bytes(), 0)).collect();
    let liste = listee("a.zip", &zip_brut(&entrees, noms.len() as u64)).unwrap();
    (chemins(&liste), liste.total)
}

/// Un dossier que rien ne déclare se montre et se compte une fois, comme s'il l'était : le même
/// contenu donne la même liste, quel que soit l'outil (R411).
#[test]
fn un_dossier_implicite_se_compte_une_fois() {
    let attendu = ["a/", "a/b/", "a/b/deux.txt", "a/b/un.txt"].map(String::from);
    let attendu = (attendu.to_vec(), Some(4));
    for noms in [
        // Jamais déclarés ; déclarés avant, après, deux fois ; à la façon de Windows.
        &["a/b/un.txt", "a/b/deux.txt"][..],
        &["a/", "a/b/", "a/b/un.txt", "a/b/deux.txt"],
        &["a/b/un.txt", "a/b/deux.txt", "a/b/", "a/"],
        &["a/b/", "a/b/un.txt", "a/b/", "a/b/deux.txt"],
        &["a\\b\\un.txt", "a/b\\", "a/b/deux.txt"],
        &["./a/b/un.txt", "a//b/", "a/./b/", "a/b/deux.txt"],
    ] {
        assert_eq!(montre(noms), attendu, "{noms:?}");
    }

    // Un tar déclare un dossier par son genre, avec ou sans « / » ; la racine « ./ » n'en est pas un.
    let octets = [
        entete_tar(b"./", b'5', 0),
        entete_tar(b"./a/b/un.txt", b'0', 0),
        entete_tar(b"./a/b", b'5', 0),
        entete_tar(b"./a/b/deux.txt", b'0', 0),
        entete_tar(b"./a/", b'5', 0),
        vec![0; 1024],
    ]
    .concat();
    let liste = listee("a.tar", &octets).unwrap();
    assert_eq!((chemins(&liste), liste.total), attendu);
}

/// Ni « .. », ni « . », ni une racine ne sont des dossiers de l'archive.
#[test]
fn une_racine_ne_fait_pas_de_dossier() {
    for (nom, dossiers) in [
        ("../../secret.txt", &[][..]),
        ("a/../b.txt", &[]),
        ("../x/b.txt", &["../x/"]),
        ("/passwd", &[]),
        ("/etc/passwd", &["/etc/"]),
        ("C:/a.dll", &[]),
        ("C:\\Windows\\a.dll", &["C:/Windows/"]),
        ("//serveur/partage/a.txt", &[]),
        ("//serveur/partage/b/a.txt", &["//serveur/partage/b/"]),
    ] {
        let mut attendu: Vec<String> = dossiers.iter().map(|d| (*d).to_owned()).collect();
        attendu.push(nom.replace('\\', "/"));
        let total = attendu.len() as u64;
        assert_eq!(montre(&[nom]), (attendu, Some(total)), "{nom}");
    }
}

/// Les noms longs du tar : l'extension GNU, celle de PAX (qui porte aussi la taille).
#[test]
fn les_noms_longs_du_tar_se_lisent() {
    let long = format!("{}/été.txt", "d".repeat(150));
    let pax = |cle: &str, valeur: &str| {
        let suite = format!(" {cle}={valeur}\n");
        let mut n = suite.len();
        while n != suite.len() + n.to_string().len() {
            n = suite.len() + n.to_string().len();
        }
        format!("{n}{suite}")
    };
    let extension = pax("path", &long) + &pax("size", "600");
    let mut nul = long.clone().into_bytes();
    nul.push(0);
    let octets = [
        entete_tar(b"././@LongLink", b'L', nul.len() as u64),
        blocs(&nul),
        entete_tar(b"court", b'0', 3),
        blocs(b"abc"),
        entete_tar(b"PaxHeader/x", b'x', extension.len() as u64),
        blocs(extension.as_bytes()),
        // La taille de l'en-tête ment : celle de PAX l'emporte.
        entete_tar(b"court", b'0', 0),
        blocs(&[b'x'; 600]),
        entete_tar(b"apres.txt", b'0', 0),
        entete_tar(b"lien", b'2', 0),
        vec![0; 1024],
    ]
    .concat();
    for (nom, octets) in [("a.tar", octets.clone()), ("a.tar.gz", gz(&octets))] {
        let liste = listee(nom, &octets).unwrap();
        let mut attendues = vec![
            dossier(&long.replace("été.txt", "")),
            fichier("apres.txt", 0),
            fichier(&long, 3),
            fichier(&long, 600),
        ];
        let lien = EntreeArchive {
            taille: None,
            ..fichier("lien", 0)
        };
        attendues.push(lien);
        assert_eq!(liste.entrees, attendues, "{nom}");
    }
}
