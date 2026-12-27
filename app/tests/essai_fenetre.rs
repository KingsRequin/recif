//! La fenêtre d'essai (`--essai-fenetre`, R325) ne parle jamais à l'instance unique. Une
//! instance d'essai, à un nom à elle (`RECIF_INSTANCE`, R326), retient ce qu'elle reçoit : un
//! lancement ordinaire lui passerait sa demande, la fenêtre d'essai ne lui passe rien. Elle n'est
//! lancée ici que mal écrite ou sur un dossier qu'elle ne peut pas montrer : elle sort alors en
//! erreur avant toute fenêtre (les tests tournent pendant que l'utilisateur travaille). Les
//! données vont dans un dossier temporaire ; elle écrit son propre journal,
//! `recif-essai-fenetre.log`, et ni l'état ni le journal de l'instance.

use std::ffi::OsString;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use recif_sys::instance::{self, Demande, DepuisWindows, Quoi, Reponse, unites_du_chemin};
use recif_sys::signal::Signal;

/// Une place bien écrite, qui ne sert pas : la fenêtre d'essai sort avant de s'ouvrir. Hors des écrans, elle
/// ne protégerait de rien, Windows ramènerait la fenêtre à l'écran (R719).
const PLACE: &str = "-32000,-32000,800,600";

/// Ce qu'a laissé un lancement de la fenêtre d'essai.
struct Sortie {
    succes: bool,
    erreur: String,
    journal: String,
    /// Les demandes que l'instance d'essai a reçues pendant le lancement.
    recues: Vec<Demande>,
}

/// Lance `recif.exe --essai-fenetre` avec `arguments`, face à une instance d'essai nommée d'après
/// `test`. Attend au plus 30 s.
fn essayer(test: &str, arguments: &[OsString]) -> Sortie {
    let nom = format!("essai-fenetre-{test}-{}", std::process::id());
    let recepteur = instance::prendre(&nom)
        .expect("instance d'essai")
        .expect("nom libre");
    let (envoi, reception) = mpsc::channel();
    recepteur.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));
    let donnees = tempfile::tempdir().unwrap();
    let debut = Instant::now();
    let mut enfant = Command::new(env!("CARGO_BIN_EXE_recif"))
        .arg("--essai-fenetre")
        .args(arguments)
        .env("APPDATA", donnees.path())
        .env("RECIF_INSTANCE", &nom)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let statut = loop {
        if let Some(statut) = enfant.try_wait().unwrap() {
            break statut;
        }
        if debut.elapsed() > Duration::from_secs(30) {
            enfant.kill().unwrap();
            let _ = enfant.wait();
            panic!("la fenêtre d'essai n'est pas sortie seule au bout de 30 s");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let sortie = enfant.wait_with_output().unwrap();
    drop(recepteur);
    let recif = donnees.path().join("Recif");
    let journal =
        std::fs::read_to_string(recif.join("recif-essai-fenetre.log")).unwrap_or_default();
    let ecrits: Vec<_> = (std::fs::read_dir(&recif).into_iter().flatten())
        .map(|f| f.unwrap().file_name())
        .collect();
    assert_eq!(
        ecrits,
        ["recif-essai-fenetre.log"],
        "ni l'état ni le journal d'une instance"
    );
    // L'interface annonce son démarrage avant toute fenêtre : l'essai s'est arrêté avant.
    assert!(
        !journal.contains("démarre"),
        "aucune fenêtre ouverte :\n{journal}"
    );
    Sortie {
        succes: statut.success(),
        erreur: String::from_utf8_lossy(&sortie.stderr).into_owned(),
        journal,
        recues: reception.try_iter().collect(),
    }
}

/// Vérifie qu'un lancement a échoué pour `raison`, sans rien transmettre.
fn sans_rien_transmettre(sortie: &Sortie, raison: &str) {
    assert!(
        !sortie.succes,
        "erreur attendue, journal :\n{}",
        sortie.journal
    );
    assert!(sortie.erreur.contains(raison), "{}", sortie.erreur);
    assert!(sortie.journal.contains(raison), "{}", sortie.journal);
    assert!(
        sortie.recues.is_empty(),
        "rien n'est transmis à l'instance : {:?}",
        sortie.recues
    );
}

fn arguments(textes: &[&str]) -> Vec<OsString> {
    textes.iter().map(OsString::from).collect()
}

#[test]
fn sans_place_rien_n_est_transmis() {
    let sortie = essayer("sans-place", &[]);
    sans_rien_transmettre(&sortie, "--essai-fenetre sans --place");
}

#[test]
fn dossier_absent_rien_n_est_transmis() {
    let temporaire = tempfile::tempdir().unwrap();
    let absent = temporaire.path().join("n'existe pas");
    let mut tout = arguments(&["--place", PLACE, "--dossier"]);
    tout.push(absent.into_os_string());
    let sortie = essayer("dossier-absent", &tout);
    sans_rien_transmettre(&sortie, "--dossier ");
}

#[test]
fn second_dossier_absent_rien_n_est_transmis() {
    let temporaire = tempfile::tempdir().unwrap();
    let mut tout = arguments(&["--place", PLACE, "--dossier"]);
    tout.push(temporaire.path().as_os_str().to_owned());
    tout.push("--second".into());
    tout.push(temporaire.path().join("n'existe pas").into_os_string());
    let sortie = essayer("second-absent", &tout);
    sans_rien_transmettre(&sortie, "--second ");
}

#[test]
fn nom_absent_rien_n_est_transmis() {
    let dossier = tempfile::tempdir().unwrap();
    std::fs::write(dossier.path().join("photo.jpg"), b"x").unwrap();
    let mut tout = arguments(&["--place", PLACE, "--dossier"]);
    tout.push(dossier.path().as_os_str().to_owned());
    tout.extend(arguments(&["--choisir", "absente.jpg", "--apercu", "oui"]));
    let sortie = essayer("nom-absent", &tout);
    sans_rien_transmettre(&sortie, "--choisir absente.jpg : absent de ");
}

/// Ce que la porte demande, à une vraie fenêtre qui ne s'active pas. Dit les temps.
#[test]
#[ignore = "montre deux fenêtres d'essai, à lancer à la main"]
fn essai_des_demandes_de_windows() {
    const DELAI: Duration = Duration::from_secs(5);
    let nom = format!("essai-fenetre-porte-{}", std::process::id());
    let (donnees, dossier) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut enfant = Command::new(env!("CARGO_BIN_EXE_recif"))
        .args(["--essai-fenetre", "--place", "-1800,100,900,600"])
        .args(["--instance", &nom, "--dossier"])
        .arg(dossier.path())
        .env("APPDATA", donnees.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let demander = |quoi: Quoi| {
        let signal = Signal::nouveau().unwrap();
        let demande = DepuisWindows::nouvelle(quoi, signal.nom(), DELAI);
        let debut = Instant::now();
        let reponse = instance::demander(&nom, &Demande::DepuisWindows(demande), DELAI).unwrap();
        (reponse, signal, debut)
    };
    let ici = || Quoi::Dossier(unites_du_chemin(dossier.path()));
    let debut = Instant::now();
    // Pas encore née : la porte redemande.
    let mut premiere = demander(ici());
    while premiere.0 == Reponse::Absente && debut.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
        premiere = demander(ici());
    }
    let mut dits = Vec::new();
    for (quoi, (reponse, signal, debut)) in [
        ("première", premiere),
        ("onglet", demander(ici())),
        ("corbeille", demander(Quoi::Corbeille)),
        ("onglet encore", demander(ici())),
    ] {
        let montree = signal.attendre(DELAI);
        dits.push(format!(
            "{quoi} : {reponse:?}, montrée {montree}, {:?}",
            debut.elapsed()
        ));
    }
    let _ = instance::demander(&nom, &Demande::Quitter, DELAI);
    let debut = Instant::now();
    while enfant.try_wait().unwrap().is_none() {
        if debut.elapsed() > Duration::from_secs(10) {
            enfant.kill().unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("{}", dits.join("\n"));
    assert!(
        dits.iter()
            .all(|dit| dit.contains("Acceptee, montrée true"))
    );
    let journaux = std::fs::read_dir(donnees.path().join("Recif")).unwrap();
    for journal in journaux.map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap_or_default())
    {
        let ici = dossier.path().file_name().unwrap().to_str().unwrap();
        for ligne in journal.lines().filter(|ligne| ligne.contains("Windows")) {
            assert!(!ligne.contains(ici), "{ligne}");
        }
    }
}
