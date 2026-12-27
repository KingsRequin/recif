//! Les poignées de la surveillance après des ruptures de son verrou (R242). Seul essai de son
//! fichier, donc seul dans son processus : le compte des poignées ne bouge que par lui.

use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use recif_sys::surveillance::{Changement, surveiller};
use tempfile::TempDir;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

/// Le garde-fou des attentes d'un lot : contre un blocage, ce n'est pas une mesure.
const GARDE_FOU: Duration = Duration::from_secs(30);

fn poignees_du_processus() -> u32 {
    let mut nombre = 0;
    // SAFETY: pseudo-poignée du processus courant ; sortie valide pendant l'appel.
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut nombre) }.unwrap();
    nombre
}

/// Renomme le parent, puis attend que la surveillance ait repris au nouveau chemin : le lot
/// qui le dit part une fois la poignée rouverte. Le renommage part d'un autre fil : une
/// régression qui le ferait attendre sans fin fait échouer l'essai au garde-fou, et le dossier
/// d'essai reste alors sur le disque, car sa suppression attendrait de même.
fn renommer_et_attendre(
    tmp: &mut TempDir,
    de: &Path,
    vers: &Path,
    reception: &Receiver<Vec<Changement>>,
) {
    let (envoi, fini) = mpsc::channel();
    let (de, vers) = (de.to_path_buf(), vers.to_path_buf());
    let fil = thread::spawn(move || {
        let _ = envoi.send(fs::rename(&de, &vers));
    });
    match fini.recv_timeout(GARDE_FOU) {
        Ok(renommage) => renommage.expect("le parent du dossier surveillé se renomme"),
        Err(_) => {
            tmp.disable_cleanup(true);
            panic!("le renommage n'est jamais revenu");
        }
    }
    // Fini avant le compte des poignées.
    fil.join().unwrap();
    loop {
        let lot = reception.recv_timeout(GARDE_FOU).expect("un lot");
        if matches!(lot.first(), Some(Changement::Deplace(_))) {
            return;
        }
        assert_eq!(lot, vec![Changement::ARelire]);
    }
}

#[test]
fn une_rupture_du_verrou_ne_laisse_aucune_poignee() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir_all(a.join("b")).unwrap();
    let (envoi, reception) = mpsc::channel();
    let surveillant = surveiller(
        &a.join("b"),
        false,
        Box::new(move |lot| {
            let _ = envoi.send(lot);
        }),
    )
    .expect("surveiller");
    // Un premier aller et retour : ce que Windows ouvre une fois pour toutes.
    renommer_et_attendre(&mut tmp, &a, &z, &reception);
    renommer_et_attendre(&mut tmp, &z, &a, &reception);
    let avant = poignees_du_processus();
    for _ in 0..5 {
        renommer_et_attendre(&mut tmp, &a, &z, &reception);
        renommer_et_attendre(&mut tmp, &z, &a, &reception);
    }
    assert_eq!(poignees_du_processus(), avant, "dix ruptures");
    drop(surveillant);
}
