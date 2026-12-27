//! `packaging/recif.iss`, l'installeur. Son texte se compare toujours au code qu'il complète. L'installer et le désinstaller
//! pour de vrai se fait à la main, détourné : un dossier temporaire, une racine d'essai du registre, et un faux `recif.exe` qui
//! note ce qu'on lui demande. Le vrai n'est jamais lancé, et celui de la personne n'entend rien.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use recif_lien::essais::RacineDEssai;
use recif_lien::paquets::COMPAGNONS;
use tempfile::TempDir;

const PORTE: &str = env!("CARGO_BIN_EXE_recif-porte");

fn depot() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn lire(chemin: &str) -> String {
    let texte = fs::read_to_string(depot().join(chemin)).unwrap();
    texte.replace("\r\n", "\n")
}

/// Les noms entre guillemets de ce texte, qui finissent par `.json`.
fn json(texte: &str) -> BTreeSet<&str> {
    let mots = texte.split(['"', '\\']);
    mots.filter(|mot| mot.ends_with(".json")).collect()
}

#[test]
fn l_installeur_suit_le_code_qu_il_complete() {
    let iss = lire("packaging/recif.iss");
    assert!(iss.starts_with('\u{feff}'), "sans BOM, ISCC lit de l'ANSI");
    // Chaque fichier de la mise à jour s'efface, sauf ce qu'elle a refusé : un nom nouveau se décide ici aussi.
    let lieux = lire("crates/recif-pose/src/lieux.rs");
    let mut attendus = json(&lieux);
    assert!(attendus.remove("refusees.json"));
    let (_, suite) = iss.split_once("[InstallDelete]").unwrap();
    let (efface, _) = suite.split_once("[Run]").unwrap();
    assert_eq!(json(efface), attendus);
    assert!(lieux.contains(r#"join("etat")"#) && efface.contains(r"maj\etat"));
    // Le nom du verrou.
    let verrou = lire("crates/recif-pose/src/verrou.rs");
    assert!(verrou.contains(r"Local\Recif-pose-{empreinte}") && verrou.contains("[..8]"));
    assert!(iss.contains(r"'Local\Recif-pose-' + Copy(GetSHA256OfString("));
    // Une désinstallation sans recif.exe efface ce qu'efface uninstall.ps1.
    let uninstall = lire("scripts/uninstall.ps1");
    let (_, suite) = uninstall.split_once("foreach ($nom in 'porte'").unwrap();
    let (noms, _) = suite.split_once(')').unwrap();
    for nom in noms.split('\'').filter(|nom| nom.len() > 2) {
        assert!(iss.contains(&format!("Local + '{nom}'")), "{nom}");
    }
    let (_, apres) = iss.split_once("usPostUninstall:").unwrap();
    assert!(apres.contains(r"%LOCALAPPDATA%\Recif\ailleurs"));
    // La mise à jour écrit sa version sur la ligne de cet installeur.
    let (_, identite) = iss.split_once("Identite \"{{").unwrap();
    let identite = &identite[..identite.find('"').unwrap()];
    let lien = lire("crates/recif-lien/src/installation.rs");
    assert!(
        lien.contains(&format!(r"Uninstall\{{{identite}_is1")),
        "{identite}"
    );
    // Il ne lance que ce qu'il pose, et Windows PowerShell.
    assert!(!iss.contains("taskkill"));
}

#[test]
fn tout_ce_que_recif_attend_s_empaquete() {
    let script = lire("scripts/empaqueter.ps1");
    for nom in COMPAGNONS {
        assert!(script.contains(&format!("'{nom}'")), "{nom}");
    }
}

/// Compilé par Windows PowerShell, qui porte un compilateur C#. Il note sa demande, son instance, et si le verrou de la mise à jour est
/// pris ; il rend le code écrit dans `<demande>.code`, à côté des notes.
const FAUX_RECIF: &str = r#"
using System; using System.IO; using System.Linq; using System.Security.Cryptography; using System.Text; using System.Threading;
static class Faux {
    static int Main(string[] mots) {
        var notes = Environment.GetEnvironmentVariable("RECIF_NOTES");
        var ici = Path.GetDirectoryName(System.Reflection.Assembly.GetExecutingAssembly().Location).ToLowerInvariant();
        var somme = SHA256.Create().ComputeHash(Encoding.UTF8.GetBytes(ici)).Take(8).Select(o => o.ToString("x2"));
        Mutex verrou;
        var tenu = Mutex.TryOpenExisting("Local\\Recif-pose-" + string.Concat(somme), out verrou);
        var marque = Path.Combine(Environment.GetEnvironmentVariable("LOCALAPPDATA"), "Recif\\porte\\installation.txt");
        File.AppendAllText(notes, string.Join(" ", mots) + (tenu ? " [verrou]" : "") + (File.Exists(marque) ? " [marque]" : "")
            + " " + Environment.GetEnvironmentVariable("RECIF_INSTANCE") + "\n");
        var code = Path.Combine(Path.GetDirectoryName(notes), mots[0].TrimStart('-') + ".code");
        return File.Exists(code) ? int.Parse(File.ReadAllText(code)) : 0;
    }
}
"#;

struct Banc {
    _essai: RacineDEssai,
    racine: PathBuf,
    _temporaire: TempDir,
}

impl Banc {
    fn nouveau() -> Self {
        let temporaire = tempfile::tempdir().unwrap();
        let longue = fs::canonicalize(temporaire.path()).unwrap();
        let longue = longue.to_str().unwrap().trim_start_matches(r"\\?\");
        let racine = Path::new(longue).join("à moi [1]");
        let banc = Self {
            _essai: RacineDEssai::nouvelle(),
            racine,
            _temporaire: temporaire,
        };
        for dossier in [
            "pose/recif/compagnons/0.2.0",
            "pose/lecteur",
            "donnees",
            "menu",
        ] {
            fs::create_dir_all(banc.lieu(dossier)).unwrap();
        }
        fs::write(banc.lieu("faux.cs"), FAUX_RECIF).unwrap();
        let commande = "Add-Type -Path $env:SOURCE -OutputAssembly $env:EXE -OutputType WindowsApplication \
                        -ReferencedAssemblies System.Core";
        let rendu = Command::new("powershell.exe")
            .args(["-NoLogo", "-NoProfile", "-Command", commande])
            .env("SOURCE", banc.lieu("faux.cs"))
            // Add-Type lit les crochets comme un motif.
            .env("EXE", banc.racine.with_file_name("faux.exe"))
            .env_remove("PSModulePath")
            .output()
            .unwrap();
        assert!(rendu.status.success(), "{rendu:?}");
        fs::copy(
            banc.racine.with_file_name("faux.exe"),
            banc.lieu("pose/recif/recif.exe"),
        )
        .unwrap();
        let compagnons = banc.lieu("pose/recif/compagnons/0.2.0");
        fs::copy(PORTE, compagnons.join("recif-porte.exe")).unwrap();
        fs::copy(
            depot().join("scripts/rendre-windows.ps1"),
            compagnons.join("rendre-windows.ps1"),
        )
        .unwrap();
        for nom in [
            "libmpv-0123456789ab.dll",
            "libmpv-0123456789ab-licences.txt",
        ] {
            fs::write(banc.lieu("pose/lecteur").join(nom), "le lecteur").unwrap();
        }
        fs::write(banc.lieu("donnees/etat.json"), "les réglages").unwrap();
        banc
    }

    fn lieu(&self, quoi: &str) -> PathBuf {
        self.racine.join(quoi.replace('/', "\\"))
    }

    fn app(&self, quoi: &str) -> PathBuf {
        self.lieu("local/Programs/Recif").join(quoi)
    }

    fn compiler(&self) {
        let iscc = std::env::var_os("RECIF_ISCC").expect("RECIF_ISCC : le chemin d'ISCC.exe");
        let chemin = |quoi: &Path| quoi.to_str().unwrap().to_owned();
        let rendu = Command::new(iscc)
            .arg("/Q")
            .arg("/DVersion=0.2.0")
            .arg(format!("/DPose={}", chemin(&self.lieu("pose"))))
            .arg(format!("/DEssai={}", process::id()))
            .arg(format!("/DDossierEssai={}", chemin(&self.racine)))
            .arg(format!("/O{}", chemin(&self.racine)))
            .arg(depot().join("packaging/recif.iss"))
            .output()
            .unwrap();
        let dit = [rendu.stdout, rendu.stderr].concat();
        assert!(rendu.status.success(), "{}", String::from_utf8_lossy(&dit));
    }

    fn lancer(&self, exe: &Path, mots: &[&str]) -> i32 {
        let sorti = Command::new(exe)
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
            .args(mots)
            .env("RECIF_NOTES", self.lieu("notes.txt"))
            .status()
            .unwrap();
        sorti.code().unwrap()
    }

    fn installer(&self) -> i32 {
        self.lancer(&self.lieu("Recif-Essai-0.2.0.exe"), &[])
    }

    fn desinstaller(&self, mots: &[&str]) -> i32 {
        self.lancer(&self.app("unins000.exe"), mots)
    }

    /// Le programme de désinstallation s'efface par une copie de lui, qui finit un peu après.
    fn parti(&self, dossier: &Path) {
        let debut = std::time::Instant::now();
        while dossier.exists() && debut.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let restent = fs::read_dir(dossier).into_iter().flatten();
        let restent: Vec<_> = restent.map(|e| e.unwrap().file_name()).collect();
        assert!(!dossier.exists(), "{} : {restent:?}", dossier.display());
    }

    fn rendre_le_code(&self, demande: &str, code: Option<i32>) {
        let fichier = self.lieu(&format!("{demande}.code"));
        match code {
            Some(code) => fs::write(fichier, code.to_string()).unwrap(),
            None => fs::remove_file(fichier).unwrap(),
        }
    }

    /// Ce que le faux Récif a noté. Lancé en fond, il a pu le faire après l'installeur.
    fn notes(&self, combien: usize) -> Vec<String> {
        let fichier = self.lieu("notes.txt");
        let debut = std::time::Instant::now();
        loop {
            let notes = fs::read_to_string(&fichier).unwrap_or_default();
            if notes.lines().count() >= combien || debut.elapsed().as_secs() > 20 {
                let _ = fs::remove_file(&fichier);
                // Lancé sans attendre, `--fond` voit l'installeur encore là, ou déjà parti.
                let fixe = |ligne: &str| match ligne.strip_prefix("--fond") {
                    Some(_) => "--fond".to_owned(),
                    None => ligne.to_owned(),
                };
                return notes.lines().map(fixe).collect();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// Ce que dit reg.exe de cette clé ; vide si elle n'existe pas.
    fn cle(&self, chemin: &str) -> String {
        let rendu = Command::new("reg.exe")
            .args(["query", chemin, "/s"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&rendu.stdout).into_owned()
    }

    /// La ligne d'essai dans les applications de Windows.
    fn ligne(&self) -> String {
        let cle = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall";
        self.cle(&format!(r"{cle}\Recif-Essai-{}_is1", process::id()))
    }
}

impl Drop for Banc {
    fn drop(&mut self) {
        // Un essai raté ne laisse pas sa ligne dans les applications de Windows.
        for (demande, code) in [("desinstaller", 0), ("quit", 0)] {
            let _ = fs::write(self.lieu(&format!("{demande}.code")), code.to_string());
        }
        if self.app("unins000.exe").exists() {
            let _ = self.desinstaller(&[]);
        }
    }
}

#[test]
#[ignore = "RECIF_ISCC : un Inno Setup 6 ; pose puis retire une ligne d'essai dans les applications de Windows"]
fn installer_mettre_par_dessus_et_desinstaller() {
    let banc = Banc::nouveau();
    banc.compiler();
    let instance = format!("essai-installeur-{}", process::id());

    // La première fois : rien à fermer.
    assert_eq!(banc.installer(), 0);
    let attendues = [
        format!("--installer --essai [verrou] {instance}"),
        "--fond".to_owned(),
    ];
    assert_eq!(banc.notes(2), attendues);
    for nom in [
        "recif.exe",
        "libmpv-0123456789ab.dll",
        "libmpv-0123456789ab-licences.txt",
        r"compagnons\0.2.0\recif-porte.exe",
    ] {
        assert!(banc.app(nom).exists(), "{nom}");
    }
    assert!(banc.ligne().contains("0.2.0"), "{}", banc.ligne());

    // Par-dessus une version venue de la mise à jour, coupée en plein échange ; la DLL a été remplacée par la personne.
    let maj = banc.lieu("local/Recif/maj");
    for dossier in [
        maj.join("etat"),
        maj.join("0.3.0"),
        banc.app(r"compagnons\0.3.0"),
    ] {
        fs::create_dir_all(dossier).unwrap();
    }
    for nom in ["pose.json", "epreuve.json", "refusees.json"] {
        fs::write(maj.join(nom), "[]").unwrap();
    }
    for nom in ["recif.exe.precedent", "recif.exe.neuf"] {
        fs::write(banc.app(nom), "une autre version").unwrap();
    }
    fs::write(banc.app("libmpv-0123456789ab.dll"), "la sienne").unwrap();
    let porte = banc.lieu("local/Recif/porte");
    fs::create_dir_all(&porte).unwrap();
    fs::copy(PORTE, porte.join("recif-porte.exe")).unwrap();

    // Récif ne peut pas se fermer : rien ne change, et il n'est pas tué.
    banc.rendre_le_code("quit", Some(1));
    assert_ne!(banc.installer(), 0);
    assert_eq!(
        banc.notes(1),
        [format!("--quit [verrou] [marque] {instance}")]
    );
    assert!(maj.join("pose.json").exists() && banc.app("recif.exe.precedent").exists());
    assert!(!porte.join("installation.txt").exists());
    banc.rendre_le_code("quit", None);

    assert_eq!(banc.installer(), 0);
    let attendues = [
        format!("--quit [verrou] [marque] {instance}"),
        format!("--installer --essai [verrou] [marque] {instance}"),
    ];
    assert_eq!(banc.notes(3)[..2], attendues);
    for parti in ["pose.json", "epreuve.json", "etat"] {
        assert!(!maj.join(parti).exists(), "{parti}");
    }
    assert!(maj.join("refusees.json").exists() && maj.join("0.3.0").exists());
    assert!(!banc.app("recif.exe.precedent").exists() && !banc.app("recif.exe.neuf").exists());
    assert!(!porte.join("installation.txt").exists());
    let dll = fs::read_to_string(banc.app("libmpv-0123456789ab.dll")).unwrap();
    assert_eq!(dll, "la sienne");

    // Windows n'est pas rendu : rien ne s'efface.
    for code in [1, 2] {
        banc.rendre_le_code("desinstaller", Some(code));
        assert_ne!(banc.desinstaller(&["/EFFACERREGLAGES"]), 0);
        let demande = format!("--desinstaller --essai {instance}");
        assert_eq!(banc.notes(1), [demande]);
        assert!(banc.app("recif.exe").exists() && banc.app("unins000.exe").exists());
        assert!(!banc.ligne().is_empty() && banc.lieu("donnees/etat.json").exists());
    }
    banc.rendre_le_code("desinstaller", None);

    // Puis si : tout part, y compris ce que la mise à jour avait posé, sauf les réglages.
    assert_eq!(banc.desinstaller(&[]), 0);
    banc.parti(&banc.app(""));
    assert!(banc.ligne().is_empty());
    assert!(banc.lieu("donnees/etat.json").exists());
}

/// `recif.exe` a disparu, un antivirus par exemple : Windows est rendu quand même.
#[test]
#[ignore = "RECIF_ISCC : un Inno Setup 6 ; pose puis retire une ligne d'essai dans les applications de Windows"]
fn desinstaller_sans_recif_rend_windows() {
    for avec_la_porte in [true, false] {
        let banc = Banc::nouveau();
        banc.compiler();
        assert_eq!(banc.installer(), 0);
        let numero = process::id().to_string();
        let racine = format!(r"HKCU\Software\Recif-Essais\{numero}");
        let porte = banc.lieu("local/Recif/porte");
        fs::create_dir_all(&porte).unwrap();
        fs::copy(PORTE, porte.join("recif-porte.exe")).unwrap();
        let ecrire = |cle: &str, nom: &str, valeur: &str| {
            let cle = format!(r"{racine}\{cle}");
            let mots = ["add", &cle, "/v", nom, "/d", valeur, "/f"];
            assert!(
                Command::new("reg.exe")
                    .args(mots)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        };
        let allume = Command::new(porte.join("recif-porte.exe"))
            .args(["--allumer", "--essai", &numero])
            .status()
            .unwrap();
        assert!(allume.success());
        ecrire(
            "Run",
            "Recif",
            &format!("\"{}\" --fond", banc.app("recif.exe").display()),
        );
        ecrire("Run", "Autre", "autre.exe");
        ecrire(r"Explorer\StartupApproved\Run", "Recif", "0");
        fs::write(banc.lieu("menu/Récif.lnk"), "").unwrap();
        assert!(banc.cle(&racine).contains("recif-porte.exe"));

        fs::remove_file(banc.app("recif.exe")).unwrap();
        if !avec_la_porte {
            fs::remove_dir_all(&porte).unwrap();
        }
        let apercus = banc.lieu("local/Recif/apercus");
        fs::create_dir_all(&apercus).unwrap();
        fs::write(apercus.join("image.png"), "aperçu").unwrap();
        let copie = banc.lieu("local/Recif/ailleurs/note.txt");
        if avec_la_porte {
            fs::create_dir_all(copie.parent().unwrap()).unwrap();
            fs::write(&copie, "travail en cours").unwrap();
        }
        assert_eq!(banc.desinstaller(&["/EFFACERREGLAGES"]), 0);
        let reste = banc.cle(&racine);
        assert!(!reste.to_lowercase().contains("recif-porte"), "{reste}");
        assert!(
            !reste.contains("Reglages") && !reste.contains(r"\recif.exe"),
            "{reste}"
        );
        assert!(reste.contains("autre.exe"), "{reste}");
        assert!(!reste.contains("    Recif    "), "{reste}");
        assert!(!apercus.exists());
        if avec_la_porte {
            assert_eq!(fs::read_to_string(copie).unwrap(), "travail en cours");
        } else {
            banc.parti(&banc.lieu("local/Recif"));
        }
        banc.parti(&banc.app(""));
        banc.parti(&banc.lieu("donnees"));
        assert!(!banc.lieu("menu/Récif.lnk").exists());
        assert!(banc.ligne().is_empty());
    }
}
