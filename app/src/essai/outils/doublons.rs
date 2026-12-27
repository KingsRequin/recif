//! La recherche des doublons : des tailles toutes différentes, que rien ne fait lire, puis de petits fichiers par paires.

use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use recif_core::apercu::Jeton;

use super::{Atelier, Rendu, chronometrer, passes, remplir};
use crate::ouvriers::doublons::{DemandeDeDoublons, DesDoublons, chercher};

pub fn mesurer(atelier: &Atelier) -> Rendu {
    let nombre = atelier.nombre * 10;
    let tailles = atelier.dossier("tailles")?;
    remplir(&tailles, nombre, true, |_| Vec::new())?;
    for rang in 0..nombre {
        let fichier = tailles.join(format!(r"{}\element-{rang:06}.txt", rang / 100));
        // Sans rien écrire : seule la taille compte.
        File::options()
            .write(true)
            .open(fichier)?
            .set_len(rang as u64 + 1)?;
    }
    let durees = passes(|_| trouver(&tailles, 0))?;
    atelier.dire(format_args!("{nombre} fichiers, tailles seules : {durees}"));

    let paires = atelier.dossier("paires")?;
    let nombre = atelier.nombre / 2 * 2;
    remplir(&paires, nombre, true, |rang| {
        let mut contenu = vec![0; 4096];
        contenu[..8].copy_from_slice(&(rang / 2).to_le_bytes());
        contenu
    })?;
    let durees = passes(|_| trouver(&paires, nombre / 2))?;
    atelier.dire(format_args!(
        "{nombre} fichiers de 4 Kio de même taille, tous lus : {durees}"
    ));

    let duree = arreter(&paires)?;
    atelier.dire(format_args!(
        "arrêt pendant les lectures : {}",
        super::texte_ms(duree)
    ));
    Ok(())
}

/// Cherche, et vérifie le nombre de groupes trouvés.
fn trouver(dossier: &Path, groupes: usize) -> Rendu<Duration> {
    let (duree, trouves) = chronometrer(|| {
        let (_, entendre) = lancer(dossier);
        let mut trouves = 0;
        loop {
            match entendre.recv() {
                Ok(DesDoublons::Trouves(lot)) => trouves += lot.len(),
                Ok(DesDoublons::Fin(Ok(_))) => return Ok(trouves),
                Ok(DesDoublons::Fin(Err(_))) | Err(_) => return Err("la recherche a échoué"),
                Ok(_) => {}
            }
        }
    });
    match trouves? {
        n if n == groupes => Ok(duree),
        n => Err(format!("{n} groupes trouvés au lieu de {groupes}").into()),
    }
}

/// Du geste à la fin de l'ouvrier.
fn arreter(dossier: &Path) -> Rendu<Duration> {
    let (courante, entendre) = lancer(dossier);
    while !matches!(entendre.recv()?, DesDoublons::Lecture { faits, .. } if faits > 0) {}
    Ok(chronometrer(|| {
        courante.store(1, Ordering::Release);
        while entendre.recv().is_ok() {}
    })
    .0)
}

fn lancer(dossier: &Path) -> (Arc<AtomicU64>, mpsc::Receiver<DesDoublons>) {
    let courante = Arc::new(AtomicU64::new(0));
    let demande = DemandeDeDoublons {
        dossier: dossier.to_path_buf(),
        voir_caches: false,
        jeton: Jeton::new(Arc::clone(&courante), 0),
    };
    let (dire, entendre) = mpsc::channel();
    chercher(demande, Arc::new(move |dit| drop(dire.send(dit))));
    (courante, entendre)
}
