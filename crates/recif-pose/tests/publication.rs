//! `scripts/empaqueter.ps1`, puis `scripts/publier.ps1`, sur un dépôt temporaire : ni compilation, ni GitHub, ni installeur.
//! Un faux `cargo` rend le petit Récif, habillé en version à publier ; un faux `gh` range le brouillon dans un dossier. La
//! relecture, elle, est la vraie : le petit Récif la fait par `recif_pose`.

#[path = "publication/ressources.rs"]
mod ressources;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LICENCES: &str = "Les licences de tout ce que Récif contient.\n";
const DLL: &[u8] = b"une fausse DLL de lecture";

const CARGO: &str = r#"
if ($args[0] -eq 'metadata') { "{""target_directory"": $(ConvertTo-Json $env:RECIF_CIBLE)}"; exit 0 }
if ($args[0] -eq 'fetch') { exit 0 }
[IO.File]::AppendAllText($env:RECIF_NOTES, "publiee [$env:RECIF_PUBLIE] commit [$env:RECIF_COMMIT]`n")
foreach ($fait in Get-ChildItem $env:RECIF_FAITS -File) {
    @{ reason = 'compiler-artifact'; filenames = @($fait.FullName) } | ConvertTo-Json -Compress
}
exit 0
"#;
const RUSTC: &str =
    "if ($args[0] -eq '-vV') { 'commit-hash: 0123abcd' } else { $env:RECIF_CIBLE }\nexit 0";
const ISCC: &str = r#"
[IO.File]::AppendAllText($env:RECIF_NOTES, "iscc $args`n")
$sortie = ($args -match '^/O(?!utput)')[0].Substring(2)
$version = ($args -match '^/DVersion=')[0].Substring(10)
[IO.File]::WriteAllText((Join-Path $sortie "Recif-Setup-$version.exe"), 'un installeur')
exit 0
"#;
/// Le brouillon est le dossier `$env:GH_LA` ; ce que la CI a attesté, `$env:GH_LA.atteste`.
const GH: &str = r#"
[IO.File]::AppendAllText($env:RECIF_NOTES, "gh $args`n")
$la = $env:GH_LA
$apres = { param($nom) $args2[[array]::IndexOf($args2, $nom) + 1] }
$args2 = @($args)
switch ("$($args[0]) $($args[1])") {
    'release view' {
        $fichiers = Get-ChildItem -LiteralPath $la -File | ForEach-Object {
            @{ name = $_.Name; digest = "sha256:$((Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant())" }
        }
        $notes = if ($env:GH_NOTES -and (Test-Path "$la\recif.json.minisig")) { 'des notes' } else { 'Des notes' }
        @{ isDraft = -not (Test-Path "$la.publiee"); tagName = $args[2]; name = 'Une version'; body = $notes; assets = @($fichiers) } |
            ConvertTo-Json -Depth 4 -Compress
    }
    'release list' { Get-Content -LiteralPath "$la.versions" -Raw }
    'release download' { Copy-Item "$la\*" (& $apres '-D') }
    'attestation verify' {
        if ((Get-FileHash -LiteralPath $args[2]).Hash -ne (Get-Content -LiteralPath "$la.atteste" -Raw)) { exit 1 }
    }
    'release upload' {
        Copy-Item -LiteralPath $args[3] $la -Force
        if ($env:GH_CHANGE) { [IO.File]::AppendAllText("$la\recif.json", ' ') }
    }
    'release delete-asset' { Remove-Item -LiteralPath (Join-Path $la $args[3]) }
    'release edit' { [IO.File]::WriteAllText("$la.publiee", '') }
    default { exit 9 }
}
exit 0
"#;
const GARDE: &str = r#"
param([string[]]$Dossier, [string]$Texte, [string]$Regardes, [string]$Motifs)
$quoi = if ($Texte) { "texte [$(Get-Content -LiteralPath $Texte -Raw)]" }
else { "dossier $((Get-ChildItem -LiteralPath $Dossier -Recurse -File | Sort-Object Name | ForEach-Object Name) -join ' ')" }
[IO.File]::AppendAllText($env:RECIF_NOTES, "garde $($quoi -replace '\s+', ' ')`n")
exit [int]$env:RECIF_GARDE
"#;
/// Ce que `publier.ps1` appelle pour chaque clé : ici, la paire d'essai.
const SIGNEUR: &str = r#"
param([string]$Manifeste, [string]$Cle)
if ((Split-Path -Leaf $Manifeste) -eq 'recif.json') { [IO.File]::AppendAllText($env:RECIF_NOTES, "signe $Cle`n") }
& python -I $env:RECIF_SIGNER --signer $Manifeste $Cle
"#;

fn vrai_depot() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn somme(octets: &[u8]) -> String {
    let octets = Sha256::digest(octets);
    octets.iter().map(|octet| format!("{octet:02x}")).collect()
}

/// Le petit Récif en version `version`, qui dit cette fabrication, nomme cette DLL et porte ses licences.
fn exe(version: [u16; 3], fabrication: &str, licences: &str) -> Vec<u8> {
    let ici = tempfile::tempdir().unwrap();
    let chemin = ici.path().join("recif.exe");
    fs::copy(env!("CARGO_BIN_EXE_petit-recif"), &chemin).unwrap();
    ressources::habiller(&chemin, version, fabrication);
    let mut octets = fs::read(&chemin).unwrap();
    octets.extend(format!("\0{}\0{licences}", dll()).bytes());
    octets
}

fn dll() -> String {
    format!("libmpv-{}.dll", &somme(DLL)[..12])
}

struct Banc {
    ici: TempDir,
    commit: String,
}

impl Banc {
    fn nouveau() -> Self {
        let ici = tempfile::tempdir().unwrap();
        let mut banc = Self {
            ici,
            commit: String::new(),
        };
        for dossier in [
            "depot/scripts",
            "depot/outils",
            "depot/packaging",
            "depot/vendor/mpv",
            "depot/crates/recif-pose/src/source",
            "outils",
            "faits",
            "brouillon",
        ] {
            fs::create_dir_all(banc.lieu(dossier)).unwrap();
        }
        let vrai = vrai_depot();
        for script in fs::read_dir(vrai.join("scripts")).unwrap() {
            let script = script.unwrap();
            if script.file_type().unwrap().is_file() {
                let la = banc.lieu("depot/scripts").join(script.file_name());
                fs::copy(script.path(), la).unwrap();
            }
        }
        for fichier in [
            "outils/manifeste.py",
            "packaging/AppxManifest.xml",
            "packaging/AppxManifest-Codex.xml",
            "packaging/recif.png",
            "crates/recif-pose/src/source/github.rs",
        ] {
            fs::copy(vrai.join(fichier), banc.lieu("depot").join(fichier)).unwrap();
        }
        for (nom, contenu) in [
            ("depot/scripts/controler.ps1", "exit 0"),
            ("depot/scripts/publiable.ps1", GARDE),
            ("depot/LICENSE", "une licence"),
            ("depot/LICENCES-TIERCES.md", LICENCES),
            ("depot/packaging/recif.iss", "; un faux"),
            ("depot/.gitignore", "target/\nvendor/\n"),
            ("outils/cargo.ps1", CARGO),
            ("outils/rustc.ps1", RUSTC),
            ("outils/iscc.ps1", ISCC),
            ("outils/gh.ps1", GH),
            ("outils/signeur.ps1", SIGNEUR),
            ("brouillon.versions", "[]"),
        ] {
            fs::write(banc.lieu(nom), contenu).unwrap();
        }
        banc.lecteur("https://example.org/lecteur");
        fs::write(banc.lieu("depot/vendor/mpv").join(dll()), DLL).unwrap();
        fs::write(
            banc.lieu("depot/vendor/mpv")
                .join(dll().replace(".dll", "-licences.txt")),
            "celles de la DLL",
        )
        .unwrap();
        banc.git(&["init", "-q"]);
        banc.commettre();
        for nom in ["recif-porte.exe", "recif_menu.dll"] {
            fs::write(banc.lieu("faits").join(nom), nom).unwrap();
        }
        banc
    }

    /// Le lecteur de ce dépôt est la fausse DLL, publiée là.
    fn lecteur(&self, release: &str) {
        let vrai = fs::read_to_string(vrai_depot().join("scripts/lecteur-mpv.ps1")).unwrap();
        let lignes = vrai.lines().map(|ligne| {
            if ligne.starts_with("$EmpreinteMpv = ") {
                format!("$EmpreinteMpv = '{}'", somme(DLL).to_uppercase())
            } else if ligne.starts_with("$ReleaseMpv = ") {
                format!("$ReleaseMpv = '{release}'")
            } else {
                ligne.to_owned()
            }
        });
        let texte = lignes.collect::<Vec<_>>().join("\n");
        fs::write(self.lieu("depot/scripts/lecteur-mpv.ps1"), texte).unwrap();
    }

    fn lieu(&self, quoi: &str) -> PathBuf {
        self.ici.path().join(quoi)
    }

    fn git(&self, mots: &[&str]) -> String {
        let rendu = Command::new("git")
            .args([
                "-c",
                "user.name=essai",
                "-c",
                "user.email=essai@example.org",
            ])
            .args(mots)
            .current_dir(self.lieu("depot"))
            .env("GIT_CONFIG_GLOBAL", "NUL")
            .output()
            .unwrap();
        assert!(rendu.status.success(), "{mots:?} : {rendu:?}");
        String::from_utf8(rendu.stdout).unwrap().trim().to_owned()
    }

    /// Tout le dépôt dans un commit, et un exe qui en vient.
    fn commettre(&mut self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "un commit"]);
        self.commit = self.git(&["rev-parse", "HEAD"]);
        self.fait(&exe(
            [0, 2, 0],
            &format!("publiee_{}", self.commit),
            LICENCES,
        ));
    }

    fn fait(&self, exe: &[u8]) {
        fs::write(self.lieu("faits/recif.exe"), exe).unwrap();
    }

    fn lancer(&self, script: &str, mots: &[&str], variables: &[(&str, &str)]) -> (bool, String) {
        // Le vrai gh n'y est pas, même si le faux manquait.
        let chemin = std::env::var_os("PATH").unwrap();
        let sans = std::env::split_paths(&chemin).filter(|d| !d.join("gh.exe").exists());
        let chemin = std::env::join_paths([self.lieu("outils")].into_iter().chain(sans)).unwrap();
        let rendu = Command::new("pwsh.exe")
            .args(["-NoLogo", "-NoProfile", "-File"])
            .arg(self.lieu("depot/scripts").join(script))
            .args(mots)
            .env("PATH", chemin)
            .env("GIT_CONFIG_GLOBAL", "NUL")
            .env("RECIF_NOTES", self.lieu("notes.txt"))
            .env("RECIF_CIBLE", self.lieu("cible"))
            .env("RECIF_FAITS", self.lieu("faits"))
            .env(
                "RECIF_SIGNER",
                vrai_depot().join("outils/essai-maj/signer.py"),
            )
            .env("GH_LA", self.lieu("brouillon"))
            .env_remove("RECIF_PUBLIE")
            .envs(variables.iter().copied())
            .output()
            .unwrap();
        let dit = [rendu.stdout, rendu.stderr].concat();
        let dit = String::from_utf8_lossy(&dit).into_owned();
        (rendu.status.success(), dit)
    }

    fn empaqueter(&self, mots: &[&str]) -> (bool, String) {
        let iscc = self.lieu("outils/iscc.ps1");
        let mots = [&["-Iscc", iscc.to_str().unwrap()], mots].concat();
        self.lancer("empaqueter.ps1", &mots, &[])
    }

    fn publier(&self, mots: &[&str], variables: &[(&str, &str)]) -> (bool, String) {
        let signeur = self.lieu("outils/signeur.ps1");
        let mots = [
            &["-Version", "0.2.0", "-Signeur", signeur.to_str().unwrap()],
            mots,
        ]
        .concat();
        self.lancer("publier.ps1", &mots, variables)
    }

    /// Ce qui a été noté depuis la dernière fois.
    fn notes(&self) -> String {
        let notes = fs::read_to_string(self.lieu("notes.txt")).unwrap_or_default();
        let _ = fs::remove_file(self.lieu("notes.txt"));
        notes
    }

    fn noms(&self, dossier: &str) -> Vec<String> {
        let Ok(entrees) = fs::read_dir(self.lieu(dossier)) else {
            return Vec::new();
        };
        let noms = entrees.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut noms: Vec<_> = noms.collect();
        noms.sort();
        noms
    }

    /// La version empaquetée devient un brouillon, comme le ferait la CI ; l'étiquette est posée.
    fn mettre_en_brouillon(&self) {
        let (fait, dit) = self.empaqueter(&[]);
        assert!(fait, "{dit}");
        self.refaire_le_brouillon();
        self.git(&["tag", "-f", "v0.2.0"]);
        self.notes();
    }

    fn refaire_le_brouillon(&self) {
        let la = self.lieu("brouillon");
        fs::remove_dir_all(&la).unwrap();
        fs::create_dir(&la).unwrap();
        for nom in self.noms("depot/target/dist") {
            fs::copy(self.lieu("depot/target/dist").join(&nom), la.join(&nom)).unwrap();
        }
        let sommes = fs::read(la.join("SHA256SUMS")).unwrap();
        fs::write(
            self.lieu("brouillon.atteste"),
            somme(&sommes).to_uppercase(),
        )
        .unwrap();
        let _ = fs::remove_file(self.lieu("brouillon.publiee"));
    }

    /// Les sommes du brouillon, refaites par qui a changé ses fichiers.
    fn refaire_les_sommes(&self) {
        let la = self.lieu("brouillon");
        let noms = self.noms("brouillon").into_iter();
        let lignes = noms.filter(|nom| nom != "SHA256SUMS").map(|nom| {
            let octets = fs::read(la.join(&nom)).unwrap();
            format!("{}  {nom}\n", somme(&octets))
        });
        let texte: String = lignes.collect();
        fs::write(la.join("SHA256SUMS"), texte).unwrap();
    }

    /// Refusé, sans que rien soit signé ni envoyé.
    fn refuse(&self, quoi: &str, variables: &[(&str, &str)]) -> String {
        let (passe, dit) = self.publier(&["-Publier"], variables);
        assert!(!passe, "{quoi} : {dit}");
        let notes = self.notes();
        for jamais in ["signe ", "release upload", "release edit"] {
            assert!(!notes.contains(jamais), "{quoi} : {notes}");
        }
        dit
    }
}

#[test]
fn ce_qui_s_empaquete_est_ce_que_recif_attend() {
    let banc = Banc::nouveau();
    let (fait, dit) = banc.empaqueter(&[]);
    assert!(fait, "{dit}");
    let dll = dll();
    let radical = dll.trim_end_matches(".dll");
    let mut poses = vec![
        "recif.exe".to_owned(),
        dll.clone(),
        format!("{radical}-licences.txt"),
    ];
    poses.extend(
        [
            "recif-porte.exe",
            "recif_menu.dll",
            "AppxManifest.xml",
            "AppxManifest-Codex.xml",
            "recif.png",
            "rendre-windows.ps1",
        ]
        .map(str::to_owned),
    );
    let mut attendus: Vec<_> = poses.iter().map(|nom| format!("{nom}.xz")).collect();
    attendus.extend(
        [
            "recif.json",
            "SHA256SUMS",
            "Recif-Setup-0.2.0.exe",
            "recif-0.2.0.zip",
        ]
        .map(str::to_owned),
    );
    attendus.push(format!("{radical}.zip"));
    attendus.sort();
    assert_eq!(banc.noms("depot/target/dist"), attendus);
    assert_eq!(banc.noms("depot/target"), ["dist", "publie"]);
    let notes = banc.notes();
    let compilee = format!("publiee [1] commit [{}]", banc.commit);
    assert!(notes.contains(&compilee), "{notes}");
    assert!(
        notes.contains("iscc") && !notes.contains("Essai"),
        "{notes}"
    );
    // Les sommes disent chaque fichier, et rien d'autre.
    let dist = banc.lieu("depot/target/dist");
    let sommes = fs::read_to_string(dist.join("SHA256SUMS")).unwrap();
    assert_eq!(sommes.lines().count(), attendus.len() - 1);
    for ligne in sommes.lines() {
        let (dite, nom) = ligne.split_once("  ").unwrap();
        assert_eq!(dite, somme(&fs::read(dist.join(nom)).unwrap()), "{nom}");
    }
}

#[test]
fn une_version_qui_ne_peut_pas_partir_ne_s_empaquete_pas() {
    let mut banc = Banc::nouveau();
    let (fait, dit) = banc.empaqueter(&[]);
    assert!(fait, "{dit}");
    let refuse = |banc: &Banc, quoi: &str| {
        let (fait, dit) = banc.empaqueter(&[]);
        assert!(!fait, "{quoi} : {dit}");
        assert!(
            !banc.noms("depot/target").contains(&"dist".into()),
            "{quoi}"
        );
    };
    let publiee = format!("publiee_{}", banc.commit);
    let autre = format!("publiee_{}", "0".repeat(40));
    let locale = format!("locale_{}", banc.commit);
    for (quoi, faux) in [
        ("sans RECIF_PUBLIE", exe([0, 2, 0], &locale, LICENCES)),
        ("d'un autre commit", exe([0, 2, 0], &autre, LICENCES)),
        ("sans commit", exe([0, 2, 0], "publiee", LICENCES)),
        ("sans licences", exe([0, 2, 0], &publiee, "")),
    ] {
        banc.fait(&faux);
        refuse(&banc, quoi);
    }
    banc.fait(&exe([0, 2, 0], &publiee, LICENCES));
    fs::write(banc.lieu("depot/oublie.txt"), "pas dans le commit").unwrap();
    refuse(&banc, "arbre modifié");
    fs::remove_file(banc.lieu("depot/oublie.txt")).unwrap();
    let textes = dll().replace(".dll", "-licences.txt");
    fs::remove_file(banc.lieu("depot/vendor/mpv").join(textes)).unwrap();
    refuse(&banc, "DLL sans ses licences");
    // La DLL n'est pas publiée avec ses sources.
    banc.lecteur("");
    banc.commettre();
    refuse(&banc, "sans Release du lecteur");
}

/// Pour essayer l'installeur : tout le reste est comme en vrai, et rien de cela ne peut se publier.
#[test]
fn un_essai_se_dit_a_l_installeur() {
    let banc = Banc::nouveau();
    banc.fait(&exe([0, 2, 0], &format!("locale_{}", banc.commit), ""));
    let ailleurs = banc.lieu("ailleurs");
    let ailleurs = ailleurs.to_str().unwrap();
    let (fait, dit) = banc.empaqueter(&["-Essai", "42"]);
    assert!(!fait, "sans dossier : {dit}");
    let (fait, dit) = banc.empaqueter(&["-Essai", "42", "-DossierEssai", ailleurs]);
    assert!(fait, "{dit}");
    let notes = banc.notes();
    assert!(notes.contains("publiee [] commit"), "{notes}");
    assert!(notes.contains("/DEssai=42"), "{notes}");
    assert!(
        notes.contains("/DDossierEssai=") && notes.contains(r"\ailleurs "),
        "{notes}"
    );
    banc.refaire_le_brouillon();
    banc.git(&["tag", "v0.2.0"]);
    banc.refuse("un essai", &[]);
}

#[test]
fn sans_publier_tout_se_verifie_et_rien_ne_part() {
    let banc = Banc::nouveau();
    banc.mettre_en_brouillon();
    let avant = banc.noms("brouillon");
    let (fait, dit) = banc.publier(&[], &[]);
    assert!(fait, "{dit}");
    let notes = banc.notes();
    assert!(notes.contains("signe usuelle"), "{notes}");
    assert!(
        !notes.contains("release upload") && !notes.contains("release edit"),
        "{notes}"
    );
    // La garde a lu les notes, et ce que pose l'installeur.
    assert!(
        notes.contains("garde texte [Une version Des notes"),
        "{notes}"
    );
    let dossier = notes.lines().find(|l| l.starts_with("garde dossier"));
    let dossier = dossier.unwrap_or_else(|| panic!("{notes}"));
    for nom in [
        "Recif-Setup-0.2.0.exe",
        "recif-0.2.0.zip",
        "recif.exe",
        "rendre-windows.ps1",
    ] {
        assert!(dossier.contains(nom), "{nom} : {dossier}");
    }
    assert!(!dossier.contains(".xz"), "{dossier}");
    // L'attestation est celle du travail qui construit, pour ce commit et cette étiquette.
    let atteste = notes.lines().find(|l| l.contains("attestation")).unwrap();
    for mot in [
        &*banc.commit,
        "refs/tags/v0.2.0",
        "/.github/workflows/release.yml",
    ] {
        assert!(atteste.contains(mot), "{atteste}");
    }
    assert_eq!(banc.noms("brouillon"), avant);
    // Une signature qui ne part pas ne reste pas (R3195).
    assert_eq!(banc.noms("depot/target"), ["dist", "publie"]);
}

#[test]
fn publier_envoie_la_signature_puis_ouvre_la_version() {
    let banc = Banc::nouveau();
    banc.mettre_en_brouillon();
    // Celle d'un envoi coupé : elle se refait.
    fs::write(banc.lieu("brouillon/recif.json.minisig"), "une moitié").unwrap();
    let (fait, dit) = banc.publier(&["-Publier"], &[]);
    assert!(fait, "{dit}");
    assert!(banc.lieu("brouillon.publiee").exists());
    let notes = banc.notes();
    let place = |quoi: &str| {
        notes
            .find(quoi)
            .unwrap_or_else(|| panic!("{quoi} : {notes}"))
    };
    assert!(place("garde texte") < place("signe usuelle"));
    assert!(place("release upload v0.2.0") < place("release edit v0.2.0"));
    let signature = fs::read_to_string(banc.lieu("brouillon/recif.json.minisig")).unwrap();
    assert_eq!(signature.lines().count(), 4);
    // Publiée, elle ne se refait pas.
    let dit = banc.refuse("déjà publiée", &[]);
    assert!(dit.contains("brouillon"), "{dit}");
}

#[test]
fn un_brouillon_modifie_apres_la_ci_est_refuse() {
    let banc = Banc::nouveau();
    banc.mettre_en_brouillon();
    let la = banc.lieu("brouillon");
    let changer = |nom: &str| {
        let mut octets = fs::read(la.join(nom)).unwrap();
        let fin = octets.len() - 1;
        octets[fin] ^= 1;
        fs::write(la.join(nom), octets).unwrap();
    };
    for nom in [
        "recif.exe.xz",
        "Recif-Setup-0.2.0.exe",
        "recif.json",
        "recif-0.2.0.zip",
    ] {
        changer(nom);
        banc.refuse(nom, &[]);
        // Ses sommes refaites avec lui, seule l'attestation le dit.
        banc.refaire_les_sommes();
        banc.refuse(nom, &[]);
        banc.refaire_le_brouillon();
    }
    fs::write(la.join("en-plus.exe"), "personne ne l'a construit").unwrap();
    banc.refuse("un fichier en plus", &[]);
    banc.refaire_le_brouillon();
    fs::remove_file(la.join("recif.png.xz")).unwrap();
    banc.refuse("un fichier en moins", &[]);
    banc.refaire_le_brouillon();
    // Changé entre la vérification et l'ouverture : la signature repart, et rien ne s'ouvre.
    for changement in ["GH_NOTES", "GH_CHANGE"] {
        let (fait, dit) = banc.publier(&["-Publier"], &[(changement, "1")]);
        assert!(!fait, "{changement} : {dit}");
        let notes = banc.notes();
        assert!(
            notes.contains("delete-asset") && !notes.contains("release edit"),
            "{notes}"
        );
        assert!(!la.join("recif.json.minisig").exists());
    }
}

#[test]
fn ni_un_autre_commit_ni_un_refus_de_la_garde_ne_se_signent() {
    let mut banc = Banc::nouveau();
    banc.mettre_en_brouillon();
    banc.refuse("la garde", &[("RECIF_GARDE", "1")]);
    banc.refuse("la garde en panne", &[("RECIF_GARDE", "2")]);
    // L'étiquette a bougé depuis.
    banc.commettre();
    banc.git(&["tag", "-f", "v0.2.0"]);
    banc.refuse("un autre commit", &[]);
    // recif.exe se dit d'une autre version que le manifeste, empaquetés et attestés ensemble.
    let vieux = exe([0, 1, 0], &format!("publiee_{}", banc.commit), LICENCES);
    banc.fait(&vieux);
    let (fait, dit) = banc.empaqueter(&[]);
    assert!(fait, "{dit}");
    banc.refaire_le_brouillon();
    banc.refuse("une autre version", &[]);
}

/// Au changement de clé, chaque Récif déjà publié doit connaître l'une de celles qui signent (R3196).
#[test]
fn chaque_version_publiee_doit_croire_une_des_signatures() {
    let mut banc = Banc::nouveau();
    // La version d'avant ne connaît que l'étrangère et celle de secours.
    let signer = Command::new("python")
        .arg("-I")
        .arg(vrai_depot().join("outils/essai-maj/signer.py"))
        .arg("--cles")
        .output()
        .unwrap();
    let cles = String::from_utf8(signer.stdout).unwrap();
    let cle = |nom: &str| {
        let ligne = cles.lines().find(|ligne| ligne.starts_with(nom)).unwrap();
        ligne.split(' ').nth(1).unwrap().to_owned()
    };
    let la = banc.lieu("depot/crates/recif-pose/src/cles.rs");
    // L'ancienne étiquette a son propre jeu de clés, indépendant des clés de la version en cours.
    let siennes = format!(
        "const VRAIES: [Cle; 2] = [\n    Cle(\"{}\"),\n    Cle(\"{}\"),\n];",
        cle("etrangere"),
        cle("secours")
    );
    fs::write(&la, siennes).unwrap();
    banc.commettre();
    banc.git(&["tag", "v0.1.0"]);
    fs::write(banc.lieu("brouillon.versions"), r#"[{"tagName":"v0.1.0"}]"#).unwrap();
    banc.mettre_en_brouillon();
    let dit = banc.refuse("personne ne la croirait", &[]);
    assert!(dit.contains("v0.1.0"), "{dit}");
    let (fait, dit) = banc.publier(&["-Publier", "-SecondeCle", "secours"], &[]);
    assert!(fait, "{dit}");
    let notes = banc.notes();
    assert!(
        notes.find("signe usuelle") < notes.find("signe secours"),
        "{notes}"
    );
    let signature = fs::read_to_string(banc.lieu("brouillon/recif.json.minisig")).unwrap();
    assert_eq!(signature.lines().count(), 8);
}
