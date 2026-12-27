//! La liste d'une archive (R281) : ce que l'aiguillage en lit, ce que la fenêtre en reçoit, et ce
//! qui ne la relit pas.

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;

use recif_apercu::archives::{ENTREES_MAX, EntreeArchive, ListeArchive};
use recif_core::famille::picto_de;
use recif_ui::{Famille as FamilleUi, GenreVue};
use slint::Model;

use super::*;
use crate::apercu::archive::{ModeleEntrees, coupe, morceaux, resume};
use crate::apercu::{lecteurs, modele};

fn jeton() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(1)), 1)
}

fn sujet(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Archive,
    }
}

fn lire(chemin: PathBuf) -> (Result<Lu, Echec>, Vec<Info>) {
    let demande = demande(chemin, Genre::Archive, super::contenu(CADRE));
    lecteurs::lire(&demande, &jeton())
}

fn entree(chemin: &str, taille: Option<u64>) -> EntreeArchive {
    EntreeArchive {
        chemin: chemin.to_owned(),
        est_dossier: chemin.ends_with('/'),
        taille,
    }
}

fn liste(entrees: Vec<EntreeArchive>, total: Option<u64>, octets: u64) -> ListeArchive {
    ListeArchive {
        entrees,
        total,
        taille_totale: total.map(|_| octets),
        format: "ZIP",
    }
}

/// Une liste de `montrees` fichiers, d'une archive de `total`.
fn liste_de(montrees: usize, total: Option<u64>, octets: u64) -> ListeArchive {
    let entrees = (0..montrees)
        .map(|i| entree(&format!("f{i}"), Some(1)))
        .collect();
    liste(entrees, total, octets)
}

#[test]
fn une_archive_se_lit_par_son_lecteur() {
    let depot = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for nom in ["sauvegarde.zip", "sauvegarde.tar.gz"] {
        let (lu, infos) = lire(depot.join("outils/rendus/medias").join(nom));
        let Ok(Lu::Archive(lue)) = lu else {
            panic!("{nom} : {lu:?}");
        };
        let chemins: Vec<&str> = lue.entrees.iter().map(|e| e.chemin.as_str()).collect();
        assert_eq!(
            chemins,
            ["projet/", "lisez-moi.md", "notes.txt", "projet/main.rs"]
        );
        assert!(infos.is_empty(), "la liste dit déjà tout");
    }
    let chiffree = "crates/recif-apercu/tests/donnees/comment-hpw-password.rar";
    let (lu, _) = lire(depot.join(chiffree));
    assert!(matches!(lu, Err(Echec::Protege)), "{lu:?}");
}

#[test]
fn le_resume_dit_combien_et_combien_cela_pese() {
    let mo = 47_395_635;
    assert_eq!(
        resume(&liste_de(128, Some(128), mo)),
        "128 éléments, 45,2 Mo une fois extraits"
    );
    assert_eq!(
        resume(&liste_de(1, Some(1), 10)),
        "1 élément, 10 o une fois extrait"
    );
    assert_eq!(
        resume(&liste_de(ENTREES_MAX, Some(100_000), mo)),
        "100 000 éléments, 45,2 Mo une fois extraits"
    );
    assert_eq!(
        resume(&liste_de(ENTREES_MAX, None, 0)),
        "Au moins 2 000 éléments"
    );
    assert_eq!(resume(&liste_de(1, None, 0)), "Au moins 1 élément");
    assert_eq!(resume(&liste_de(0, Some(0), 0)), "Archive vide");
}

#[test]
fn la_derniere_ligne_dit_ce_qui_manque() {
    assert_eq!(coupe(&liste_de(128, Some(128), 0)), "");
    assert_eq!(
        coupe(&liste_de(ENTREES_MAX, Some(100_000), 0)),
        "2 000 premiers éléments sur 100 000"
    );
    assert_eq!(
        coupe(&liste_de(ENTREES_MAX, None, 0)),
        "2 000 premiers éléments"
    );
    // Un tar coupé (R405) ou tronqué montre ce qu'il a lu.
    assert_eq!(coupe(&liste_de(37, None, 0)), "37 premiers éléments");
    assert_eq!(coupe(&liste_de(1, None, 0)), "Premier élément");
}

#[test]
fn chaque_element_a_son_picto_son_chemin_et_sa_taille() {
    let entrees = vec![
        entree("Photos/", None),
        entree("Photos/plage.jpg", Some(2_202_010)),
        entree("lien", None),
    ];
    let pictos = [picto_de("Photos", true), picto_de("plage.jpg", false)]
        .map(|nom| (nom, slint::Image::default()));
    let modele = |total| ModeleEntrees {
        liste: Arc::new(liste(entrees.clone(), total, 0)),
        pictos: HashMap::from(pictos.clone()),
    };
    let entier = modele(Some(3));
    let lignes: Vec<_> = entier
        .iter()
        .map(|e| {
            let chemin = [e.dossier, e.nom, e.fin].concat();
            (e.famille, chemin, e.taille.to_string())
        })
        .collect();
    assert_eq!(
        lignes,
        [
            (FamilleUi::Dossier, "Photos/".into(), String::new()),
            (FamilleUi::Image, "Photos/plage.jpg".into(), "2,1 Mo".into()),
            (FamilleUi::Autre, "lien".into(), String::new()),
        ]
    );
    // Coupée, une ligne de plus, au nom vide.
    let coupee = modele(None);
    assert_eq!(coupee.row_count(), 4);
    assert_eq!(coupee.row_data(3).unwrap().nom, "");
    assert!(coupee.row_data(4).is_none());
}

/// Ce que l'abrégé garde (R412) : le nom et son extension, ou le « / » d'un dossier.
#[test]
fn un_chemin_se_montre_en_trois_morceaux() {
    for (chemin, attendus) in [
        ("a.txt", ["", "a", ".txt"]),
        ("Photos/été/plage.jpg", ["Photos/été", "/plage", ".jpg"]),
        ("Photos/été/", ["Photos", "/été", "/"]),
        ("Photos/", ["", "Photos", "/"]),
        ("projet/.gitignore", ["projet", "/.gitignore", ""]),
        (
            "notes/version 1. finale",
            ["notes", "/version 1. finale", ""],
        ),
        ("a/point.", ["a", "/point.", ""]),
        ("a.b/LISEZMOI", ["a.b", "/LISEZMOI", ""]),
        ("/passwd", ["", "/passwd", ""]),
        ("../x.dll", ["..", "/x", ".dll"]),
        ("/", ["", "/", ""]),
    ] {
        assert_eq!(morceaux(chemin), attendus, "{chemin}");
    }
}

#[test]
fn la_vue_d_une_archive_ne_change_qu_avec_sa_lecture() {
    let etat = |lue: &Arc<ListeArchive>| EtatApercu {
        sujet: sujet("a.zip"),
        lu: Some(Ok(Lu::Archive(Arc::clone(lue)))),
        ..EtatApercu::default()
    };
    let lue = Arc::new(liste_de(3, Some(3), 3));
    let vue = modele::vue(&etat(&lue));
    assert_eq!(vue.genre, GenreVue::Archive);
    assert_eq!(vue, modele::vue(&etat(&lue)));
    let autre = modele::vue(&etat(&Arc::new(liste_de(3, Some(3), 3))));
    assert_ne!(vue.texte, autre.texte, "une relecture repose les lignes");
}

#[test]
fn une_archive_ne_se_relit_ni_en_grand_ni_redimensionnee() {
    let mut b = Banc::retenu();
    b.montrer(&sujet("a.zip"));
    let changer = |b: &mut Banc| {
        b.apercu.ouvrir_en_grand();
        b.apercu.fermer_en_grand();
        b.apercu.carte(Some(carte((900, 300))), (900.0, 500.0), 1.5);
        b.apercu.carte(Some(carte(CADRE)), EN_GRAND, 1.0);
    };
    // Pendant la lecture (un gros tar), puis une fois montrée.
    let lecture = b.debut();
    changer(&mut b);
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    changer(&mut b);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1, "une seule lecture");
}
