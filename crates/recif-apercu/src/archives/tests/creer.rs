//! La création : ce qui entre dans l'archive, ce qui n'y entre pas, et ce que l'extraction en rend.

use std::collections::BTreeMap;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use essais_par_regles::prelude::*;
use recif_sys::attributs;
use recif_sys::essais::jonction;

use super::extraction::{BORNES, Banc};
use super::*;
use crate::archives::creer::{Seuils, creer_avec};

/// Un dossier de sources, et l'endroit où l'archive s'écrit.
struct Atelier {
    dossier: tempfile::TempDir,
}

impl Atelier {
    fn new(elements: &[(&str, &[u8])]) -> Self {
        let dossier = tempfile::tempdir().unwrap();
        for (nom, contenu) in elements {
            let chemin = dossier.path().join(nom);
            if nom.ends_with('/') {
                fs::create_dir_all(chemin).unwrap();
            } else {
                fs::create_dir_all(chemin.parent().unwrap()).unwrap();
                fs::write(chemin, contenu).unwrap();
            }
        }
        Self { dossier }
    }

    fn chemin(&self, nom: &str) -> PathBuf {
        self.dossier.path().join(nom)
    }

    fn archive(&self) -> PathBuf {
        self.chemin("sortie.zip")
    }

    fn compresser(&self, sources: &[&str]) -> Result<Cree, EchecDeCreation> {
        let sources: Vec<_> = sources.iter().map(|nom| self.chemin(nom)).collect();
        self.avec(&a_compresser(&sources), &jeton(), &mut |_| {})
    }

    fn avec(
        &self,
        quoi: &ACompresser<'_>,
        jeton: &Jeton,
        avancee: &mut dyn FnMut(Avance),
    ) -> Result<Cree, EchecDeCreation> {
        let _ = fs::remove_file(self.archive());
        creer(quoi, &self.archive(), jeton, avancee)
    }

    /// Ce que l'extraction rend de l'archive.
    fn rendu(&self) -> (Banc, Extrait) {
        let banc = Banc::new("a.zip", &fs::read(self.archive()).unwrap());
        let extrait = banc.extraire(&BORNES, "").unwrap();
        (banc, extrait)
    }

    fn noms(&self) -> Vec<String> {
        let octets = fs::read(self.archive()).unwrap();
        let archive = ::zip::ZipArchive::new(std::io::Cursor::new(octets)).unwrap();
        archive
            .file_names()
            .map(|nom| nom.unwrap().into_owned())
            .collect()
    }
}

fn a_compresser(sources: &[PathBuf]) -> ACompresser<'_> {
    ACompresser {
        sources,
        sauf: |nom| nom == "sortie.zip",
        place: 1 << 20,
        nuage_accepte: false,
    }
}

fn nommes(noms: &[&str]) -> Nommes {
    Nommes {
        nombre: noms.len() as u64,
        premiers: noms.iter().map(|nom| (*nom).to_owned()).collect(),
    }
}

#[test]
fn un_dossier_entre_avec_tout_ce_qu_il_contient() {
    let a = Atelier::new(&[
        ("Été/plage.txt", b"du sable"),
        ("Été/vide.txt", b""),
        ("Été/creux/", b""),
        ("Été/日本/a.txt", b"a"),
        ("dehors.txt", b"non"),
    ]);
    let cree = a.compresser(&["Été"]).unwrap();
    assert_eq!(
        (cree.fichiers, cree.dossiers, cree.octets),
        (3, 3, 9),
        "{cree:?}"
    );
    let mut noms = a.noms();
    noms.sort();
    assert_eq!(
        noms,
        [
            "Été/",
            "Été/creux/",
            "Été/plage.txt",
            "Été/vide.txt",
            "Été/日本/",
            "Été/日本/a.txt"
        ]
    );
    let (banc, extrait) = a.rendu();
    assert_eq!(extrait.racines, ["Été"]);
    assert_eq!(banc.contenu().len(), 6);
}

/// La racine est le dossier commun aux sources ; une source contenue dans une autre n'entre qu'une fois.
#[test]
fn les_noms_partent_du_dossier_commun() {
    let a = Atelier::new(&[("d/x/a.txt", b"a"), ("d/y/a.txt", b"b"), ("d/b.txt", b"c")]);
    a.compresser(&["d/x/a.txt", "d/y/a.txt"]).unwrap();
    assert_eq!(a.noms(), ["x/a.txt", "y/a.txt"]);
    a.compresser(&["d/x/a.txt"]).unwrap();
    assert_eq!(a.noms(), ["a.txt"]);
    a.compresser(&["d/x/a.txt", "D/X", "d/b.txt", "d/b.txt"])
        .unwrap();
    assert_eq!(a.noms(), ["X/", "X/a.txt", "b.txt"]);
}

#[test]
fn l_archive_ne_se_contient_pas() {
    let a = Atelier::new(&[("a.txt", b"a")]);
    let sources = [a.dossier.path().to_owned()];
    a.avec(&a_compresser(&sources), &jeton(), &mut |_| {})
        .unwrap();
    let noms = a.noms();
    assert_eq!(noms.len(), 2, "{noms:?}");
    assert!(noms[1].ends_with("/a.txt"));
}

/// Un nom hors de l'ASCII porte le drapeau UTF-8, que l'Explorateur de Windows exige ; les dates vont dans les deux champs.
#[test]
fn les_noms_sont_marques_en_utf8_et_dates() {
    let a = Atelier::new(&[("été.txt", b"a"), ("a.txt", b"a")]);
    // Impaire : MS-DOS ne compte que les secondes paires.
    let date = UNIX_EPOCH + Duration::from_secs(1_720_000_001);
    for nom in ["été.txt", "a.txt"] {
        let fichier = File::options().write(true).open(a.chemin(nom)).unwrap();
        fichier.set_modified(date).unwrap();
    }
    a.compresser(&["été.txt", "a.txt"]).unwrap();
    let octets = fs::read(a.archive()).unwrap();
    let au_sommaire = |nom: &str| {
        let fin = octets.windows(nom.len()).rposition(|w| w == nom.as_bytes());
        let debut = fin.unwrap() - 46;
        assert_eq!(&octets[debut..debut + 4], b"PK\x01\x02");
        u16::from_le_bytes([octets[debut + 8], octets[debut + 9]])
    };
    assert_ne!(au_sommaire("été.txt") & 0x800, 0);
    let mut archive = ::zip::ZipArchive::new(std::io::Cursor::new(&octets)).unwrap();
    let dos = archive.by_index(0).unwrap().last_modified().unwrap();
    let en_dos = super::super::dates::du_dos(dos.datepart(), dos.timepart()).unwrap();
    assert_eq!(en_dos, date - Duration::from_secs(1));
    let (banc, _) = a.rendu();
    let rendue = fs::metadata(banc.provisoire.join("été.txt")).unwrap();
    assert_eq!(rendue.modified().unwrap(), date);
}

#[test]
fn les_liens_ne_se_suivent_pas_et_se_comptent() {
    let a = Atelier::new(&[("d/a.txt", b"a"), ("ailleurs/secret.txt", b"s")]);
    jonction(&a.chemin("d/lien"), &a.chemin("ailleurs"));
    let cree = a.compresser(&["d"]).unwrap();
    assert_eq!(cree.liens_sautes, 1);
    assert_eq!(a.noms(), ["d/", "d/a.txt"]);
    assert_eq!(a.compresser(&["d/lien"]), Err(EchecDeCreation::Rien));
}

/// Un nom que l'Unicode ne sait pas écrire peut en devenir un autre dans l'archive : le second se lit, mais n'y entre pas.
#[test]
fn un_nom_deja_pris_dans_l_archive_n_est_pas_dit_illisible() {
    use std::os::windows::ffi::OsStringExt;
    let a = Atelier::new(&[("d/", b"")]);
    // Le premier s'écrit « _D800_a » dans l'archive.
    let isolee = std::ffi::OsString::from_wide(&[0xD800, 0x61]);
    for nom in [isolee, "_D800_a".into()] {
        fs::write(a.chemin("d").join(nom), "x").unwrap();
    }
    let cree = a.compresser(&["d"]).unwrap();
    assert_eq!((cree.fichiers, cree.refuses.nombre), (1, 1));
    assert_eq!(cree.illisibles, nommes(&[]));
}

#[test]
fn un_illisible_est_saute_et_nomme() {
    let a = Atelier::new(&[("d/a.txt", b"a"), ("d/pris.txt", b"b"), ("d/z.txt", b"z")]);
    let tenu = File::options()
        .read(true)
        .share_mode(0)
        .open(a.chemin("d/pris.txt"))
        .unwrap();
    let cree = a.compresser(&["d", "absent.txt"]).unwrap();
    assert_eq!(cree.illisibles, nommes(&["pris.txt", "absent.txt"]));
    assert_eq!(cree.fichiers, 2);
    assert_eq!(a.noms(), ["d/", "d/a.txt", "d/z.txt"]);
    assert_eq!(a.compresser(&["d/pris.txt"]), Err(EchecDeCreation::Rien));
    drop(tenu);
}

/// Un verrou au milieu du fichier : son début, déjà écrit, quitte l'archive.
#[test]
fn un_fichier_illisible_a_mi_chemin_ne_laisse_rien() {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::LockFile;

    // Sans motif : compressé, il dépasse le tampon d'écriture.
    let mut graine = 1_u64;
    let gros: Vec<u8> = std::iter::repeat_with(|| {
        graine = graine
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (graine >> 56) as u8
    })
    .take(900_000)
    .collect();
    let a = Atelier::new(&[("d/a.txt", b"a"), ("d/z.bin", &gros)]);
    let verrou = File::options()
        .read(true)
        .write(true)
        .open(a.chemin("d/z.bin"))
        .unwrap();
    // SAFETY: poignée vivante ; le verrou part avec elle.
    unsafe { LockFile(HANDLE(verrou.as_raw_handle()), 800_000, 0, 10, 0) }.unwrap();
    let mut derniere = Avance::default();
    let sources = [a.chemin("d")];
    let cree = a
        .avec(&a_compresser(&sources), &jeton(), &mut |avance| {
            derniere = avance
        })
        .unwrap();
    assert_eq!(cree.illisibles, nommes(&["z.bin"]));
    assert_eq!((cree.fichiers, cree.octets), (1, 1));
    assert!(derniere.octets > 100_000, "il s'est lu en partie");
    let taille = fs::metadata(a.archive()).unwrap().len();
    assert!(taille < 1000, "{taille}");
    assert_eq!(a.rendu().0.noms(), ["d/", "d/a.txt"]);
}

#[test]
fn un_fichier_qui_change_pendant_sa_lecture_se_dit() {
    let gros = vec![b'x'; 300_000];
    let a = Atelier::new(&[("d/journal.txt", &gros), ("d/z.txt", b"z")]);
    let journal = a.chemin("d/journal.txt");
    let sources = [a.chemin("d")];
    let mut allonge = false;
    let cree = a.avec(&a_compresser(&sources), &jeton(), &mut |_| {
        if !std::mem::replace(&mut allonge, true) {
            let mut fichier = File::options().append(true).open(&journal).unwrap();
            std::io::Write::write_all(&mut fichier, b"suite").unwrap();
        }
    });
    let cree = cree.unwrap();
    assert_eq!(cree.changes, nommes(&["journal.txt"]));
    assert_eq!(cree.octets, 300_001, "ce qu'il contenait au départ");
    assert_eq!(a.compresser(&["d"]).unwrap().changes, nommes(&[]));
}

/// « Hors connexion » tient lieu de nuage : Récif juge les deux pareil.
#[test]
fn un_fichier_du_nuage_se_demande_avant() {
    let a = Atelier::new(&[("d/a.txt", b"a"), ("d/loin.txt", b"12345")]);
    let loin = a.chemin("d/loin.txt");
    attributs::poser(&loin, recif_core::entree::attr::HORS_LIGNE).unwrap();
    if !recif_core::entree::attr::dans_le_nuage(std::os::windows::fs::MetadataExt::file_attributes(
        &fs::metadata(&loin).unwrap(),
    )) {
        panic!("ce disque ne garde pas l'attribut");
    }
    let nuage = Nuage {
        fichiers: 1,
        octets: 5,
    };
    assert_eq!(
        a.compresser(&["d"]),
        Err(EchecDeCreation::DansLeNuage(nuage))
    );
    assert!(!a.archive().exists(), "rien ne commence avant la réponse");
    let sources = [a.chemin("d")];
    let accepte = ACompresser {
        nuage_accepte: true,
        ..a_compresser(&sources)
    };
    assert_eq!(a.avec(&accepte, &jeton(), &mut |_| {}).unwrap().fichiers, 2);
}

#[test]
fn la_place_et_l_arret_l_interrompent() {
    let a = Atelier::new(&[("d/a.txt", b"a"), ("d/b.txt", &vec![b'x'; 300_000])]);
    let sources = [a.chemin("d")];
    let serre = ACompresser {
        place: 200,
        ..a_compresser(&sources)
    };
    assert_eq!(
        a.avec(&serre, &jeton(), &mut |_| {}),
        Err(EchecDeCreation::Plein)
    );
    assert!(fs::metadata(a.archive()).unwrap().len() <= 200);
    let quoi = a_compresser(&sources);
    assert_eq!(
        a.avec(&quoi, &jeton_perime(), &mut |_| {}),
        Err(EchecDeCreation::Arrete)
    );

    let courante = Arc::new(AtomicU64::new(1));
    let jeton = Jeton::new(Arc::clone(&courante), 1);
    let arrete = a.avec(&quoi, &jeton, &mut |avance| {
        if avance.octets > 1 {
            courante.store(2, std::sync::atomic::Ordering::Release);
        }
    });
    assert_eq!(arrete, Err(EchecDeCreation::Arrete));
}

/// Le seuil abaissé : le même chemin qu'un fichier de plus de 4 Gio.
#[test]
fn un_gros_fichier_s_ecrit_en_zip64() {
    let a = Atelier::new(&[("d/gros.txt", b"0123456789"), ("d/petit.txt", b"1")]);
    let sources = [a.chemin("d")];
    creer_avec(
        &a_compresser(&sources),
        &a.archive(),
        &jeton(),
        &mut |_| {},
        &Seuils {
            zip64_des: 10,
            elements: 9,
        },
    )
    .unwrap();
    let octets = fs::read(a.archive()).unwrap();
    let extrait = |nom: &str| {
        let ou = octets
            .windows(nom.len())
            .position(|w| w == nom.as_bytes())
            .unwrap();
        // L'en-tête local : la version requise à 4, le premier champ étendu après le nom.
        u16::from_le_bytes([octets[ou - 26], octets[ou - 25]])
    };
    assert_eq!((extrait("d/gros.txt"), extrait("d/petit.txt")), (45, 20));
    assert_eq!(a.rendu().1.octets, 11);
}

/// Sans le préfixe `\\?\`, Windows lit « a » quand on lui dit « a. » : l'archive aurait deux fois le même contenu.
#[test]
fn un_nom_fini_par_un_point_garde_son_contenu() {
    let a = Atelier::new(&[("d/a", b"un"), ("d/e/x", b"trois")]);
    let exact = |nom: &str| PathBuf::from(format!(r"\\?\{}\{nom}", a.dossier.path().display()));
    fs::write(exact(r"d\a."), "deux").unwrap();
    fs::create_dir(exact(r"d\e.")).unwrap();
    fs::write(exact(r"d\e.\x"), "quatre").unwrap();
    let lu = |noms: &[&str]| {
        let octets = fs::read(a.archive()).unwrap();
        let mut archive = ::zip::ZipArchive::new(std::io::Cursor::new(octets)).unwrap();
        let mut contenu = |nom: &&str| {
            let mut lu = String::new();
            archive
                .by_name(nom)
                .unwrap()
                .read_to_string(&mut lu)
                .unwrap();
            lu
        };
        noms.iter().map(&mut contenu).collect::<Vec<_>>()
    };
    let cree = a.compresser(&["d"]).unwrap();
    assert_eq!((cree.fichiers, cree.illisibles), (4, nommes(&[])));
    let contenus = lu(&["d/a", "d/a.", "d/e/x", "d/e./x"]);
    // Choisi lui-même, aussi.
    a.compresser(&[r"d\e."]).unwrap();
    let choisi = lu(&["e./x"]);
    fs::remove_dir_all(exact("d")).unwrap();
    assert_eq!(contenus, ["un", "deux", "trois", "quatre"]);
    assert_eq!(choisi, ["quatre"]);
}

/// Arrêtée, l'archive n'écrit pas encore son sommaire en se fermant.
#[test]
fn une_archive_arretee_a_la_fin_n_ecrit_plus_rien() {
    let a = Atelier::new(&[("a.txt", b"a")]);
    let courante = Arc::new(AtomicU64::new(1));
    let jeton = Jeton::new(Arc::clone(&courante), 1);
    let sources = [a.chemin("a.txt")];
    let arrete = a.avec(&a_compresser(&sources), &jeton, &mut |avance| {
        if avance.fichiers == 1 {
            courante.store(2, std::sync::atomic::Ordering::Release);
        }
    });
    assert_eq!(arrete, Err(EchecDeCreation::Arrete));
    let octets = fs::read(a.archive()).unwrap();
    assert!(
        !octets.windows(4).any(|w| w == b"PK\x01\x02"),
        "un sommaire"
    );
}

/// Récif crée quand même une archive qu'il ne saurait pas extraire, et le dit.
#[test]
fn une_archive_trop_grande_pour_recif_se_dit() {
    let a = Atelier::new(&[("d/a", b""), ("d/b", b"")]);
    let sources = [a.chemin("d")];
    for (elements, trop_grande) in [(3, false), (2, true)] {
        let _ = fs::remove_file(a.archive());
        let seuils = Seuils {
            zip64_des: u64::MAX,
            elements,
        };
        let quoi = a_compresser(&sources);
        let cree = creer_avec(&quoi, &a.archive(), &jeton(), &mut |_| {}, &seuils).unwrap();
        assert_eq!(cree.trop_grande, trop_grande, "{elements}");
    }
    for (dossiers, trop_grande) in [(63, false), (64, true)] {
        let profond = format!("p/{}x", "a/".repeat(dossiers - 1));
        let a = Atelier::new(&[(&profond, b"")]);
        assert_eq!(
            a.compresser(&["p"]).unwrap().trop_grande,
            trop_grande,
            "{dossiers}"
        );
        let banc = Banc::new("a.zip", &fs::read(a.archive()).unwrap());
        let refusee = banc.extraire(&BORNES, "").is_err();
        assert_eq!(refusee, trop_grande, "l'extraction en juge pareil");
    }
}

#[test]
fn deux_noms_mal_formes_restent_deux() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    let a = Atelier::new(&[("d/", b"")]);
    for unite in [0xD800, 0xD801] {
        let nom = OsString::from_wide(&[u16::from(b'a'), unite]);
        fs::write(a.chemin("d").join(nom), "x").unwrap();
    }
    let cree = a.compresser(&["d"]).unwrap();
    assert_eq!((cree.fichiers, cree.noms_corriges), (2, 2));
    assert_eq!(a.noms(), ["d/", "d/a_D800_", "d/a_D801_"]);
}

/// Le contenu d'un dossier : les chemins, « / » à la fin d'un dossier.
fn arbre(dossier: &Path, devant: &str, vus: &mut BTreeMap<String, Vec<u8>>) {
    for entree in fs::read_dir(dossier).unwrap() {
        let entree = entree.unwrap();
        let nom = format!("{devant}{}", entree.file_name().to_str().unwrap());
        if entree.file_type().unwrap().is_dir() {
            arbre(&entree.path(), &format!("{nom}/"), vus);
            vus.insert(format!("{nom}/"), Vec::new());
        } else {
            vus.insert(nom, fs::read(entree.path()).unwrap());
        }
    }
}

proptest! {
    #![proptest_config(reglages(60))]

    /// Ce qui est compressé puis extrait revient tel quel : noms, dossiers vides, fichiers vides.
    #[test]
    fn compresser_puis_extraire_rend_la_meme_chose(
        elements in vec(
            (
                vec(prop_oneof![
                    Just("a"), Just("été"), Just("日本 語"), Just("🐟"), Just("e\u{301}"), Just("x.tar.gz"),
                    Just("un nom, avec 'des' signes & 100 %"), Just("\u{200F}rtl"),
                ], 1..5),
                prop_oneof![Just(None), vec(any::<u8>(), 0..300).prop_map(Some)],
            ),
            0..12,
        ),
    ) {
        let a = Atelier::new(&[("racine/", b"")]);
        for (noms, contenu) in &elements {
            let chemin = a.chemin("racine").join(noms.join("\\"));
            // Un nom peut déjà être un fichier, ou un dossier : cet élément ne compte pas.
            match contenu {
                None => drop(fs::create_dir_all(&chemin)),
                Some(contenu) => {
                    let _ = fs::create_dir_all(chemin.parent().unwrap());
                    let _ = fs::write(&chemin, contenu);
                }
            }
        }
        let cree = a.compresser(&["racine"]).unwrap();
        let (banc, extrait) = a.rendu();
        let (mut avant, mut apres) = (BTreeMap::new(), BTreeMap::new());
        arbre(&a.chemin("racine"), "racine/", &mut avant);
        arbre(&banc.provisoire, "", &mut apres);
        apres.remove("racine/");
        prop_assert_eq!(&avant, &apres);
        prop_assert_eq!(extrait.fichiers, cree.fichiers);
        prop_assert_eq!(extrait.noms_corriges, 0);
        prop_assert_eq!(cree.illisibles.nombre + cree.changes.nombre, 0);
    }
}
