use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use recif_core::stockage::lire_json;

use super::*;

#[test]
fn la_derniere_valeur_est_ecrite_avant_la_fin() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("Recif").join("valeur.json");
    let ecrivain = Ecrivain::demarrer("l'essai", chemin.clone(), 0, || {});
    for x in 0..20 {
        ecrivain.ecrire(&x);
    }
    drop(ecrivain);
    assert_eq!(lire_json::<i32>(&chemin).valeurs, 19);
    assert!(
        !dossier
            .path()
            .join("Recif")
            .join("valeur.json.tmp")
            .exists()
    );
}

#[test]
fn vider_attend_que_la_derniere_valeur_soit_ecrite() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("Recif").join("valeur.json");
    let ecrivain = Ecrivain::demarrer("l'essai", chemin.clone(), 0, || {});
    for x in 0..20 {
        ecrivain.ecrire(&x);
    }
    // Fin de session : écrit avant de rendre la main, l'écrivain toujours vivant.
    assert!(ecrivain.vider(Duration::from_secs(5)));
    assert_eq!(lire_json::<i32>(&chemin).valeurs, 19);
    drop(ecrivain);
}

/// `chemin` ouvert par un autre programme (antivirus, sauvegarde) qui ne partage rien.
fn tenir(chemin: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).share_mode(0).open(chemin).unwrap()
}

/// Un écrivain vers `chemin`, et le résultat de chacun de ses essais ; un essai manqué attend le
/// feu vert, tant que l'essai le tient.
fn ecrivain_suivi(chemin: &Path) -> (Ecrivain<i32>, Receiver<bool>, Sender<()>) {
    let (envoi, essais) = mpsc::channel();
    let (feu, attente) = mpsc::channel();
    let chemin = chemin.to_owned();
    let ecrire = move |valeur: &i32| {
        let resultat = ecrire_json(&chemin, valeur);
        let _ = envoi.send(resultat.is_ok());
        if resultat.is_err() {
            let _ = attente.recv();
        }
        resultat
    };
    let ecrivain = Ecrivain::avec("l'essai", 0, ecrire, || {});
    (ecrivain, essais, feu)
}

#[test]
fn un_fichier_libere_s_ecrit_sans_rien_redemander() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("valeur.json");
    std::fs::write(&chemin, "").unwrap();
    let (ecrivain, essais, feu) = ecrivain_suivi(&chemin);
    let tenu = tenir(&chemin);
    ecrivain.ecrire(&1);
    assert_eq!(essais.recv(), Ok(false));
    drop(tenu);
    drop(feu);
    // Lâché aussitôt, il finit aussi ses essais.
    drop(ecrivain);
    assert_eq!(essais.iter().last(), Some(true));
    assert_eq!(lire_json::<i32>(&chemin).valeurs, 1);
}

/// Tenu trop longtemps, le fichier se dit une fois, pas à chaque changement ; écrit entre-temps, de nouveau.
#[test]
fn un_fichier_qui_ne_s_ecrit_pas_se_dit_une_fois_par_panne() {
    let en_panne = Arc::new(AtomicBool::new(true));
    let (envoi, dits) = mpsc::channel();
    let panne = Arc::clone(&en_panne);
    let ecrire = move |_: &i32| match panne.load(Ordering::SeqCst) {
        true => Err(io::Error::other("tenu")),
        false => Ok(()),
    };
    let ecrivain = Ecrivain::avec("l'essai", 0, ecrire, move || {
        let _ = envoi.send(());
    });
    let envoyer = |valeur, ecrite| {
        ecrivain.ecrire(&valeur);
        assert_eq!(ecrivain.vider(Duration::from_secs(60)), ecrite);
    };
    envoyer(1, false);
    envoyer(2, false);
    assert_eq!(dits.try_iter().count(), 1);
    en_panne.store(false, Ordering::SeqCst);
    envoyer(3, true);
    assert_eq!(dits.try_iter().count(), 0);
    en_panne.store(true, Ordering::SeqCst);
    envoyer(4, false);
    assert_eq!(dits.try_iter().count(), 1);
}

#[test]
fn les_essais_ont_une_fin_et_rien_ne_s_ecrit_deux_fois() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("valeur.json");
    std::fs::write(&chemin, "").unwrap();
    let (ecrivain, essais, _) = ecrivain_suivi(&chemin);
    let tenu = tenir(&chemin);
    ecrivain.ecrire(&1);
    ecrivain.vider(Duration::from_secs(60));
    let faits: Vec<bool> = essais.try_iter().collect();
    assert!(faits.len() >= ESSAIS && !faits.contains(&true), "{faits:?}");
    // Au repos, plus rien ne bat.
    assert!(essais.recv_timeout(ENTRE_DEUX_ESSAIS * 3).is_err());
    // Redevenue celle du fichier, la valeur n'a plus à s'écrire.
    ecrivain.ecrire(&0);
    assert!(ecrivain.vider(Duration::from_secs(60)));
    assert_eq!(essais.try_iter().count(), 0);
    drop(tenu);
    for _ in 0..2 {
        ecrivain.ecrire(&2);
        assert!(ecrivain.vider(Duration::from_secs(60)));
    }
    assert_eq!(essais.try_iter().collect::<Vec<_>>(), [true]);
}
