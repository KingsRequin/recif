mod atelier;
mod echange;
mod fabriques;
mod mesures;

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use tempfile::TempDir;

use self::fabriques::{en_clair, pdf, pdf_compresse, pdf_compresse_long};
use super::*;

const PORTRAIT: &str = "/MediaBox [0 0 595 842]";

fn jeton() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(1)), 1)
}

fn perime() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(2)), 1)
}

/// Le bilan de deux pages A4 des rendus.
fn bilan() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../outils/rendus/medias/bilan.pdf")
}

fn donnee(nom: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/donnees")
        .join(nom)
}

/// COM pour le test, son dossier, et les octets écrits dedans.
fn ecrit(octets: &[u8]) -> (ComDuFil, TempDir, PathBuf) {
    let com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.pdf");
    fs::write(&chemin, octets).unwrap();
    (com, dossier, chemin)
}

fn echec_a_l_ouverture(octets: &[u8]) -> Echec {
    let (_com, _dossier, chemin) = ecrit(octets);
    Document::ouvrir(&chemin, &jeton()).expect_err("rien à montrer")
}

/// La fiche d'un PDF d'une page dont le dictionnaire est `info`, en clair puis compressé.
fn fiches(info: &[u8]) -> [(Option<String>, Option<String>); 2] {
    [pdf(&[PORTRAIT], info), pdf_compresse(&[PORTRAIT], info)].map(|octets| {
        let (_com, _dossier, chemin) = ecrit(&octets);
        let document = Document::ouvrir(&chemin, &jeton()).expect("Windows l'ouvre");
        (document.titre.clone(), document.auteur.clone())
    })
}

fn pixel(image: &ImageRgba, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * image.largeur + x) * 4) as usize;
    image.pixels[i..i + 4].try_into().unwrap()
}

const BLANC: [u8; 4] = [255; 4];
const NOIR: [u8; 4] = [0, 0, 0, 255];

#[test]
fn pdf_compte_ses_pages() {
    let _com = ComDuFil::initialiser().unwrap();
    let document = Document::ouvrir(&bilan(), &jeton()).unwrap();
    assert_eq!(document.tailles().len(), 2);
    assert_eq!(document.titre.as_deref(), Some("Bilan 2026"));
    assert_eq!(document.auteur, None);
}

#[test]
fn page_rendue_a_la_largeur_demandee() {
    let _com = ComDuFil::initialiser().unwrap();
    let document = Document::ouvrir(&bilan(), &jeton()).unwrap();
    for taille in [(600, 849), (900, 1274), (37, 52), (1800, 2547)] {
        let image = document.page(0, taille, &jeton()).unwrap();
        assert_eq!((image.largeur, image.hauteur), taille);
        assert_eq!(pixel(&image, 0, 0), BLANC, "du papier");
    }
    // Le deuxième bâton du bilan, de sa couleur.
    let image = document.page(0, (595, 842), &jeton()).unwrap();
    assert_eq!(pixel(&image, 180, 250), [33, 212, 196, 255]);
    // Une page au-delà de la dernière n'est rien.
    let absente = document.page(2, (600, 849), &jeton());
    assert_eq!(absente.unwrap_err(), Echec::Illisible);
}

#[test]
fn chaque_page_dit_ses_dimensions_telles_qu_on_la_voit() {
    let (_com, _dossier, chemin) = ecrit(&pdf(
        &[
            PORTRAIT,
            "/MediaBox [0 0 842 595]",
            "/MediaBox [0 0 100 300]",
            "/MediaBox [0 0 595 842] /Rotate 90",
        ],
        b"",
    ));
    let document = Document::ouvrir(&chemin, &jeton()).unwrap();
    let rapports: Vec<f32> = document.tailles().iter().map(|(l, h)| h / l).collect();
    for (lu, attendu) in rapports.iter().zip([1.415, 0.7067, 3.0, 0.7067]) {
        assert!((lu - attendu).abs() < 0.002, "{rapports:?}");
    }
    // Tournée d'un quart, sa case du coin bas gauche passe en haut à gauche.
    let image = document.page(3, (842, 595), &jeton()).unwrap();
    assert_eq!(pixel(&image, 10, 10), NOIR);
    assert_eq!(pixel(&image, 10, 585), BLANC);
}

#[test]
fn pdf_casse_dit_illisible() {
    assert_eq!(echec_a_l_ouverture(b"%PDF-1.4\n"), Echec::Illisible);
    assert_eq!(echec_a_l_ouverture(b"pas un PDF"), Echec::Illisible);
    assert_eq!(echec_a_l_ouverture(b""), Echec::Vide);
    let entier = pdf(&[PORTRAIT; 3], b"/Title (a)");
    // Coupé n'importe où : lu en partie ou refusé, sans panique ni blocage.
    for coupe in (0..entier.len()).step_by(entier.len() / 20) {
        let (_com, _dossier, chemin) = ecrit(&entier[..coupe]);
        if let Ok(document) = Document::ouvrir(&chemin, &jeton()) {
            let _ = document.page(0, (60, 85), &jeton());
        }
    }
    let _com = ComDuFil::initialiser().unwrap();
    let absent = Document::ouvrir(Path::new(r"C:\absent\a.pdf"), &jeton());
    assert_eq!(absent.unwrap_err(), Echec::Illisible);
}

#[test]
fn mot_de_passe_requis_dit_protege() {
    assert_eq!(echec_de_hresult(0x8007_052B_u32 as i32), Echec::Protege);
    assert_eq!(echec_de_hresult(0x8000_4005_u32 as i32), Echec::Illisible);
    let _com = ComDuFil::initialiser().unwrap();
    for nom in ["protege.pdf", "protege-r6.pdf"] {
        let protege = Document::ouvrir(&donnee(nom), &jeton());
        assert_eq!(protege.unwrap_err(), Echec::Protege, "{nom}");
    }
    // Verrouillé contre la copie seulement : il se lit, son titre reste chiffré.
    let verrouille = Document::ouvrir(&donnee("verrouille.pdf"), &jeton()).unwrap();
    assert_eq!((verrouille.tailles().len(), &verrouille.titre), (2, &None));
    assert!(verrouille.page(0, (600, 849), &jeton()).is_ok());
}

#[test]
fn une_page_abimee_laisse_les_autres() {
    // La deuxième page n'a pas de dimensions possibles.
    let (_com, _dossier, chemin) = ecrit(&pdf(
        &[PORTRAIT, "/MediaBox [0 0 0 0] /Contents 99 0 R", PORTRAIT],
        b"",
    ));
    let document = Document::ouvrir(&chemin, &jeton()).unwrap();
    assert_eq!(document.tailles().len(), 3);
    // Windows lui donne une feuille à lui, blanche : le contenu annoncé n'existe pas.
    let (l, h) = document.tailles()[1];
    assert!(l > 0.0 && h > 0.0, "{l} × {h}");
    let abimee = document.page(1, (60, 85), &jeton()).unwrap();
    assert!(abimee.pixels.iter().all(|&o| o == 255));
    for page in [0, 2] {
        let image = document.page(page, (595, 842), &jeton()).unwrap();
        assert_eq!(pixel(&image, 10, 830), NOIR, "page {page}");
    }
}

#[test]
fn un_pdf_s_ouvre_quel_que_soit_son_chemin() {
    let (_com, dossier, chemin) = ecrit(&pdf(&[PORTRAIT], b""));
    let ouvre = |chemin: &Path| {
        let document = Document::ouvrir(chemin, &jeton())
            .unwrap_or_else(|e| panic!("{} : {e:?}", chemin.display()));
        assert!(document.page(0, (60, 85), &jeton()).is_ok());
    };
    ouvre(&chemin);
    let prefixe = PathBuf::from(format!(r"\\?\{}", chemin.display()));
    ouvre(&prefixe);
    let long = dossier.path().join("d".repeat(120)).join("e".repeat(120));
    fs::create_dir_all(&long).unwrap();
    let long = long.join("a#%20é.pdf");
    fs::copy(&chemin, &long).unwrap();
    assert!(long.as_os_str().len() > 260);
    ouvre(&long);
    let statut = std::process::Command::new("attrib")
        .args(["+h", "+s", "+r"])
        .arg(&chemin)
        .creation_flags(0x0800_0000)
        .status();
    assert!(statut.unwrap().success());
    ouvre(&chemin);
    // Sans quoi le dossier temporaire ne s'efface pas.
    let mut droits = fs::metadata(&chemin).unwrap().permissions();
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "sous Windows seulement"
    )]
    droits.set_readonly(false);
    fs::set_permissions(&chemin, droits).unwrap();
}

#[test]
fn un_pdf_montre_reste_libre() {
    let (_com, dossier, chemin) = ecrit(&fs::read(bilan()).unwrap());
    let document = Document::ouvrir(&chemin, &jeton()).unwrap();
    document.page(0, (600, 849), &jeton()).unwrap();
    assert!(!document.source.est_ouvert(), "refermé entre deux lectures");
    // Le dossier qui le porte se renomme, ce qu'un seul fichier ouvert dedans empêcherait.
    let porte = dossier.path().join("porte");
    fs::create_dir(&porte).unwrap();
    let dedans = porte.join("b.pdf");
    fs::rename(&chemin, &dedans).expect("il se déplace");
    let autre = Document::ouvrir(&dedans, &jeton()).unwrap();
    let ailleurs = dossier.path().join("ailleurs");
    fs::rename(&porte, &ailleurs).expect("son dossier se renomme");
    let _ = autre.page(1, (600, 849), &jeton());
    // Pendant une lecture aussi, il se réécrit, se remplace, se renomme et se supprime.
    let ici = ailleurs.join("b.pdf");
    let document = Document::ouvrir(&ici, &jeton()).unwrap();
    let tenue = document.source.tenir();
    document.page(0, (600, 849), &jeton()).unwrap();
    assert!(document.source.est_ouvert());
    fs::write(&ici, b"%PDF-1.4\nautre").expect("il se réécrit");
    let neuf = ailleurs.join("neuf.pdf");
    fs::write(&neuf, b"neuf").unwrap();
    fs::rename(&neuf, &ici).expect("il se remplace");
    let renomme = ailleurs.join("c.pdf");
    fs::rename(&ici, &renomme).expect("il se renomme");
    fs::remove_file(&renomme).expect("il se supprime");
    drop(tenue);
    assert!(!document.source.est_ouvert());
}

#[test]
fn un_fichier_reecrit_n_est_plus_le_document() {
    // Assez de pages pour que Windows n'ait pas tout lu à l'ouverture.
    let (_com, _dossier, chemin) = ecrit(&pdf(&[PORTRAIT; 400], b""));
    let document = Document::ouvrir(&chemin, &jeton()).unwrap();
    fs::write(&chemin, pdf(&[PORTRAIT; 399], b"")).unwrap();
    let mut octets = [0; 16];
    assert!(document.source.lire(0, &mut octets).is_err());
    let _ = document.page(399, (60, 85), &jeton());
}

#[test]
fn une_lecture_annulee_s_arrete() {
    let _com = ComDuFil::initialiser().unwrap();
    let annulee = Document::ouvrir(&bilan(), &perime());
    assert_eq!(annulee.unwrap_err(), Echec::Annule);
    let document = Document::ouvrir(&bilan(), &jeton()).unwrap();
    let annulee = document.page(0, (600, 849), &perime());
    assert_eq!(annulee.unwrap_err(), Echec::Annule);
    // Avant même de demander la page à Windows, qui n'a pas celle-ci.
    let annulee = document.page(99, (600, 849), &perime());
    assert_eq!(annulee.unwrap_err(), Echec::Annule);
}

#[test]
fn le_titre_et_l_auteur_se_lisent_en_clair_et_compresses() {
    let cas: [(&[u8], Option<&str>, Option<&str>); 10] = [
        // Un texte UTF-16 échappe aussi ses octets : « č » est 01 0D, « ĉ » 01 09, « Ċ » 01 0A,
        // « Ĉ » 01 08 et « Č » 01 0C.
        (
            b"/Title (\xFE\xFF\x01\\r\x01\\t\x01\\n\x01\\b\x01\\f) /Author (a\\nb\\tc)",
            Some("čĉĊĈČ"),
            Some("a b c"),
        ),
        (
            b"/Title (Un titre) /Author (Une autrice)",
            Some("Un titre"),
            Some("Une autrice"),
        ),
        (b"/Author(A)/Title(T)", Some("T"), Some("A")),
        (b"", None, None),
        (b"/Title () /Author ( \\n )", None, None),
        (
            b"/Title (a \\(b\\) (c)\\\r\n d\\351\\040e)",
            Some("a (b) (c) dé e"),
            None,
        ),
        (
            b"/Title <FEFF00C9007400E90020D83DDC20>",
            Some("Été 🐠"),
            None,
        ),
        (
            b"/Title <E974E9 2> /Author (\xEF\xBB\xBF\xC3\xA9t\xC3\xA9)",
            Some("été"),
            Some("été"),
        ),
        (
            b"/Title (\x80 \xA0 \x9C) /Keywords [(a) << /b [1 2 0 R] >> true]",
            Some("• € œ"),
            None,
        ),
        (
            b"/Title (ligne 1\nligne\t2) /Author 12",
            Some("ligne 1 ligne 2"),
            None,
        ),
    ];
    for (info, titre, auteur) in cas {
        let attendu = (titre.map(str::to_owned), auteur.map(str::to_owned));
        let [clair, compresse] = fiches(info);
        assert_eq!(clair, attendu, "{:?}", String::from_utf8_lossy(info));
        assert_eq!(compresse, attendu, "{:?}", String::from_utf8_lossy(info));
    }
}

#[test]
fn une_ancienne_table_illisible_laisse_ce_que_dit_la_recente() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.pdf");
    let source = |fin: &str| {
        let objets = fabriques::objets(&[PORTRAIT], b"/Title (Un titre)");
        fs::write(&chemin, en_clair(&objets, fin)).unwrap();
        Source::nouvelle(&chemin).unwrap()
    };
    assert!(fiche::est_chiffre(&source("/Encrypt 3 0 R /Prev 12")));
    let claire = source("/Prev 12");
    assert!(!fiche::est_chiffre(&claire));
    assert_eq!(fiche::lire(&claire).0.as_deref(), Some("Un titre"));
}

#[test]
fn la_longueur_d_un_flux_se_lit_aussi_ailleurs() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.pdf");
    let titre = |longueur: &str| {
        let info = b"/Title (Un titre)";
        fs::write(
            &chemin,
            pdf_compresse_long(&[PORTRAIT], info, Some(longueur)),
        )
        .unwrap();
        fiche::lire(&Source::nouvelle(&chemin).unwrap()).0
    };
    assert_eq!(titre("LONG").as_deref(), Some("Un titre"));
    // Démesurée, d'un autre genre, ou elle-même ailleurs : pas de titre.
    for fausse in ["99999999999", "(a)", "8 0 R", "<< /Length 8 0 R >>"] {
        assert_eq!(titre(fausse), None, "{fausse}");
    }
}

#[test]
fn un_titre_sans_fin_tient_sur_une_ligne() {
    let info = [b"/Title (", &[b'a'; 9000][..], b")"].concat();
    for (titre, _) in fiches(&info) {
        assert_eq!(titre.unwrap().chars().count(), 300);
    }
}

#[test]
fn une_fiche_abimee_ne_bloque_ni_ne_panique() {
    let info = b"/Title (Un titre) /Author <FEFF0041>";
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.pdf");
    let lire = |octets: &[u8]| {
        fs::write(&chemin, octets).unwrap();
        fiche::lire(&Source::nouvelle(&chemin).unwrap())
    };
    for entier in [pdf(&[PORTRAIT], info), pdf_compresse(&[PORTRAIT], info)] {
        assert_eq!(lire(&entier).0.as_deref(), Some("Un titre"));
        for i in 0..entier.len() {
            let mut abime = entier.clone();
            abime[i] = abime[i].wrapping_add(1 + (i % 7) as u8);
            lire(&abime);
        }
    }
    // Des tables qui se suivent en rond, des suites et des dictionnaires sans fin.
    let rond = b"xref\n0 0\ntrailer\n<< /Prev 0 >>\nstartxref\n0\n";
    assert_eq!(lire(rond), (None, None));
    let suites = [b"xref\n", &b"0 0\n".repeat(100_000)[..], b"startxref\n0\n"].concat();
    assert_eq!(lire(&suites), (None, None));
    let profond = [
        b"xref\n0 0\ntrailer\n",
        &b"<</a".repeat(3000)[..],
        b"startxref\n0\n",
    ]
    .concat();
    assert_eq!(lire(&profond), (None, None));
    let immense = b"xref\n0 18446744073709551615\ntrailer\n<<>>\nstartxref\n0\n";
    assert_eq!(lire(immense), (None, None));
}
