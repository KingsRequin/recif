//! Les textes de l'aperçu : ce que l'aiguillage en lit, ce que la fenêtre en reçoit, où mènent
//! les liens d'un Markdown, et ce qui ne les relit pas.

use std::fs;
use std::rc::Rc;
use std::sync::atomic::AtomicU64;

use recif_apercu::texte::{Role, TexteLu, lire_markdown, lire_texte};
use recif_ui::{GenreVue, LigneVue};
use slint::Model;

use super::*;
use crate::apercu::lien::{SuiteDuLien, suite_du_lien};
use crate::apercu::texte::{ModeleBlocs, ModeleLignes};
use crate::apercu::{lecteurs, modele};
use crate::exterieur::{self, Exterieur, Fictif, Programme, SiEchec};

fn jeton() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(1)), 1)
}

/// Écrit `contenu` sous le nom `nom` et le lit comme l'ouvrier de l'aperçu.
fn lire(nom: &str, contenu: impl AsRef<[u8]>, genre: Genre) -> (Result<Lu, Echec>, Vec<Info>) {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join(nom);
    fs::write(&chemin, contenu).unwrap();
    lecteurs::lire(&demande(chemin, genre, contenu_du_banc()), &jeton())
}

fn contenu_du_banc() -> Quoi {
    super::contenu(CADRE)
}

/// Un dossier de liens : un guide, des fichiers qui ne se lancent pas, un dossier au nom de PDF.
fn dossier_de_liens() -> tempfile::TempDir {
    let dossier = tempfile::tempdir().unwrap();
    fs::create_dir_all(dossier.path().join("docs/x.pdf")).unwrap();
    for nom in [
        "docs/guide.md",
        "installer.exe",
        "a.ps1",
        "a.lnk",
        "a.msi",
        "a.bat",
    ] {
        fs::write(dossier.path().join(nom), "x").unwrap();
    }
    dossier
}

/// La suite de `lien`, écrit dans le « lisez-moi.md » de `dossier`.
fn suite(dossier: &Path, lien: &str) -> Option<SuiteDuLien> {
    suite_du_lien(&dossier.join("lisez-moi.md"), lien)
}

/// Suit `lien` avec l'extérieur fictif ; rend ce qui s'est lancé.
fn suivre(dossier: &Path, lien: &str) -> Vec<Programme> {
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    if let Some(SuiteDuLien::Lancer(programme)) = suite(dossier, lien) {
        let si_echec: SiEchec = Arc::new(|avis| panic!("{avis}"));
        exterieur::avec(|e| e.lancer(programme, None, si_echec.into()));
    }
    fictif.lances.borrow().clone()
}

#[test]
fn lien_web_ouvert_par_l_exterieur() {
    assert_eq!(
        suivre(dossier_de_liens().path(), "https://exemple.fr"),
        [Programme::Adresse("https://exemple.fr".into())]
    );
}

#[test]
fn lien_relatif_ouvre_le_fichier_vise() {
    let dossier = dossier_de_liens();
    let dossier = dossier.path();
    assert_eq!(
        suivre(dossier, "docs/guide.md"),
        [Programme::Ouvrir(dossier.join("docs").join("guide.md"))]
    );
    assert_eq!(suivre(dossier, "#ancre"), []);
}

#[test]
fn un_lien_vers_un_programme_ne_lance_rien() {
    let dossier = dossier_de_liens();
    let dossier = dossier.path();
    for lien in ["installer.exe", "a.ps1", "a.lnk", "a.msi", "a.bat", "docs"] {
        assert_eq!(suivre(dossier, lien), [], "{lien}");
        assert_eq!(
            suite(dossier, lien),
            Some(SuiteDuLien::Montrer {
                chemin: dossier.join(lien),
                attributs: 0,
            })
        );
    }
    assert_eq!(suivre(dossier, "file:///C:/Windows/notepad.exe"), []);
}

#[test]
fn un_dossier_au_nom_de_document_se_montre() {
    let dossier = dossier_de_liens();
    assert_eq!(
        suite(dossier.path(), "docs/x.pdf"),
        Some(SuiteDuLien::Montrer {
            chemin: dossier.path().join("docs").join("x.pdf"),
            attributs: 0,
        })
    );
}

#[test]
fn un_lien_casse_se_dit() {
    let dossier = dossier_de_liens();
    for lien in [
        "parti.exe",
        "parti.md",
        "absent/parti.exe",
        "installer.exe/parti.md",
    ] {
        let Some(SuiteDuLien::Dire(avis)) = suite(dossier.path(), lien) else {
            panic!("{lien}");
        };
        assert!(avis.contains("parti."), "{avis}");
        assert!(avis.ends_with("qui n'existe pas."), "{avis}");
    }
}

#[test]
fn binaire_inconnu_garde_sa_fiche() {
    let (lu, infos) = lire("x.bin", [0; 1024], Genre::Autre);
    assert!(matches!(lu, Ok(Lu::Rien)), "{lu:?}");
    assert!(infos.is_empty());
}

#[test]
fn un_texte_inconnu_se_lit_avec_ses_infos() {
    let (lu, infos) = lire("x.zzz", "a\nb\n", Genre::Autre);
    assert!(matches!(lu, Ok(Lu::Texte(_))), "{lu:?}");
    let info = |libelle, valeur: &str| Info::new(libelle, valeur.to_owned());
    assert_eq!(infos, [info("Lignes", "2"), info("Encodage", "UTF-8")]);
    let (_, infos) = lire("x.json", "{\"a\":[1,2]}", Genre::Code);
    assert_eq!(
        infos,
        [
            info("Lignes", "1, remise en forme"),
            info("Encodage", "UTF-8"),
            info("Langage", "JSON"),
        ]
    );
    let (lu, infos) = lire("x.md", "# a\n\nb\n", Genre::Markdown);
    assert!(matches!(lu, Ok(Lu::Markdown(_))), "{lu:?}");
    assert_eq!(infos, [info("Lignes", "3"), info("Encodage", "UTF-8")]);
}

#[test]
fn chaque_genre_de_texte_reserve_la_place_de_ses_infos() {
    let immediates = lignes_au_plus(Genre::Archive, false);
    for (nom, contenu, genre) in [
        ("a.txt", "a", Genre::Texte),
        ("a.rs", "a", Genre::Code),
        ("a.toml", "a = 1", Genre::Autre),
        ("a.md", "a", Genre::Markdown),
    ] {
        let (_, infos) = lire(nom, contenu, genre);
        assert_eq!(
            infos.len(),
            lignes_au_plus(genre, false) - immediates,
            "{nom}"
        );
    }
}

/// Lit `contenu`, un texte de `D:\Photos`, par le vrai lecteur, et le tient pour montré.
fn texte_lu(contenu: &str) -> Arc<TexteLu> {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.rs");
    fs::write(&chemin, contenu).unwrap();
    Arc::new(lire_texte(&chemin, Genre::Code, &jeton()).unwrap())
}

fn etat(lu: Lu) -> EtatApercu {
    EtatApercu {
        sujet: Sujet::Fichier {
            element: element("a.rs", false),
            genre: Genre::Code,
        },
        lu: Some(Ok(lu)),
        ..EtatApercu::default()
    }
}

#[test]
fn la_vue_d_un_texte_ne_change_qu_avec_sa_lecture() {
    let lu = texte_lu("fn a() {}\n");
    let vue = modele::vue(&etat(Lu::Texte(Arc::clone(&lu))));
    assert_eq!(vue.genre, GenreVue::Texte);
    assert_eq!(vue, modele::vue(&etat(Lu::Texte(lu))));
    let autre = modele::vue(&etat(Lu::Texte(texte_lu("fn a() {}\n"))));
    assert_ne!(vue.texte, autre.texte, "une relecture repose les lignes");
}

/// Les morceaux de `ligne` : leur texte, leur colonne et leur rôle.
fn morceaux(ligne: &LigneVue) -> Vec<(String, i32, i32)> {
    ligne
        .morceaux
        .iter()
        .map(|m| (m.texte.to_string(), m.colonne, m.role))
        .collect()
}

#[test]
fn les_lignes_et_les_blocs_se_font_a_la_demande() {
    let source = format!("let é = \"日\"; // a\n{}", "x\n".repeat(2999));
    let lignes = ModeleLignes(texte_lu(&source));
    assert_eq!(lignes.row_count(), 2001, "2 000 lignes, et ce qui manque");
    let premiere = lignes.row_data(0).unwrap();
    assert_eq!(premiere.numero, 1);
    let morceaux = morceaux(&premiere);
    assert_eq!(morceaux[0], ("let".into(), 0, 1));
    let commentaire = morceaux.last().unwrap();
    assert_eq!(
        (commentaire.0.as_str(), commentaire.1, commentaire.2),
        ("// a", 14, 8),
        "un idéogramme prend deux colonnes"
    );
    assert_eq!(lignes.row_data(2000).unwrap().numero, 0);
    assert!(lignes.row_data(2001).is_none());

    // Un code de 40 lignes vient en trois tranches, d'un même numéro.
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.md");
    let code = "fn a() {}\n".repeat(40);
    fs::write(&chemin, format!("# T\n\n```rust\n{code}```\n")).unwrap();
    let lu = lire_markdown(&chemin, &jeton()).unwrap();
    let blocs: Vec<_> = ModeleBlocs::new(Arc::new(lu)).iter().collect();
    let tranches: Vec<_> = blocs
        .iter()
        .map(|b| (b.genre, b.numero, b.code.row_count(), b.premier, b.dernier))
        .collect();
    assert_eq!(
        tranches,
        [
            (0, 0, 0, true, true),
            (4, 1, 16, true, false),
            (4, 1, 16, false, false),
            (4, 1, 8, false, true),
        ]
    );
}

/// Deux couleurs se touchent au milieu d'un émoji composé : il reste entier, dans la première.
#[test]
fn un_signe_entre_deux_couleurs_reste_entier() {
    let famille = "👨\u{200D}👩\u{200D}👧";
    let mut lu = Arc::into_inner(texte_lu(&format!("a{famille}bc\n"))).unwrap();
    let (milieu, fin) = (1 + "👨".len(), lu.lignes[0].texte.len());
    lu.lignes[0].morceaux = vec![(0..milieu, Role::MotCle), (milieu..fin, Role::Chaine)];
    let ligne = ModeleLignes(Arc::new(lu)).row_data(0).unwrap();
    let (mot, chaine) = (Role::MotCle as i32, Role::Chaine as i32);
    assert_eq!(
        morceaux(&ligne),
        [
            ("a".into(), 0, mot),
            (famille.into(), 1, mot),
            ("bc".into(), 3, chaine),
        ]
    );
    assert_eq!(ligne.colonnes, 5);
}

/// Le dessin d'un signe hindi ou tamoul déborde de ses colonnes : posé à part, il couvrirait la suite.
#[test]
fn une_ecriture_indienne_reste_d_un_seul_tenant() {
    for texte in [
        "hindi क\u{93F} fin",
        "tamoul க\u{BCA} fin",
        "khmer ក\u{17B6} fin",
        "birman က\u{1031} fin",
    ] {
        let ligne = ModeleLignes(texte_lu(&format!("// {texte}\n"))).row_data(0);
        let morceaux = morceaux(&ligne.unwrap());
        assert_eq!(morceaux.len(), 1, "{morceaux:?}");
    }
}

#[test]
fn un_texte_ne_se_relit_ni_en_grand_ni_redimensionne() {
    let texte = |genre, nom| Sujet::Fichier {
        element: element(nom, false),
        genre,
    };
    for (genre, nom) in [
        (Genre::Texte, "a.txt"),
        (Genre::Code, "a.rs"),
        (Genre::Markdown, "a.md"),
        (Genre::Autre, "a.zzz"),
    ] {
        let mut b = Banc::retenu();
        b.montrer(&texte(genre, nom));
        b.debut().lacher();
        let reponse = b.reponse();
        assert!(b.apercu.recevoir(reponse));
        b.apercu.ouvrir_en_grand();
        b.apercu.fermer_en_grand();
        b.apercu.carte(Some(carte((900, 300))), (900.0, 500.0), 1.5);
        assert!(b.apercu.attentes().is_empty(), "{nom}");
        assert_eq!(b.releve().len(), 1, "{nom} : une seule lecture");
    }
}
