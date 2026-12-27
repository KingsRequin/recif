//! L'échange avec de vrais processus : le petit Récif (`src/bin/petit-recif.rs`), sous un nom d'instance à lui, dans un
//! dossier temporaire. Chacun s'arrête par `--quit`, ou seul au bout de 90 s.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};
use std::time::Instant;

use recif_pose::Monde;
use recif_pose::monde::{Comment, Processus, Windows};
use recif_sys::instance;
use tempfile::TempDir;

struct Banc {
    racine: TempDir,
    instance: String,
    /// Le petit Récif installé d'abord.
    premier: Option<Child>,
}

impl Banc {
    /// Un petit Récif de ce caractère est installé, et tourne.
    fn nouveau(nom: &str) -> Self {
        let racine = tempfile::tempdir().unwrap();
        for dossier in ["programme", "donnees", "neuf"] {
            fs::create_dir(racine.path().join(dossier)).unwrap();
        }
        let instance = format!("essai-pose-{nom}-{}", std::process::id());
        let premier = None;
        let mut banc = Self {
            racine,
            instance,
            premier,
        };
        banc.ecrire(&banc.exe(), "ancien#tient");
        fs::write(banc.racine.path().join("donnees/etat.json"), "avant").unwrap();
        let mut vieux = Command::new(banc.exe());
        banc.premier = Some(banc.habiller(&mut vieux).spawn().unwrap());
        banc.attendre_l_instance();
        banc
    }

    fn exe(&self) -> PathBuf {
        self.racine.path().join("programme/recif.exe")
    }

    /// Un exe valable, dont la fin dit le caractère.
    fn ecrire(&self, ou: &Path, fin: &str) {
        let mut octets = fs::read(env!("CARGO_BIN_EXE_petit-recif")).unwrap();
        octets.extend([b' '; 32]);
        octets.extend(format!("#{fin}").bytes());
        fs::write(ou, octets).unwrap();
    }

    fn habiller<'a>(&self, commande: &'a mut Command) -> &'a mut Command {
        commande
            .env("PETIT_RECIF", self.racine.path())
            .env("PETIT_RECIF_INSTANCE", &self.instance)
    }

    fn attendre_l_instance(&self) {
        let debut = Instant::now();
        // Regarder par l'instance la lui prendrait au moment où il la demande.
        while !self.racine.path().join("ne").exists() {
            assert!(
                debut.elapsed().as_secs() < 30,
                "le petit Récif n'est pas né"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn tourne(&self) -> bool {
        // Prise, la main est rendue aussitôt.
        instance::prendre(&self.instance).unwrap().is_none()
    }

    /// Pose une version de ce caractère, par un veilleur qui est un vrai processus.
    fn poser(&self, caractere: &str) -> Output {
        let neuf = self.racine.path().join("neuf/recif.exe");
        self.ecrire(&neuf, &format!("neuf#{caractere}"));
        let veilleur = self.racine.path().join("veilleur.exe");
        self.ecrire(&veilleur, "veilleur#tient");
        let mut commande = Command::new(&veilleur);
        let sortie = self
            .habiller(&mut commande)
            .arg("--poser")
            .arg(&neuf)
            .output()
            .unwrap();
        println!(
            "{caractere} : {}",
            String::from_utf8_lossy(&sortie.stdout).trim()
        );
        println!("{}", String::from_utf8_lossy(&sortie.stderr));
        sortie
    }

    /// « ancien » ou « neuf ».
    fn installe(&self) -> String {
        let octets = fs::read(self.exe()).unwrap();
        let fin = String::from_utf8_lossy(&octets[octets.len() - 24..]).into_owned();
        fin.rsplit('#').nth(1).unwrap().trim().to_owned()
    }
}

impl Drop for Banc {
    fn drop(&mut self) {
        let _ = instance::arreter(&self.instance, &|| {});
        if let Some(mut premier) = self.premier.take() {
            let _ = premier.kill();
            let _ = premier.wait();
        }
    }
}

#[test]
fn une_neuve_qui_tient_prend_la_place() {
    let banc = Banc::nouveau("tient");
    let sortie = banc.poser("tient");
    assert!(String::from_utf8_lossy(&sortie.stdout).contains("Posee"));
    assert_eq!(banc.installe(), "neuf");
    assert!(banc.tourne());
}

#[test]
fn une_neuve_qui_meurt_rend_l_ancienne() {
    let banc = Banc::nouveau("tombe");
    let debut = Instant::now();
    let sortie = banc.poser("tombe");
    let duree = debut.elapsed();
    println!("l'ancienne tourne de nouveau, et vérifiée, après {duree:?}");
    assert!(String::from_utf8_lossy(&sortie.stdout).contains("Revenue(Morte(1), true)"));
    assert_eq!(banc.installe(), "ancien");
    assert!(banc.tourne());
    let refusees = fs::read_to_string(banc.racine.path().join("maj/refusees.json")).unwrap();
    assert_eq!(refusees, r#"["0.2.0"]"#);
    let etat = fs::read_to_string(banc.racine.path().join("donnees/etat.json")).unwrap();
    assert_eq!(etat, "avant");
}

/// Rien ne prouve qu'elle est malade : elle se retentera.
#[test]
fn une_neuve_qui_meurt_avant_de_parler_n_est_pas_refusee() {
    let banc = Banc::nouveau("meurt");
    let sortie = banc.poser("meurt");
    let dit = String::from_utf8_lossy(&sortie.stdout);
    assert!(dit.contains("Revenue(NeDemarrePas, true)"), "{dit}");
    assert_eq!(banc.installe(), "ancien");
    assert!(banc.tourne());
    let maj = banc.racine.path().join("maj");
    assert!(!maj.join("refusees.json").exists() && maj.join("essais.json").exists());
}

#[test]
fn une_neuve_qui_ne_demarre_pas_n_arrete_meme_pas_l_ancienne() {
    let banc = Banc::nouveau("casse");
    let sortie = banc.poser("casse");
    assert!(String::from_utf8_lossy(&sortie.stdout).contains("PasMaintenant(NeDemarrePas)"));
    assert!(!String::from_utf8_lossy(&sortie.stderr).contains("est arrêté"));
    assert_eq!(banc.installe(), "ancien");
    assert!(banc.tourne());
}

/// Récif finit ce qu'il écrit : le veilleur l'attend, et ne le tue pas.
#[test]
fn le_veilleur_attend_la_fin_de_celui_qui_l_a_lance() {
    let mut banc = Banc::nouveau("partant");
    let mut premier = banc.premier.take().unwrap();
    let numero = premier.id();
    let ne = instance::naissance_du_processus(numero).unwrap();
    let nom = banc.instance.clone();
    let veilleur = std::thread::spawn(move || {
        let partant = Some(Processus { numero, ne });
        Windows::nouveau(nom, partant, Comment::EnFond, &|_| {}).arreter()
    });
    instance::arreter(&banc.instance, &|| {}).unwrap();
    assert_eq!(veilleur.join().unwrap(), Ok(()));
    assert_eq!(premier.wait().unwrap().code(), Some(0), "il a fini seul");
}

/// Le veilleur est tué en plein travail, par Windows et non par une simulation : `recif.exe` se lance, et répare.
#[test]
fn un_veilleur_tue_laisse_un_recif_qui_se_lance() {
    let banc = Banc::nouveau("tue");
    let neuf = banc.racine.path().join("neuf/recif.exe");
    banc.ecrire(&neuf, "neuf#muet");
    let veilleur = banc.racine.path().join("veilleur.exe");
    banc.ecrire(&veilleur, "veilleur#tient");
    let mut commande = Command::new(&veilleur);
    let mut enfant = banc
        .habiller(&mut commande)
        .arg("--poser")
        .arg(&neuf)
        .spawn()
        .unwrap();
    // La neuve est en place, et se tait : le veilleur l'attend.
    let debut = Instant::now();
    while banc.installe() != "neuf" {
        assert!(debut.elapsed().as_secs() < 30, "l'échange ne vient pas");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    enfant.kill().unwrap();
    enfant.wait().unwrap();
    let mut commande = Command::new(banc.exe());
    let sortie = banc
        .habiller(&mut commande)
        .arg("--reprendre")
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&sortie.stdout).contains("Finie"),
        "{sortie:?}"
    );
    assert!(!banc.racine.path().join("maj/pose.json").exists());
    assert!(banc.racine.path().join("maj/epreuve.json").exists());
}
