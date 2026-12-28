//! `scripts/compiler.ps1` et ses contrôles, entourés de faux `cargo` et `rustc` : rien ne se compile. Les programmes
//! sont fabriqués, juste assez pour se lire.

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

const PROGRAMMES: [&str; 3] = ["recif.exe", "recif-porte.exe", "recif_menu.dll"];
const TEMOIN: &str = "recif, sans rien d'autre";

/// Un programme 64 bits qui demande `bibliotheques` et contient `texte`.
fn programme(bibliotheques: &[&str], texte: &[u8]) -> Vec<u8> {
    const ENTETE: usize = 0x40;
    const OPTIONNEL: usize = ENTETE + 24;
    const SECTION: usize = OPTIONNEL + 240;
    const FICHIER: usize = 0x200;
    const ADRESSE: usize = 0x1000;
    let mut octets = vec![0; FICHIER];
    let mut poser = |place: usize, quoi: &[u8]| {
        octets[place..place + quoi.len()].copy_from_slice(quoi);
    };
    poser(0, b"MZ");
    poser(0x3c, &(ENTETE as u32).to_le_bytes());
    poser(ENTETE, b"PE\0\0\x64\x86\x01\0");
    poser(ENTETE + 20, &240_u16.to_le_bytes());
    poser(OPTIONNEL, &0x20b_u16.to_le_bytes());
    poser(OPTIONNEL + 108, &16_u32.to_le_bytes());
    poser(OPTIONNEL + 112 + 8, &(ADRESSE as u32).to_le_bytes());
    let table = 20 * (bibliotheques.len() + 1);
    let mut contenu = vec![0; table];
    for (rang, nom) in bibliotheques.iter().enumerate() {
        let adresse = (ADRESSE + contenu.len()) as u32;
        contenu[20 * rang + 12..20 * rang + 16].copy_from_slice(&adresse.to_le_bytes());
        contenu.extend(nom.as_bytes());
        contenu.push(0);
    }
    contenu.extend(texte);
    poser(SECTION, b".rdata\0\0");
    for (champ, valeur) in [
        (8, contenu.len()),
        (12, ADRESSE),
        (16, contenu.len()),
        (20, FICHIER),
    ] {
        poser(SECTION + champ, &(valeur as u32).to_le_bytes());
    }
    octets.extend(contenu);
    octets
}

fn bon() -> Vec<u8> {
    programme(&["KERNEL32.dll"], TEMOIN.as_bytes())
}

fn scripts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts")
}

/// Si `script` a réussi, et ce qu'il dit.
fn lancer(script: &Path, regler: impl FnOnce(&mut Command)) -> (bool, String) {
    let mut commande = Command::new("pwsh.exe");
    commande
        .args(["-NoLogo", "-NoProfile", "-File"])
        .arg(script);
    regler(&mut commande);
    let rendu = commande.output().unwrap();
    let dit = [rendu.stdout, rendu.stderr].concat();
    (
        rendu.status.success(),
        String::from_utf8_lossy(&dit).into_owned(),
    )
}

/// Si `chemins.ps1` accepte ce fichier, et ce qu'il dit.
fn chemins(contenu: &[u8]) -> (bool, String) {
    let dossier = tempfile::tempdir().unwrap();
    let fichier = dossier.path().join("essai.exe");
    fs::write(&fichier, contenu).unwrap();
    lancer(&scripts().join("chemins.ps1"), |c| {
        c.arg(&fichier);
    })
}

#[test]
fn un_programme_sans_chemin_passe() {
    // Des chemins montrés à l'utilisateur, qui ne disent rien de ce PC.
    let texte = format!(
        "{TEMOIN}\0D:\\Projets\0E:\\Images\0recif\\app\\src\\vie.rs\0http://exemple.fr/c.rs"
    );
    let (passe, dit) = chemins(&programme(&["KERNEL32.dll"], texte.as_bytes()));
    assert!(passe, "{dit}");
}

#[test]
fn ce_qui_ne_se_lit_pas_n_est_pas_sans_chemin() {
    for contenu in [&b""[..], b"recif", b"MZ"] {
        let (passe, dit) = chemins(contenu);
        assert!(!passe, "{contenu:?} : {dit}");
    }
    let dossier = tempfile::tempdir().unwrap();
    let tenu = dossier.path().join("tenu.exe");
    fs::write(&tenu, bon()).unwrap();
    let _garde = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&tenu)
        .unwrap();
    for fichier in [&tenu, &dossier.path().join("absent.exe")] {
        let (passe, dit) = lancer(&scripts().join("chemins.ps1"), |c| {
            c.arg(fichier);
        });
        assert!(!passe, "{} : {dit}", fichier.display());
    }
}

#[test]
fn toutes_les_formes_d_un_dossier_de_compte_se_voient() {
    for chemin in [
        r"C:\Users\QUELQU~1\AppData\Local\Temp\x.tmp",
        r"C:\\Users\\quelqu-un\\x",
        "C:/Users/quelqu-un/x",
        "/c/Users/quelqu-un/x",
        "/mnt/c/Users/quelqu-un/x",
        r"D:\a\depot\depot\src\main.rs",
    ] {
        let large: Vec<u8> = chemin.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for octets in [chemin.as_bytes(), &large] {
            // Collé à ce qui précède, comme Rust colle ses textes.
            let texte = [TEMOIN.as_bytes(), octets].concat();
            let (passe, dit) = chemins(&programme(&["KERNEL32.dll"], &texte));
            assert!(!passe, "{chemin} : {dit}");
            assert!(!dit.contains("quelqu"), "recopié : {dit}");
        }
    }
}

#[test]
fn le_depot_de_ce_pc_se_voit_sous_ses_deux_ecritures() {
    let depot = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    let depot = depot.unwrap().to_str().unwrap().replace('/', "\\");
    let (disque, suite) = depot.split_once(':').unwrap();
    let de_git = format!("/{}{}/x", disque.to_lowercase(), suite.replace('\\', "/"));
    for chemin in [format!(r"{depot}\x"), de_git] {
        let large: Vec<u8> = chemin.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for octets in [chemin.as_bytes(), &large] {
            let texte = [TEMOIN.as_bytes(), octets].concat();
            let (passe, dit) = chemins(&programme(&["KERNEL32.dll"], &texte));
            assert!(!passe && dit.contains("depot 1"), "{dit}");
        }
    }
}

const CARGO: &str = r#"
[IO.File]::AppendAllText($env:RECIF_NOTES, "$args`n")
if ($args[0] -eq 'metadata') { "{""target_directory"": $(ConvertTo-Json $env:RECIF_CIBLE)}"; exit 0 }
if ($args[0] -eq 'fetch') { exit 0 }
[IO.File]::AppendAllText($env:RECIF_NOTES, "options $($env:CARGO_ENCODED_RUSTFLAGS -replace [char]31, ' ')`n")
[IO.File]::AppendAllText($env:RECIF_NOTES, "publiee [$env:RECIF_PUBLIE] commit [$env:RECIF_COMMIT]`n")
foreach ($fait in Get-ChildItem $env:RECIF_FAITS -File) {
    @{ reason = 'compiler-artifact'; filenames = @($fait.FullName) } | ConvertTo-Json -Compress
}
if ($env:RECIF_RATE) { exit 101 }
exit 0
"#;
const RUSTC: &str =
    "if ($args[0] -eq '-vV') { 'commit-hash: 0123abcd' } else { $env:RECIF_CIBLE }\nexit 0";

/// Un dépôt vide, ses scripts, et ce que le faux `cargo` rendra.
struct Banc {
    ici: TempDir,
}

impl Banc {
    fn nouveau() -> Self {
        let ici = tempfile::tempdir().unwrap();
        let banc = Self { ici };
        for dossier in ["depot/scripts", "outils", "faits"] {
            fs::create_dir_all(banc.lieu(dossier)).unwrap();
        }
        for script in fs::read_dir(scripts()).unwrap() {
            let script = script.unwrap();
            if script.file_type().unwrap().is_dir() {
                continue;
            }
            fs::copy(
                script.path(),
                banc.lieu("depot/scripts").join(script.file_name()),
            )
            .unwrap();
        }
        fs::write(banc.lieu("outils/cargo.ps1"), CARGO).unwrap();
        fs::write(banc.lieu("outils/rustc.ps1"), RUSTC).unwrap();
        for nom in PROGRAMMES {
            banc.fait(nom, &bon());
            // Celui d'une compilation d'avant.
            fs::create_dir_all(banc.lieu("depot/target/publie")).unwrap();
            fs::write(banc.lieu("depot/target/publie").join(nom), "ancien").unwrap();
        }
        banc
    }

    fn lieu(&self, quoi: &str) -> PathBuf {
        self.ici.path().join(quoi)
    }

    fn fait(&self, nom: &str, contenu: &[u8]) {
        fs::write(self.lieu("faits").join(nom), contenu).unwrap();
    }

    fn compiler(&self, options: &[&str], variables: &[(&str, &str)]) -> (bool, String) {
        let chemin = std::env::var("PATH").unwrap();
        lancer(&self.lieu("depot/scripts/compiler.ps1"), |c| {
            c.args(options)
                .env(
                    "PATH",
                    format!("{};{chemin}", self.lieu("outils").display()),
                )
                .env("RECIF_NOTES", self.lieu("notes.txt"))
                // Pas encore là, comme une machine neuve.
                .env("RECIF_CIBLE", self.lieu("cible neuve"))
                .env("RECIF_FAITS", self.lieu("faits"))
                .env_remove("CARGO_TARGET_DIR")
                .env_remove("RUSTFLAGS")
                .env_remove("CARGO_ENCODED_RUSTFLAGS")
                .envs(variables.iter().copied());
        })
    }

    fn notes(&self) -> String {
        fs::read_to_string(self.lieu("notes.txt")).unwrap_or_default()
    }

    /// Tout ce que contient `dossier`, sous-dossiers compris.
    fn contenu(&self, dossier: &str) -> Vec<String> {
        let Ok(entrees) = fs::read_dir(self.lieu(dossier)) else {
            return Vec::new();
        };
        let noms = entrees.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut noms: Vec<_> = noms.collect();
        noms.sort();
        noms
    }

    fn refuse(&self, options: &[&str], variables: &[(&str, &str)], quoi: &str) {
        let (passe, dit) = self.compiler(options, variables);
        assert!(!passe, "{quoi} : {dit}");
        assert_eq!(
            self.contenu("depot/target/publie"),
            [""; 0],
            "{quoi} : {dit}"
        );
    }
}

#[test]
fn les_programmes_que_cargo_dit_avoir_faits_se_publient() {
    let banc = Banc::nouveau();
    // Un programme d'une autre compilation, là où l'on pourrait le chercher.
    let autre = banc.lieu("cible neuve/release");
    let hostiles = [
        // Seule `-Publiee` en fait une version à publier.
        ("RECIF_PUBLIE", "1"),
        ("RUSTFLAGS", "-C target-cpu=native"),
        (
            "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS",
            "-C target-cpu=native",
        ),
    ];
    assert!(!autre.exists());
    let (passe, dit) = banc.compiler(&[], &hostiles);
    assert!(passe, "{dit}");
    let mut attendus = PROGRAMMES.map(str::to_owned);
    attendus.sort();
    assert_eq!(banc.contenu("depot/target/publie"), attendus);
    for nom in PROGRAMMES {
        let publie = fs::read(banc.lieu("depot/target/publie").join(nom)).unwrap();
        assert!(publie == bon(), "{nom}");
    }
    let notes = banc.notes();
    let place = |quoi: &str| {
        notes
            .find(quoi)
            .unwrap_or_else(|| panic!("{quoi} : {notes}"))
    };
    // Les paquets d'abord : leur dossier se remplace, même sur une machine neuve.
    assert!(place("fetch --locked") < place("build --release"));
    let compilation = notes.lines().find(|l| l.starts_with("build")).unwrap();
    assert!(compilation.contains("--locked"), "{notes}");
    // Les options de la publication, et elles seules.
    let options = notes.lines().find(|l| l.starts_with("options")).unwrap();
    assert!(
        options.starts_with("options -C target-feature=+crt-static --remap-path-prefix"),
        "{options}"
    );
    assert!(!options.contains("native"), "{options}");
    // Ce dépôt n'est pas à git : aucun commit ne se prétend.
    assert!(notes.contains("publiee [] commit []"), "{notes}");
}

/// Le reste de `-Publiee` s'essaie avec `empaqueter.ps1` (`recif-pose`, `tests/publication.rs`).
#[test]
fn une_version_a_publier_vient_d_un_commit_et_va_dans_publie() {
    Banc::nouveau().refuse(&["-Publiee"], &[], "sans git");
    let banc = Banc::nouveau();
    let ailleurs = ["-Publiee", "-Sortie", r"target\variantes\x"];
    let (passe, dit) = banc.compiler(&ailleurs, &[]);
    assert!(
        !passe && banc.contenu("depot/target/variantes/x").is_empty(),
        "{dit}"
    );
    assert!(!banc.notes().contains("build"));
}

#[test]
fn une_compilation_ratee_ne_laisse_pas_les_programmes_d_avant() {
    let banc = Banc::nouveau();
    banc.refuse(&[], &[("RECIF_RATE", "1")], "compilation");
    fs::remove_file(banc.lieu("faits/recif_menu.dll")).unwrap();
    banc.refuse(&[], &[], "programme manquant");
}

#[test]
fn un_programme_fautif_n_arrive_jamais_a_la_publication() {
    let chemin = format!(r"{TEMOIN} C:\Users\quelqu-un\x");
    for (quoi, nom, contenu) in [
        (
            "chemin",
            "recif_menu.dll",
            programme(&["KERNEL32.dll"], chemin.as_bytes()),
        ),
        (
            "Visual C++",
            "recif-porte.exe",
            programme(&["KERNEL32.dll", "VCRUNTIME140.dll"], TEMOIN.as_bytes()),
        ),
        (
            "bibliothèque de C",
            "recif.exe",
            programme(
                &["KERNEL32.dll", "api-ms-win-crt-heap-l1-1-0.dll"],
                TEMOIN.as_bytes(),
            ),
        ),
        (
            "FemtoVG",
            "recif.exe",
            programme(&["KERNEL32.dll", "OPENGL32.dll"], TEMOIN.as_bytes()),
        ),
        (
            "sans import",
            "recif.exe",
            programme(&[], TEMOIN.as_bytes()),
        ),
        ("vide", "recif.exe", Vec::new()),
    ] {
        let banc = Banc::nouveau();
        banc.fait(nom, &contenu);
        banc.refuse(&[], &[], quoi);
    }
}

#[test]
fn une_variante_ne_se_pose_pas_parmi_les_programmes_a_publier() {
    let banc = Banc::nouveau();
    let femtovg = ["-Options", "--features=recif/femtovg"];
    let avec = |sortie| [&femtovg[..], &["-Sortie", sortie]].concat();
    for options in [
        &femtovg[..],
        &avec(r"target\publie"),
        &avec(r"target\x\..\PUBLIE\"),
    ] {
        let (passe, dit) = banc.compiler(options, &[]);
        assert!(!passe, "{options:?} : {dit}");
    }
    banc.fait(
        "recif.exe",
        &programme(&["KERNEL32.dll", "OPENGL32.dll"], TEMOIN.as_bytes()),
    );
    let (passe, dit) = banc.compiler(&avec(r"target\variantes\femtovg"), &[]);
    assert!(passe, "{dit}");
    assert_eq!(banc.contenu("depot/target/variantes/femtovg").len(), 3);
}

#[test]
fn un_profil_change_se_refuse() {
    let banc = Banc::nouveau();
    let variable = ("CARGO_PROFILE_RELEASE_OPT_LEVEL", "1");
    banc.refuse(&[], &[variable], "variable");
    // Le fichier de réglages de la personne, puis celui d'un dossier du dessus.
    for lieu in ["compte", ".cargo"] {
        for reglage in [
            "[profile.release]\nopt-level = 1",
            "a = 1\n  [ profile.\"release\".package.x ]",
            "profile.release.lto = true",
            "[profile]\nrelease.lto = true",
        ] {
            let banc = Banc::nouveau();
            let compte = banc.lieu("compte");
            fs::create_dir_all(banc.lieu(lieu)).unwrap();
            fs::write(banc.lieu(lieu).join("config.toml"), reglage).unwrap();
            let compte = [("CARGO_HOME", compte.to_str().unwrap())];
            banc.refuse(&[], &compte, reglage);
            assert!(!banc.notes().contains("build"), "{}", banc.notes());
        }
    }
}

#[test]
fn un_profil_de_developpement_ne_gene_pas() {
    let banc = Banc::nouveau();
    let compte = banc.lieu("compte");
    fs::create_dir_all(&compte).unwrap();
    let reglage =
        "[profile.dev]\ndebug = 1\n[profile.dev.package.\"*\"]\nopt-level = 2\n# [profile.release]";
    fs::write(compte.join("config.toml"), reglage).unwrap();
    // La CI réduit les deux profils de vérification avant d'essayer la publication.
    let variables = [
        ("CARGO_HOME", compte.to_str().unwrap()),
        ("CARGO_PROFILE_DEV_DEBUG", "0"),
        ("CARGO_PROFILE_TEST_DEBUG", "0"),
    ];
    let (passe, dit) = banc.compiler(&[], &variables);
    assert!(passe, "{dit}");
}

#[test]
fn un_refus_ne_laisse_pas_les_programmes_d_avant() {
    // Cargo muet : on ne sait pas où il compile.
    Banc::nouveau().refuse(&[], &[("RECIF_CIBLE", "")], "cargo muet");
    Banc::nouveau().refuse(&["-Options", "--features=recif/femtovg"], &[], "variante");
}
