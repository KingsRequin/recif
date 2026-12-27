//! La mise à jour avec le vrai `recif.exe`, sous un nom d'instance à lui, dans des dossiers temporaires. En fond, il ne
//! montre rien, et n'écoute pas Win+E.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Instant;

use recif_sys::instance;
use tempfile::TempDir;

struct Banc {
    racine: TempDir,
    instance: String,
}

impl Banc {
    fn nouveau(nom: &str) -> Self {
        let racine = tempfile::tempdir().unwrap();
        for dossier in ["programme", "neuf", "local", "roaming"] {
            fs::create_dir(racine.path().join(dossier)).unwrap();
        }
        let instance = format!("essai-maj-{nom}-{}", std::process::id());
        Self { racine, instance }
    }

    fn dans(&self, chemin: &str) -> PathBuf {
        self.racine.path().join(chemin)
    }

    fn lancer(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_recif"))
            .args(arguments)
            .env("APPDATA", self.dans("roaming"))
            .env("LOCALAPPDATA", self.dans("local"))
            .env("RECIF_INSTANCE", &self.instance)
            .output()
            .unwrap()
    }

    /// Pose une version « compilée ici », qui finit par ces octets.
    fn poser(&self, fin: &[u8]) -> Output {
        let neuf = self.dans("neuf/recif.exe");
        let mut octets = fs::read(env!("CARGO_BIN_EXE_recif")).unwrap();
        octets.extend(fin);
        fs::write(&neuf, octets).unwrap();
        let programme = self.dans("programme");
        let (programme, neuf) = (programme.to_str().unwrap(), neuf.to_str().unwrap());
        self.lancer(&["--poser", "--dans", programme, "--fichiers", neuf])
    }

    fn fin_de(&self, chemin: &str) -> Vec<u8> {
        let octets = fs::read(self.dans(chemin)).unwrap();
        octets[octets.len() - 4..].to_vec()
    }

    /// Le dossier de la mise à jour de cette instance.
    fn maj(&self) -> PathBuf {
        let recif = self.dans("local/Recif");
        let mut noms = fs::read_dir(recif).unwrap().map(|entree| entree.unwrap());
        noms.find(|entree| entree.file_name().to_string_lossy().starts_with("maj-"))
            .unwrap()
            .path()
    }
}

impl Drop for Banc {
    fn drop(&mut self) {
        let _ = instance::arreter(&self.instance, &|| {});
    }
}

/// Ce qu'en lisent les scripts de publication : d'où il vient, et si une Release est juste.
#[test]
fn il_dit_d_ou_il_vient_et_relit_une_release() {
    let depot = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let commande = ". $env:SCRIPT; (Get-Fabrication $env:EXE).Publiee";
    let dit = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-Command", commande])
        .env("SCRIPT", depot.join("scripts/publication.ps1"))
        .env("EXE", env!("CARGO_BIN_EXE_recif"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&dit.stdout).trim(),
        "False",
        "{dit:?}"
    );
    let banc = Banc::nouveau("relire");
    let neuve = depot.join("crates/recif-pose/tests/donnees/neuve");
    // Signée, mais son recif.exe est un texte, sans version.
    let sortie = banc.lancer(&["--relire", neuve.to_str().unwrap()]);
    assert_eq!(sortie.status.code(), Some(1));
    let dit = String::from_utf8_lossy(&sortie.stderr);
    assert!(dit.contains("ne dit pas sa version"), "{dit}");
    assert_eq!(fs::read_dir(banc.dans("roaming")).unwrap().count(), 0);
}

#[test]
fn il_dit_qu_il_demarre_et_rien_d_autre() {
    let banc = Banc::nouveau("sait");
    let sortie = banc.lancer(&["--sait-poser"]);
    assert!(sortie.status.success());
    assert!(sortie.stdout.is_empty() && sortie.stderr.is_empty());
    assert_eq!(fs::read_dir(banc.dans("roaming")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(banc.dans("local")).unwrap().count(), 0);
}

#[test]
fn un_veilleur_mal_demande_ne_fait_rien() {
    let banc = Banc::nouveau("mal");
    assert!(!banc.lancer(&["--poser", "--fermer"]).status.success());
    assert_eq!(fs::read_dir(banc.dans("local")).unwrap().count(), 0);
}

/// Le vrai Récif dit qu'il vit, tient, et ne compte pas son arrêt pour une chute.
#[test]
fn le_vrai_recif_se_pose_se_remplace_et_revient() {
    let banc = Banc::nouveau("pose");
    let reussi = |sortie: &Output| {
        let dit = String::from_utf8_lossy(&sortie.stderr).into_owned();
        println!("{dit}");
        assert!(sortie.status.success(), "{dit}");
    };
    reussi(&banc.poser(b"un.."));
    assert_eq!(banc.fin_de("programme/recif.exe"), b"un..");
    let debut = Instant::now();
    reussi(&banc.poser(b"deux"));
    println!("posé et éprouvé en {:?}", debut.elapsed());
    assert_eq!(banc.fin_de("programme/recif.exe"), b"deux");
    assert_eq!(banc.fin_de("programme/recif.exe.precedent"), b"un..");
    let epreuve = || fs::read_to_string(banc.maj().join("epreuve.json")).unwrap();
    assert!(epreuve().contains("numero"), "inscrit : {}", epreuve());
    instance::arreter(&banc.instance, &|| {}).unwrap();
    assert!(
        epreuve().contains(r#""ouverte":null"#),
        "arrêté : {}",
        epreuve()
    );
    assert!(epreuve().contains(r#""chutes":0"#));
    // Le journal du veilleur ne porte aucun chemin.
    let journal = fs::read_to_string(banc.dans("roaming/Recif/recif-pose.log")).unwrap();
    assert!(
        journal.contains("elle tient") && !journal.contains(r":\"),
        "{journal}"
    );
    let programme = banc.dans("programme");
    reussi(&banc.lancer(&["--poser", "--dans", programme.to_str().unwrap(), "--retour"]));
    assert_eq!(banc.fin_de("programme/recif.exe"), b"un..");
    // Pris, la main dit qu'il tourne.
    assert!(instance::prendre(&banc.instance).unwrap().is_none());
}
