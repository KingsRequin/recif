use std::fs::OpenOptions;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::process::{Child, ChildStdout, Command, Stdio};

use super::*;

/// Une copie du programme des essais qui tourne, à cette place, jusqu'à ce qu'on la lâche.
pub(crate) struct QuiTourne(Child, ChildStdout);

impl QuiTourne {
    pub(crate) fn a(place: &Path) -> Self {
        fs::copy(env::current_exe().unwrap(), place).unwrap();
        let dormeur = "fichiers::tests::dort_tant_qu_on_le_tient";
        let mut enfant = Command::new(place)
            .args([dormeur, "--exact", "--ignored", "--nocapture"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // Ses premiers mots : il tourne, et Windows a fini de le charger.
        let mut dits = enfant.stdout.take().unwrap();
        dits.read_exact(&mut [0; 16]).unwrap();
        Self(enfant, dits)
    }
}

impl Drop for QuiTourne {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = io::copy(&mut self.1, &mut io::sink());
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "lancé par les autres essais, pour qu'un programme tourne"]
fn dort_tant_qu_on_le_tient() {
    let _ = io::copy(&mut io::stdin(), &mut io::sink());
}

fn triees(dossier: &Path) -> Vec<String> {
    let mut noms = noms(dossier);
    noms.sort();
    noms
}

/// Tenue comme par un antivirus : ni écrite, ni renommée, ni supprimée.
fn tenir(fichier: &Path) -> File {
    let mut ouvrir = OpenOptions::new();
    ouvrir.read(true).share_mode(1).open(fichier).unwrap()
}

#[test]
fn une_pose_en_echec_laisse_l_ancien_entier() {
    let racine = tempfile::tempdir().unwrap();
    let dossier = racine.path().join("à moi [1]");
    let cible = dossier.join("r.exe");
    // Le dossier se crée.
    poser(b"ancienne", &cible).unwrap();
    let tenue = tenir(&cible);
    assert!(poser(b"neuve", &cible).is_err());
    assert_eq!(fs::read(&cible).unwrap(), b"ancienne");
    assert_eq!(triees(&dossier), ["r.exe"]);
    drop(tenue);

    // Cible disparue : l'ancien mis de côté est tout ce qui reste, tant que la neuve n'a pas pris sa place.
    let ancien = dossier.join("r.exe.old");
    fs::rename(&cible, &ancien).unwrap();
    let neuf = dossier.join("r.exe.neuf");
    fs::create_dir(&neuf).unwrap();
    assert!(poser(b"neuve", &cible).is_err());
    assert_eq!(fs::read(&ancien).unwrap(), b"ancienne");
    fs::remove_dir(&neuf).unwrap();

    // Une copie coupée d'avant ne gêne pas.
    fs::write(&neuf, "neu").unwrap();
    poser(b"neuve", &cible).unwrap();
    assert_eq!(fs::read(&cible).unwrap(), b"neuve");
    assert_eq!(triees(&dossier), ["r.exe"]);
}

#[test]
fn un_programme_qui_tourne_se_remplace_et_l_ancien_part_ensuite() {
    let racine = tempfile::tempdir().unwrap();
    let cible = racine.path().join("porte.exe");
    let tourne = QuiTourne::a(&cible);
    poser(b"neuve", &cible).unwrap();
    assert_eq!(fs::read(&cible).unwrap(), b"neuve");
    assert_eq!(triees(racine.path()), ["porte.exe", "porte.exe.old"]);
    // Encore tenu à la fois suivante : un second à côté.
    fs::remove_file(&cible).unwrap();
    let autre = QuiTourne::a(&cible);
    poser(b"encore neuve", &cible).unwrap();
    assert_eq!(triees(racine.path()).len(), 3);
    drop((tourne, autre));
    // Rien de neuf à poser : le ménage se fait quand même.
    poser(b"encore neuve", &cible).unwrap();
    assert_eq!(triees(racine.path()), ["porte.exe"]);
}

#[test]
fn ce_qui_tourne_s_ecarte_sans_se_supprimer() {
    let racine = tempfile::tempdir().unwrap();
    let cible = racine.path().join("a-ecarter.exe");
    let tourne = QuiTourne::a(&cible);
    assert!(retirer(&cible, false).is_err());
    retirer(&cible, true).unwrap();
    assert!(triees(racine.path()).is_empty());
    drop(tourne);
    let mut ecartes = noms(&env::temp_dir()).into_iter();
    let debut = format!("{}-", process::id());
    let ecarte = ecartes.find(|nom| nom.starts_with(&debut) && nom.ends_with("a-ecarter.exe"));
    fs::remove_file(env::temp_dir().join(ecarte.unwrap())).unwrap();
}

#[test]
#[should_panic(expected = "garde-fou des fichiers")]
fn un_essai_n_ecrit_pas_ailleurs() {
    let _ = poser(b"rien", Path::new(r"C:\n'existe pas\porte.exe"));
}
