//! Les listes d'archives : fabriquées par l'essai dans un dossier temporaire, sauf les RAR, que
//! rien de libre n'écrit (`tests/donnees`).

mod bornes;
mod copies;
mod creer;
mod enfant;
mod extraction;
mod fabriques;
mod hostiles;
pub(crate) mod mesures;
mod noms;
mod rar;

use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use self::fabriques::{
    EXEMPLE, donnees, gz, sept_z, sept_z_chiffre, tar, tar_de, xz, zip, zip_de, zst,
};
use super::*;

/// Un jeton que rien ne périme.
fn jeton() -> Jeton {
    Jeton::new(Default::default(), 0)
}

fn jeton_perime() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(2)), 1)
}

/// Les octets d'une archive, posés sous le nom `nom` dans un dossier à eux.
struct Posee {
    dossier: tempfile::TempDir,
    chemin: PathBuf,
}

fn poser(nom: &str, octets: &[u8]) -> Posee {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join(nom);
    fs::write(&chemin, octets).unwrap();
    Posee { dossier, chemin }
}

fn listee(nom: &str, octets: &[u8]) -> Result<ListeArchive, Echec> {
    lister(&poser(nom, octets).chemin, &jeton())
}

fn dossier(chemin: &str) -> EntreeArchive {
    EntreeArchive {
        chemin: chemin.to_owned(),
        est_dossier: true,
        taille: None,
    }
}

fn fichier(chemin: &str, taille: u64) -> EntreeArchive {
    EntreeArchive {
        chemin: chemin.to_owned(),
        est_dossier: false,
        taille: Some(taille),
    }
}

/// Ce que l'archive d'exemple montre, dans l'ordre.
fn exemple() -> Vec<EntreeArchive> {
    vec![
        dossier("Photos/"),
        fichier("notes.txt", 10),
        fichier("Photos/plage.jpg", 2_100),
    ]
}

#[test]
fn zip_liste_sans_extraire() {
    let posee = poser("exemple.zip", &zip(&EXEMPLE));
    let liste = lister(&posee.chemin, &jeton()).unwrap();
    assert_eq!(liste.entrees, exemple());
    assert_eq!(liste.total, Some(3));
    assert_eq!(liste.taille_totale, Some(2_110));
    assert_eq!(liste.format, "ZIP");
    assert_eq!(fs::read_dir(posee.dossier.path()).unwrap().count(), 1);
}

#[test]
fn sept_z_liste() {
    let liste = listee("exemple.7z", &sept_z(&EXEMPLE)).unwrap();
    assert_eq!(liste.entrees, exemple());
    assert_eq!(liste.total, Some(3));
    assert_eq!(liste.taille_totale, Some(2_110));
    assert_eq!(liste.format, "7z");
}

#[test]
fn sept_z_chiffre_dit_protege() {
    let octets = sept_z_chiffre(&EXEMPLE);
    assert_eq!(listee("secret.7z", &octets), Err(Echec::Protege));
}

#[test]
fn rar_liste() {
    let liste = lister(&donnees("version.rar"), &jeton()).unwrap();
    let noms: Vec<&str> = liste.entrees.iter().map(|e| e.chemin.as_str()).collect();
    assert_eq!(noms, ["VERSION"]);
    assert!(!liste.entrees[0].est_dossier);
    assert_eq!(liste.total, Some(1));
    assert_eq!(liste.taille_totale, liste.entrees[0].taille);
    assert_eq!(liste.format, "RAR");
}

#[test]
fn rar_chiffre_dit_protege() {
    let lue = lister(&donnees("comment-hpw-password.rar"), &jeton());
    assert_eq!(lue, Err(Echec::Protege));
}

/// Le premier volume seul : ce qu'il contient se montre, sans prétendre que c'est tout.
#[test]
fn rar_sans_son_volume_suivant_dit_au_moins() {
    let liste = lister(&donnees("archive.part1.rar"), &jeton()).unwrap();
    let fichiers = liste.entrees.iter().filter(|e| !e.est_dossier);
    let noms: Vec<&str> = fichiers.map(|e| e.chemin.as_str()).collect();
    // La dernière est coupée entre les deux volumes : elle se montre aussi.
    assert_eq!(noms.len(), 7);
    assert_eq!(noms.last(), Some(&"vendor/unrar/archive.cpp"));
    assert_eq!((liste.total, liste.taille_totale), (None, None));
}

#[test]
fn tar_gz_xz_zst_listes() {
    let brut = tar(&EXEMPLE);
    for (nom, format, octets) in [
        ("a.tar", "TAR", brut.clone()),
        ("a.tar.gz", "TAR.GZ", gz(&brut)),
        ("a.TGZ", "TAR.GZ", gz(&brut)),
        ("a.tar.xz", "TAR.XZ", xz(&brut)),
        ("a.txz", "TAR.XZ", xz(&brut)),
        ("a.tar.zst", "TAR.ZST", zst(&brut)),
    ] {
        let liste = listee(nom, &octets).unwrap_or_else(|e| panic!("{nom} : {e:?}"));
        assert_eq!(liste.entrees, exemple(), "{nom}");
        assert_eq!(liste.total, Some(3), "{nom}");
        assert_eq!(liste.taille_totale, Some(2_110), "{nom}");
        assert_eq!(liste.format, format, "{nom}");
    }
}

/// Un `.tar.gz`, `.tar.xz` ou `.tar.zst` peut se suivre en plusieurs morceaux (`pigz`, `xz -T`,
/// `zstd -T`), et un `.tar.zst` contenir des trames à sauter.
#[test]
fn compresse_en_plusieurs_morceaux_se_lit_en_entier() {
    let brut = tar(&EXEMPLE);
    let (a, b) = brut.split_at(700);
    let sautee = [
        &0x184D_2A50_u32.to_le_bytes()[..],
        &5_u32.to_le_bytes(),
        b"12345",
    ]
    .concat();
    for (nom, octets) in [
        ("a.tar.gz", [gz(a), gz(b)].concat()),
        ("a.tar.xz", [xz(a), xz(b)].concat()),
        (
            "a.tar.zst",
            [sautee.clone(), zst(a), sautee, zst(b)].concat(),
        ),
    ] {
        let liste = listee(nom, &octets).unwrap_or_else(|e| panic!("{nom} : {e:?}"));
        assert_eq!(liste.entrees, exemple(), "{nom}");
        assert_eq!(liste.total, Some(3), "{nom}");
    }
}

#[test]
fn archive_bornee_a_2000_entrees() {
    let liste = listee("grande.zip", &zip_de(2_500)).unwrap();
    assert_eq!(liste.entrees.len(), ENTREES_MAX);
    assert_eq!(liste.total, Some(2_500));
    assert_eq!(liste.taille_totale, Some(2_500));
    // Les premières dans l'ordre naturel, pas dans celui de l'archive (à l'envers).
    assert_eq!(liste.entrees[0].chemin, "f0.txt");
    assert_eq!(liste.entrees[1_999].chemin, "f1999.txt");
}

#[test]
fn tar_coupe_dit_au_moins() {
    let liste = listee("grand.tar.gz", &gz(&tar_de(2_500))).unwrap();
    assert_eq!(liste.entrees.len(), ENTREES_MAX);
    assert_eq!((liste.total, liste.taille_totale), (None, None));
    // Juste à la borne, rien n'est coupé.
    let liste = listee("juste.tar.gz", &gz(&tar_de(ENTREES_MAX))).unwrap();
    assert_eq!(liste.total, Some(ENTREES_MAX as u64));
}

#[test]
fn archive_corrompue_dit_illisible() {
    let hasard: Vec<u8> = (0..100_u32).map(|i| (i * 167 + 41) as u8).collect();
    for nom in [
        "x.zip",
        "x.7z",
        "x.rar",
        "x.tar",
        "x.tar.gz",
        "x.tar.xz",
        "x.tar.zst",
    ] {
        assert_eq!(listee(nom, &hasard), Err(Echec::Illisible), "{nom}");
        assert_eq!(listee(nom, b""), Err(Echec::Vide), "{nom} vide");
    }
    // L'extension ment : la signature n'est pas la sienne.
    let brut = tar(&EXEMPLE);
    assert_eq!(listee("x.zip", &brut), Err(Echec::Illisible));
    assert_eq!(listee("x.rar", &zip(&EXEMPLE)), Err(Echec::Illisible));
}

/// Un téléchargement interrompu : le début se montre.
#[test]
fn tar_tronque_montre_son_debut() {
    let brut = tar(&EXEMPLE);
    let coupe = &brut[..2_000];
    for (nom, octets) in [("a.tar", coupe.to_vec()), ("a.tar.gz", gz(coupe))] {
        let liste = listee(nom, &octets).unwrap_or_else(|e| panic!("{nom} : {e:?}"));
        assert_eq!(liste.entrees.len(), 2, "{nom}");
        assert_eq!(liste.total, None, "{nom}");
    }
}

#[test]
fn archive_annulee_entre_deux_entrees() {
    let brut = tar(&EXEMPLE);
    for (nom, octets) in [
        ("x.zip", zip(&EXEMPLE)),
        ("x.7z", sept_z(&EXEMPLE)),
        ("x.tar", brut.clone()),
        ("x.tar.gz", gz(&brut)),
        ("x.tar.xz", xz(&brut)),
        ("x.tar.zst", zst(&brut)),
        ("x.rar", fs::read(donnees("version.rar")).unwrap()),
    ] {
        let posee = poser(nom, &octets);
        assert_eq!(
            lister(&posee.chemin, &jeton_perime()),
            Err(Echec::Annule),
            "{nom}"
        );
    }
}

/// La source d'un lecteur garde tous les partages : ouverte, l'archive se renomme et se supprime.
#[test]
fn une_archive_ouverte_se_renomme_et_se_supprime() {
    let posee = poser("a.zip", &zip(&EXEMPLE));
    let mut source = Source::ouvrir(&posee.chemin, &jeton()).unwrap();
    let ailleurs = posee.dossier.path().join("b.zip");
    fs::rename(&posee.chemin, &ailleurs).unwrap();
    fs::remove_file(&ailleurs).unwrap();
    let mut debut = [0; 2];
    source.read_exact(&mut debut).unwrap();
    assert_eq!(&debut, b"PK");
}

/// UnRAR ouvre sans partager la suppression : le temps de la lecture, l'archive ne se renomme
/// pas ; elle est refermée dès que la liste est lue, même quand la lecture échoue.
#[test]
fn un_rar_se_libere_des_que_sa_liste_est_lue() {
    for (modele, attendu) in [
        ("version.rar", Ok(1)),
        ("archive.part1.rar", Ok(7)),
        ("comment-hpw-password.rar", Err(Echec::Protege)),
    ] {
        let posee = poser("a.rar", &fs::read(donnees(modele)).unwrap());
        let ailleurs = posee.dossier.path().join("b.rar");
        let ouverte = unrar::Archive::new(&posee.chemin).open_for_listing();
        if ouverte.is_ok() {
            assert!(fs::rename(&posee.chemin, &ailleurs).is_err(), "{modele}");
        }
        drop(ouverte);
        let lue = lister(&posee.chemin, &jeton());
        let lue = lue.map(|l| l.entrees.iter().filter(|e| !e.est_dossier).count());
        assert_eq!(lue, attendu, "{modele}");
        // Un accès exclusif : plus personne ne tient le fichier.
        use std::os::windows::fs::OpenOptionsExt;
        File::options()
            .read(true)
            .share_mode(0)
            .open(&posee.chemin)
            .unwrap();
        fs::rename(&posee.chemin, &ailleurs).unwrap();
        fs::remove_file(&ailleurs).unwrap();
    }
}

#[test]
fn un_zip_d_un_autre_nom_se_liste() {
    for nom in ["appli.APK", "outil.jar", "livre.epub", "album.cbz"] {
        let liste = listee(nom, &zip(&EXEMPLE)).expect(nom);
        assert_eq!((liste.entrees, liste.format), (exemple(), "ZIP"), "{nom}");
    }
}

/// Une bande dessinée porte souvent le nom d'un autre format : ses premiers octets décident.
#[test]
fn une_bande_dessinee_se_lit_selon_ses_octets() {
    let rar = fs::read(donnees("version.rar")).unwrap();
    let contenus = [
        (zip(&EXEMPLE), "ZIP"),
        (sept_z(&EXEMPLE), "7z"),
        (rar, "RAR"),
    ];
    for nom in ["album.cbz", "album.cbr", "album.cb7"] {
        for (octets, format) in &contenus {
            let liste = listee(nom, octets).unwrap_or_else(|e| panic!("{nom}, {format} : {e:?}"));
            assert_eq!(liste.format, *format, "{nom}");
        }
        assert_eq!(listee(nom, b"ni l'un ni l'autre"), Err(Echec::Illisible));
    }
}
