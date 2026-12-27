//! Les essais de la surveillance.

use super::*;
use windows::Win32::Storage::FileSystem::{
    FILE_ACTION, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED,
    FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME,
};

use std::collections::HashSet;
use std::fs;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};

mod partages;

use tempfile::TempDir;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICECUSTOMEVENT, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE,
    CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED, CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE,
    CM_NOTIFY_EVENT_DATA, CM_NOTIFY_EVENT_DATA_0, CM_NOTIFY_EVENT_DATA_0_1,
    CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE, HCMNOTIFICATION,
};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_NONE, OPEN_EXISTING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUID_IO_VOLUME_CHANGE, GUID_IO_VOLUME_DISMOUNT, GUID_IO_VOLUME_LOCK,
    GUID_IO_VOLUME_LOCK_FAILED, GUID_IO_VOLUME_UNLOCK,
};
use windows::core::{GUID, HSTRING};

use super::controle::{Compteurs, rappel_de_retrait};
use super::lecture::traduire;
use super::lot::Lot;
use super::verrou::{Verrou, non_pris_en_charge, ouvrir_verrouille};
use crate::essais::{jonction, nom_long};
use Changement::*;

/// Vrai si le dossier s'ouvre sans partage : aucune autre poignée n'est ouverte dessus.
fn ouverture_exclusive(dossier: &Path) -> bool {
    // SAFETY: chemin valide pendant l'appel ; la poignée rendue est fermée aussitôt.
    let exclusive = unsafe {
        CreateFileW(
            &HSTRING::from(dossier),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    exclusive.map(|p| drop(Poignee(p))).is_ok()
}

fn surveiller_vers_canal(dossier: &Path) -> (Surveillant, Receiver<Vec<Changement>>) {
    surveiller_vers_canal_regle(dossier, REGLAGES)
}

fn surveiller_vers_canal_regle(
    dossier: &Path,
    reglages: Reglages,
) -> (Surveillant, Receiver<Vec<Changement>>) {
    surveiller_vers_canal_avec(dossier, reglages, dans_la_corbeille)
}

fn surveiller_vers_canal_avec(
    dossier: &Path,
    reglages: Reglages,
    corbeille: fn(&Path) -> bool,
) -> (Surveillant, Receiver<Vec<Changement>>) {
    let (envoi, reception) = mpsc::channel();
    let surveillant = surveiller_avec(
        dossier,
        reglages,
        corbeille,
        Box::new(move |lot| {
            let _ = envoi.send(lot);
        }),
    )
    .expect("surveiller");
    (surveillant, reception)
}

/// Ce que Windows fait d'une annonce sur le volume : il appelle le rappel inscrit, avec le
/// contrôle du surveillant pour contexte.
fn annoncer(surveillant: &Surveillant, action: CM_NOTIFY_ACTION) {
    rappeler(surveillant, action, None);
}

/// Une annonce particulière du système de fichiers (verrou, démontage), avec son
/// identifiant dans les données, comme Windows la remet.
fn annoncer_evenement(surveillant: &Surveillant, evenement: GUID) {
    let donnees = CM_NOTIFY_EVENT_DATA {
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
        u: CM_NOTIFY_EVENT_DATA_0 {
            DeviceHandle: CM_NOTIFY_EVENT_DATA_0_1 {
                EventGuid: evenement,
                NameOffset: -1,
                ..Default::default()
            },
        },
        ..Default::default()
    };
    rappeler(
        surveillant,
        CM_NOTIFY_ACTION_DEVICECUSTOMEVENT,
        Some(&donnees),
    );
}

fn rappeler(
    surveillant: &Surveillant,
    action: CM_NOTIFY_ACTION,
    donnees: Option<&CM_NOTIFY_EVENT_DATA>,
) {
    let contexte = Arc::as_ptr(&surveillant.controle).cast();
    let (pointeur, taille) = donnees.map_or((std::ptr::null(), 0), |d| {
        (std::ptr::from_ref(d), size_of_val(d) as u32)
    });
    // SAFETY: le contrôle vit avec le surveillant, et les données pendant l'appel.
    let rendu = unsafe {
        rappel_de_retrait(
            HCMNOTIFICATION::default(),
            contexte,
            action,
            pointeur,
            taille,
        )
    };
    assert_eq!(rendu, ERROR_SUCCESS.0);
}

#[test]
fn a_l_arret_le_lot_en_attente_est_jete() {
    let tmp = tempfile::tempdir().unwrap();
    let (envoi, reception) = mpsc::channel();
    // Une fenêtre d'une minute : un lot reçu ne peut partir avant l'arrêt.
    let surveillant = surveiller_avec(
        tmp.path(),
        Reglages {
            fenetre: Duration::from_secs(60),
            ..REGLAGES
        },
        dans_la_corbeille,
        Box::new(move |lot| {
            let _ = envoi.send(lot);
        }),
    )
    .expect("surveiller");
    fs::write(tmp.path().join("second.txt"), b"2").unwrap();
    // Attendre que le fil ait reçu le changement : son lot attend la fin de la fenêtre.
    let limite = Instant::now() + Duration::from_secs(5);
    while surveillant
        .controle
        .compteurs
        .lectures_finies
        .load(std::sync::atomic::Ordering::SeqCst)
        == 0
    {
        assert!(Instant::now() < limite, "la lecture n'est jamais revenue");
        thread::sleep(Duration::from_millis(5));
    }
    let debut = Instant::now();
    drop(surveillant);
    assert!(
        debut.elapsed() < Duration::from_secs(5),
        "l'arrêt a attendu la fin de la fenêtre"
    );
    // Le rappel est libéré avec le fil, sans avoir reçu le lot : le canal se ferme vide.
    assert_eq!(
        reception.recv_timeout(Duration::from_secs(1)),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
fn demande_de_retrait_lache_la_poignee_et_son_echec_la_reprend() {
    let mut tmp = tempfile::tempdir().unwrap();
    let racine = tmp.path().to_path_buf();
    let (surveillant, reception) = surveiller_vers_canal(tmp.path());
    assert!(
        surveillant.inscription.is_some(),
        "un volume local s'inscrit à la demande de retrait"
    );
    assert!(
        !exclusive_ailleurs(&mut tmp, &racine),
        "la surveillance tient le dossier"
    );

    // Le rappel ne rend la main qu'une fois la poignée fermée.
    annoncer(&surveillant, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE);
    assert!(
        exclusive_ailleurs(&mut tmp, &racine),
        "poignée lâchée pour le retrait"
    );

    annoncer(&surveillant, CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED);
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(lot, vec![ARelire], "des changements ont pu manquer");
    fs::write(tmp.path().join("après.txt"), b"x").unwrap();
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(lot.contains(&Ajoute(s("après.txt"))), "{lot:?}");
    assert!(!exclusive_ailleurs(&mut tmp, &racine), "poignée rouverte");
    drop(surveillant);
    assert!(exclusive_ailleurs(&mut tmp, &racine));
}

#[test]
fn volume_parti_donne_a_relire_puis_la_surveillance_s_arrete() {
    let mut tmp = tempfile::tempdir().unwrap();
    let racine = tmp.path().to_path_buf();
    let (surveillant, reception) = surveiller_vers_canal(tmp.path());
    annoncer(&surveillant, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE);
    annoncer(&surveillant, CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE);
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(lot, vec![ARelire]);
    // Le fil s'arrête de lui-même : il libère le rappel, ce qui ferme le canal.
    assert_eq!(
        reception.recv_timeout(Duration::from_secs(2)),
        Err(RecvTimeoutError::Disconnected)
    );
    assert!(exclusive_ailleurs(&mut tmp, &racine));
    // Une annonce tardive, fil arrêté, ne bloque pas.
    let debut = Instant::now();
    annoncer(&surveillant, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE);
    assert!(debut.elapsed() < Duration::from_millis(100));
    drop(surveillant);
}

#[test]
fn verrou_du_volume_lache_la_poignee_et_sa_fin_la_reprend() {
    let mut tmp = tempfile::tempdir().unwrap();
    let racine = tmp.path().to_path_buf();
    let (surveillant, reception) = surveiller_vers_canal(tmp.path());
    // Une autre annonce du système de fichiers ne change rien.
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_CHANGE);
    assert!(
        !exclusive_ailleurs(&mut tmp, &racine),
        "{GUID_IO_VOLUME_CHANGE:?}"
    );

    // Le verrou refusé (un autre processus tenait le volume) : la poignée revient.
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_LOCK);
    assert!(
        exclusive_ailleurs(&mut tmp, &racine),
        "poignée lâchée pour le verrou"
    );
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_LOCK_FAILED);
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(lot, vec![ARelire]);
    assert!(!exclusive_ailleurs(&mut tmp, &racine), "poignée rouverte");

    // Le verrou obtenu puis rendu (une vérification du disque) : la poignée revient aussi.
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_LOCK);
    assert!(
        exclusive_ailleurs(&mut tmp, &racine),
        "poignée lâchée pour le verrou"
    );
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_UNLOCK);
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(lot, vec![ARelire]);
    fs::write(tmp.path().join("après.txt"), b"x").unwrap();
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(lot.contains(&Ajoute(s("après.txt"))), "{lot:?}");
}

#[test]
fn volume_demonte_puis_remonte_la_poignee_revient() {
    let mut tmp = tempfile::tempdir().unwrap();
    let racine = tmp.path().to_path_buf();
    let (surveillant, reception) = surveiller_vers_canal(tmp.path());
    // Un démontage forcé, sans verrou : aucune annonce ne dira que le volume est remonté.
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_DISMOUNT);
    assert!(
        exclusive_ailleurs(&mut tmp, &racine),
        "poignée lâchée au démontage"
    );
    // Le premier essai (250 ms) rouvre le dossier, toujours là.
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(lot, vec![ARelire], "des changements ont pu manquer");
    assert!(!exclusive_ailleurs(&mut tmp, &racine), "poignée rouverte");
    fs::write(tmp.path().join("après.txt"), b"x").unwrap();
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(lot.contains(&Ajoute(s("après.txt"))), "{lot:?}");
}

#[test]
fn verrou_puis_demontage_attend_le_deverrouillage() {
    // Une vérification du disque : verrou, démontage, travail, déverrouillage.
    let mut tmp = tempfile::tempdir().unwrap();
    let racine = tmp.path().to_path_buf();
    let (surveillant, reception) = surveiller_vers_canal(tmp.path());
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_LOCK);
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_DISMOUNT);
    // Pas d'essai de réouverture pendant le verrou (le premier partirait à 250 ms), et
    // rien à relire : la relecture échouerait sur le volume verrouillé.
    assert_eq!(
        reception.recv_timeout(Duration::from_millis(900)),
        Err(RecvTimeoutError::Timeout)
    );
    assert!(
        exclusive_ailleurs(&mut tmp, &racine),
        "poignée toujours lâchée"
    );
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_UNLOCK);
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(lot, vec![ARelire]);
    assert!(!exclusive_ailleurs(&mut tmp, &racine), "poignée rouverte");
    fs::write(tmp.path().join("après.txt"), b"x").unwrap();
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(lot.contains(&Ajoute(s("après.txt"))), "{lot:?}");
}

#[test]
fn volume_demonte_qui_ne_revient_pas_donne_a_relire_puis_s_arrete() {
    const COURTES: [Duration; 3] = [
        Duration::from_millis(20),
        Duration::from_millis(20),
        Duration::from_millis(20),
    ];
    let mut tmp = tempfile::tempdir().unwrap();
    let dossier = tmp.path().join("support");
    fs::create_dir(&dossier).unwrap();
    let reglages = Reglages {
        reprises: &COURTES,
        ..REGLAGES
    };
    let (surveillant, reception) = surveiller_vers_canal_regle(&dossier, reglages);
    annoncer_evenement(&surveillant, GUID_IO_VOLUME_DISMOUNT);
    // Le support est parti : chaque essai échoue, le dernier fait tout relire.
    let parti = dossier.clone();
    ailleurs(&mut tmp, move || fs::remove_dir(&parti)).unwrap();
    let lot = reception.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(lot, vec![ARelire]);
    assert_eq!(
        reception.recv_timeout(Duration::from_secs(2)),
        Err(RecvTimeoutError::Disconnected),
        "la surveillance s'arrête"
    );
    drop(surveillant);
}

/// Le garde-fou des attentes d'un lot : contre un blocage, ce n'est pas une mesure.
const GARDE_FOU: Duration = Duration::from_secs(30);

fn lot_suivant(reception: &Receiver<Vec<Changement>>) -> Vec<Changement> {
    reception
        .recv_timeout(GARDE_FOU)
        .expect("un lot de la surveillance")
}

fn sans_deplacement(lot: &[Changement]) -> bool {
    !lot.iter().any(|c| matches!(c, Deplace(_)))
}

/// Lance `operation` sur un autre fil ; son résultat arrivera par le canal rendu.
fn lancer_ailleurs<T: Send + 'static>(
    operation: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (envoi, reception) = mpsc::channel();
    thread::spawn(move || {
        let _ = envoi.send(operation());
    });
    reception
}

/// Le résultat d'une opération lancée ailleurs. Une régression qui la ferait attendre sans
/// fin fait échouer l'essai au garde-fou au lieu de le bloquer, et le dossier d'essai reste
/// alors sur le disque : sa suppression attendrait de même.
fn attendre_ailleurs<T>(tmp: &mut TempDir, reception: &Receiver<T>) -> T {
    match reception.recv_timeout(GARDE_FOU) {
        Ok(resultat) => resultat,
        Err(_) => {
            tmp.disable_cleanup(true);
            panic!("l'opération n'est jamais revenue");
        }
    }
}

/// `operation`, sur un autre fil ; son résultat (voir [`attendre_ailleurs`]). Toute opération
/// qu'un verrou de la surveillance peut faire attendre (un renommage du dossier ou d'un
/// parent, une ouverture sans partage, une suppression) passe par là.
fn ailleurs<T: Send + 'static>(
    tmp: &mut TempDir,
    operation: impl FnOnce() -> T + Send + 'static,
) -> T {
    attendre_ailleurs(tmp, &lancer_ailleurs(operation))
}

/// Renomme `de` en `vers` depuis un autre fil, comme un autre programme : le renommage peut
/// attendre que la surveillance lâche sa poignée, sur ce fil-là.
fn renommer_ailleurs(tmp: &mut TempDir, de: &Path, vers: &Path) -> io::Result<()> {
    let (de, vers) = (de.to_path_buf(), vers.to_path_buf());
    ailleurs(tmp, move || fs::rename(&de, &vers))
}

/// [`ouverture_exclusive`], depuis un autre fil.
fn exclusive_ailleurs(tmp: &mut TempDir, dossier: &Path) -> bool {
    let dossier = dossier.to_path_buf();
    ailleurs(tmp, move || ouverture_exclusive(&dossier))
}

/// Un code de contrôle du système de fichiers que Windows ne connaît pas (`CTL_CODE` de
/// `FILE_DEVICE_FILE_SYSTEM`, fonction 0xFFF) : il refuse la demande comme un volume qui ne prend
/// pas le verrou en charge.
const DEMANDE_INCONNUE: u32 = 0x0009_3FFC;

/// Les réglages d'un volume qui refuse le verrou (un partage réseau, peut-être FAT ou exFAT).
const SANS_VERROU: Reglages = Reglages {
    demande_au_depart: DEMANDE_INCONNUE,
    demande_du_verrou: DEMANDE_INCONNUE,
    ..REGLAGES
};

#[test]
fn un_verrou_refuse_ferme_la_poignee_et_dit_un_volume_sans_verrou() {
    let mut tmp = tempfile::tempdir().unwrap();
    let chemin = vers_wide(&chemin_etendu(tmp.path()));
    let Err(refus) = ouvrir_verrouille(&chemin, DEMANDE_INCONNUE) else {
        panic!("Windows a accordé une demande inconnue");
    };
    assert!(non_pris_en_charge(&refus), "{refus:?}");
    // Restée ouverte sans verrou accordé, la poignée ouverte pour le verrou ferait attendre
    // sans fin l'ouverture sans partage, au lieu de la faire échouer.
    let dossier = tmp.path().to_path_buf();
    assert!(
        exclusive_ailleurs(&mut tmp, &dossier),
        "une poignée est restée ouverte"
    );
}

#[test]
fn seuls_les_refus_de_la_demande_disent_un_volume_sans_verrou() {
    let refus = |code: u32| io::Error::from_raw_os_error(code as i32);
    // ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, ERROR_INVALID_PARAMETER.
    for code in [1, 50, 87] {
        assert!(non_pris_en_charge(&refus(code)), "{code}");
    }
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_OPLOCK_NOT_GRANTED,
    // ERROR_CANNOT_GRANT_REQUESTED_OPLOCK, ERROR_CANNOT_BREAK_OPLOCK.
    for code in [5, 32, 300, 801, 802] {
        assert!(!non_pris_en_charge(&refus(code)), "{code}");
    }
    assert!(!non_pris_en_charge(&io::Error::other("rendu aussitôt")));
}

/// Attend le lot qui dit le nouveau chemin du dossier : le premier qui n'est pas un `ARelire`
/// seul est `Deplace(chemin)`, suivi au plus d'un `ARelire`. Les `ARelire` seuls d'avant sont
/// passés : après une rupture du verrou, la poignée a pu se rouvrir avant la fin du renommage
/// (R244), et le lot n'attend le nouveau chemin (R252) que jusqu'au bout de la retenue, et d'une
/// fenêtre après chaque réouverture que rien ne rompt encore ; un essai chargé peut les dépasser.
/// L'appli lit un tel lot sans lâcher la surveillance (R257). Le premier lot ne se vérifie
/// strictement que là où rien d'autre que le nouveau chemin ne le fait partir
/// ([`deplacement_apres_les_tours`]).
fn deplacement_vers(reception: &Receiver<Vec<Changement>>, chemin: &Path) {
    let lot = loop {
        let lot = lot_suivant(reception);
        if lot != [ARelire] {
            break lot;
        }
    };
    let attendu = Deplace(chemin.to_path_buf());
    assert!(
        matches!(lot.as_slice(), [d] | [d, ARelire] if *d == attendu),
        "{lot:?}, attendu {attendu:?}"
    );
}

/// Attend la fin de la surveillance d'un dossier supprimé pour Récif : des `ARelire` seuls,
/// puis le rappel libéré.
fn arret_apres_relecture(reception: &Receiver<Vec<Changement>>) {
    assert_eq!(lot_suivant(reception), vec![ARelire]);
    loop {
        match reception.recv_timeout(GARDE_FOU) {
            Ok(lot) => assert_eq!(lot, vec![ARelire]),
            Err(fin) => {
                assert_eq!(
                    fin,
                    RecvTimeoutError::Disconnected,
                    "la surveillance s'arrête"
                );
                return;
            }
        }
    }
}

#[test]
fn un_parent_du_dossier_surveille_se_renomme() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir_all(a.join("b").join("c")).unwrap();
    let (surveillant, reception) = surveiller_vers_canal(&a.join("b").join("c"));
    assert_eq!(surveillant.parents_retenus(), None);
    renommer_ailleurs(&mut tmp, &a, &z).expect("le parent du dossier surveillé se renomme");
    deplacement_vers(&reception, &nom_long(&z).join("b").join("c"));
    // La surveillance a repris au nouveau chemin.
    fs::write(z.join("b").join("c").join("f.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(lot.contains(&Ajoute(s("f.txt"))), "{lot:?}");
    assert!(sans_deplacement(&lot), "{lot:?}");
    // Avec son verrou : le parent se renomme encore.
    renommer_ailleurs(&mut tmp, &z, &a).expect("le parent se renomme une seconde fois");
    deplacement_vers(&reception, &nom_long(&a).join("b").join("c"));
}

#[test]
fn un_parent_du_dossier_surveille_se_deplace() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, autre) = (tmp.path().join("a"), tmp.path().join("autre"));
    fs::create_dir_all(a.join("b")).unwrap();
    fs::create_dir(&autre).unwrap();
    let (_surveillant, reception) = surveiller_vers_canal(&a.join("b"));
    renommer_ailleurs(&mut tmp, &a, &autre.join("a"))
        .expect("le parent du dossier surveillé se déplace");
    deplacement_vers(&reception, &nom_long(&autre).join("a").join("b"));
    fs::write(autre.join("a").join("b").join("f.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(lot.contains(&Ajoute(s("f.txt"))), "{lot:?}");
}

#[test]
fn un_parent_mis_a_la_corbeille_n_y_est_pas_suivi() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, corbeille) = (tmp.path().join("a"), tmp.path().join("$Recycle.Bin"));
    fs::create_dir_all(a.join("b")).unwrap();
    fs::create_dir(&corbeille).unwrap();
    let (_surveillant, reception) =
        surveiller_vers_canal_avec(&a.join("b"), REGLAGES, corbeille_d_essai);
    let jete = corbeille.join("$R0A1B2C");
    renommer_ailleurs(&mut tmp, &a, &jete).expect("le parent va à la corbeille");
    // Comme un dossier supprimé : tout relire, et la poignée est rendue.
    arret_apres_relecture(&reception);
    assert!(exclusive_ailleurs(&mut tmp, &jete.join("b")));
}

#[test]
fn un_parent_supprime_emporte_le_dossier() {
    let mut tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    fs::create_dir_all(a.join("b").join("c")).unwrap();
    let (_surveillant, reception) = surveiller_vers_canal(&a.join("b"));
    let supprime = a.clone();
    ailleurs(&mut tmp, move || fs::remove_dir_all(&supprime)).expect("le parent se supprime");
    arret_apres_relecture(&reception);
    assert!(!a.exists());
}

#[test]
fn plusieurs_surveillances_sous_un_parent_le_suivent_toutes() {
    // Deux dossiers frères, et l'un montré deux fois (deux fenêtres).
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir_all(a.join("b")).unwrap();
    fs::create_dir(a.join("c")).unwrap();
    let (_b, reception_b) = surveiller_vers_canal(&a.join("b"));
    let (_encore_b, reception_encore_b) = surveiller_vers_canal(&a.join("b"));
    let (_c, reception_c) = surveiller_vers_canal(&a.join("c"));
    renommer_ailleurs(&mut tmp, &a, &z).expect("le parent se renomme");
    deplacement_vers(&reception_b, &nom_long(&z).join("b"));
    deplacement_vers(&reception_encore_b, &nom_long(&z).join("b"));
    deplacement_vers(&reception_c, &nom_long(&z).join("c"));
}

/// Un compteur du fil de `surveillant`.
fn compte(surveillant: &Surveillant, compteur: fn(&Compteurs) -> &AtomicUsize) -> usize {
    compteur(&surveillant.controle.compteurs).load(Ordering::SeqCst)
}

/// Attend qu'un compteur du fil atteigne `valeur` ; le délai n'est qu'un garde-fou.
fn attendre_le_compte(
    surveillant: &Surveillant,
    compteur: fn(&Compteurs) -> &AtomicUsize,
    valeur: usize,
) {
    let limite = Instant::now() + GARDE_FOU;
    while compte(surveillant, compteur) < valeur {
        assert!(
            Instant::now() < limite,
            "le compte n'a jamais atteint {valeur}"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

/// Attend que tous les `noms` soient ajoutés, sans que rien d'autre qu'un ajout ou une
/// modification n'arrive : un `ARelire` dirait que le dossier a été lâché et repris.
fn ajouts_seuls(reception: &Receiver<Vec<Changement>>, noms: &HashSet<OsString>) {
    let mut vus = HashSet::new();
    while !noms.is_subset(&vus) {
        for changement in lot_suivant(reception) {
            match changement {
                Ajoute(nom) => {
                    vus.insert(nom);
                }
                Modifie(_) => {}
                autre => panic!("{autre:?} : le dossier a été lâché"),
            }
        }
    }
    assert_eq!(&vus, noms);
}

#[test]
fn le_verrou_tient_quand_le_contenu_change_ou_qu_on_l_ouvre_sans_partage() {
    const OUVERTURES: usize = 20;
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    let b = a.join("b");
    fs::create_dir_all(&b).unwrap();
    let (surveillant, reception) = surveiller_vers_canal(&b);
    // Chaque fichier créé rompt le verrou ; il est repris sans lâcher le dossier.
    let fichiers: HashSet<OsString> = (0..20).map(|i| s(&format!("f{i}.txt"))).collect();
    for nom in &fichiers {
        fs::write(b.join(nom), b"x").unwrap();
    }
    ajouts_seuls(&reception, &fichiers);
    assert_eq!(compte(&surveillant, |c| &c.fermetures_sur_rupture), 0);
    // Une ouverture sans partage échoue toujours, comme sans verrou, et le verrou est
    // redemandé.
    for i in 1..=OUVERTURES {
        attendre_le_verrou(&surveillant);
        assert!(
            !exclusive_ailleurs(&mut tmp, &b),
            "la surveillance tient le dossier"
        );
        attendre_le_compte(&surveillant, |c| &c.ouvertures_en_attente, i);
    }
    // Un repère vu après les ouvertures : le fil a traité toutes leurs ruptures.
    fs::write(b.join("repère.txt"), b"x").unwrap();
    ajouts_seuls(&reception, &HashSet::from([s("repère.txt")]));
    let ruptures = compte(&surveillant, |c| &c.ouvertures_en_attente);
    let aussitot = compte(&surveillant, |c| &c.redemandes_aussitot);
    eprintln!(
        "{ruptures} ruptures pour {OUVERTURES} ouvertures sans partage, dont {aussitot} suivies \
         d'une redemande aussitôt"
    );
    assert!(ruptures >= OUVERTURES, "{ruptures} ruptures");
    // Une seule suite d'ouvertures : le verrou n'est redemandé aussitôt qu'après la première
    // rupture, puis toujours plus tard (R245).
    assert!(
        aussitot <= 1,
        "{aussitot} redemandes aussitôt sur {ruptures} ruptures"
    );
    assert_eq!(compte(&surveillant, |c| &c.fermetures_sur_rupture), 0);
    attendre_le_verrou(&surveillant);
    renommer_ailleurs(&mut tmp, &a, &z).expect("le parent se renomme encore");
    deplacement_vers(&reception, &nom_long(&z).join("b"));
}

/// Attend que le fil tienne de nouveau son verrou ; le délai n'est qu'un garde-fou.
fn attendre_le_verrou(surveillant: &Surveillant) {
    let limite = Instant::now() + GARDE_FOU;
    while !surveillant
        .controle
        .compteurs
        .verrou_tenu
        .load(Ordering::SeqCst)
    {
        assert!(Instant::now() < limite, "le verrou n'est jamais revenu");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn rouvert_pendant_qu_un_renommage_attend_une_autre_poignee() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    let b = a.join("b");
    fs::create_dir_all(&b).unwrap();
    let (surveillant, reception) = surveiller_vers_canal(&b);
    // Une autre poignée verrouillée sur le dossier, que personne n'acquitte : le renommage
    // l'attend après avoir fait lâcher celle de la surveillance.
    let (poignee, verrou) =
        ouvrir_verrouille(&vers_wide(&chemin_etendu(&b)), FSCTL_REQUEST_OPLOCK).expect("verrou");
    let renommage = {
        let (a, z) = (a.clone(), z.clone());
        lancer_ailleurs(move || fs::rename(&a, &z))
    };
    // La surveillance a rouvert sa poignée pendant que le renommage attend.
    attendre_le_compte(&surveillant, |c| &c.reouvertures, 1);
    assert_eq!(
        renommage.try_recv().err(),
        Some(TryRecvError::Empty),
        "le renommage n'a pas attendu"
    );
    drop(verrou);
    drop(poignee);
    attendre_ailleurs(&mut tmp, &renommage)
        .expect("le parent se renomme quand l'autre poignée se ferme");
    deplacement_vers(&reception, &nom_long(&z).join("b"));
}

/// Ouvre une autre poignée verrouillée sur `dossier`, que personne n'acquitte, puis lance le
/// renommage de `dossier` en `vers` : il fait lâcher la poignée de la surveillance, puis attend
/// l'autre ; tant qu'il attend, chaque réouverture de la surveillance est rompue aussitôt (un
/// tour de plus à chaque fois, R244). Rend l'autre poignée et le résultat à venir du renommage.
fn renommage_qui_attend(
    dossier: &Path,
    vers: &Path,
) -> ((Poignee, Verrou), Receiver<io::Result<()>>) {
    let autre = ouvrir_verrouille(&vers_wide(&chemin_etendu(dossier)), FSCTL_REQUEST_OPLOCK)
        .expect("verrou");
    let (de, vers) = (dossier.to_path_buf(), vers.to_path_buf());
    (autre, lancer_ailleurs(move || fs::rename(&de, &vers)))
}

/// Les réglages des essais qui vérifient le premier lot après les tours d'un renommage : une
/// retenue et une fenêtre d'une heure, pour que seul le nouveau chemin fasse partir le lot. Sous
/// les vrais réglages, un essai chargé verrait partir un `ARelire` seul, au bout de la fenêtre
/// qui suit une réouverture que rien ne rompt encore, ou de la retenue : son verdict dépendrait
/// du temps.
const SANS_ECHEANCE: Reglages = Reglages {
    retenue: Duration::from_secs(3600),
    fenetre: Duration::from_secs(3600),
    ..REGLAGES
};

/// Le premier lot après le renommage, rompu plusieurs fois par la poignée rouverte au même
/// endroit, dit le nouveau chemin, suivi de l'`ARelire` de ces réouvertures. Seulement sous
/// [`SANS_ECHEANCE`] : sinon, voir [`deplacement_vers`].
fn deplacement_apres_les_tours(reception: &Receiver<Vec<Changement>>, chemin: &Path) {
    let lot = lot_suivant(reception);
    let attendu = Deplace(chemin.to_path_buf());
    assert!(
        matches!(lot.as_slice(), [d, ARelire] if *d == attendu),
        "{lot:?}, attendu {attendu:?}"
    );
}

#[test]
fn le_lot_attend_le_deplacement_pendant_les_tours_d_un_renommage() {
    // Les règles de la retenue et du recul s'essaient sans fil ni horloge, dans `retenue` ;
    // ici, un vrai renommage qui rompt plusieurs fois la poignée rouverte.
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir(&a).unwrap();
    // La retenue n'est pas ce qui s'essaie ici (voir `le_lot_retenu_part_au_bout_de_la_retenue`).
    let (surveillant, reception) = surveiller_vers_canal_regle(&a, SANS_ECHEANCE);
    let (autre, renommage) = renommage_qui_attend(&a, &z);
    attendre_le_compte(&surveillant, |c| &c.reouvertures, 2);
    drop(autre);
    attendre_ailleurs(&mut tmp, &renommage).expect("le dossier se renomme");
    // L'appli ne relit pas l'ancien chemin, où le dossier n'est plus.
    deplacement_apres_les_tours(&reception, &nom_long(&z));
}

#[test]
fn deux_surveillances_du_meme_dossier_le_laissent_se_renommer() {
    // Deux fenêtres ou deux onglets sur le même dossier : leurs poignées se relaient pendant
    // que le renommage attend (M6, M23), et le recul des réouvertures le laisse finir (R256).
    // Le premier lot de chacune se vérifie sous `SANS_ECHEANCE` : sinon, son verdict dépendrait
    // du temps.
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir(&a).unwrap();
    let (premier, reception_premier) = surveiller_vers_canal_regle(&a, SANS_ECHEANCE);
    let (second, reception_second) = surveiller_vers_canal_regle(&a, SANS_ECHEANCE);
    let (autre, renommage) = renommage_qui_attend(&a, &z);
    attendre_le_compte(&premier, |c| &c.reouvertures, 3);
    attendre_le_compte(&second, |c| &c.reouvertures, 3);
    drop(autre);
    attendre_ailleurs(&mut tmp, &renommage).expect("le dossier se renomme");
    deplacement_apres_les_tours(&reception_premier, &nom_long(&z));
    deplacement_apres_les_tours(&reception_second, &nom_long(&z));
}

/// Le verrou à l'ouverture, puis refusé cette fois à chaque réouverture : la poignée ne se rouvre
/// jamais. Les délais des reprises restent ceux de l'appli : le premier essai part 1 ms après la
/// rupture, parfois avant la fin du renommage, et seul un essai suivant lit alors le nouveau
/// chemin sur l'ancre. La retenue (une heure) et le dernier essai (deux minutes) tombent après
/// [`GARDE_FOU`] : seul le nouveau chemin fait partir un lot d'ici là.
const JAMAIS_ROUVERTE: Reglages = Reglages {
    demande_du_verrou: DEMANDE_INTERDITE,
    retenue: Duration::from_secs(3600),
    ..REGLAGES
};

#[test]
fn un_nouveau_chemin_part_meme_si_la_poignee_ne_s_y_rouvre_pas() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir(&a).unwrap();
    let (surveillant, reception) = surveiller_vers_canal_regle(&a, JAMAIS_ROUVERTE);
    renommer_ailleurs(&mut tmp, &a, &z).expect("le dossier se renomme");
    // L'ancre a lu le nouveau chemin : il part sans attendre la fin de la reprise ni la retenue.
    assert_eq!(lot_suivant(&reception), vec![Deplace(nom_long(&z))]);
    assert_eq!(compte(&surveillant, |c| &c.reouvertures), 0);
}

#[test]
fn un_renommage_fini_apres_une_reouverture_refusee_est_dit_a_l_essai_suivant() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir(&a).unwrap();
    let (surveillant, reception) = surveiller_vers_canal_regle(&a, JAMAIS_ROUVERTE);
    let (autre, renommage) = renommage_qui_attend(&a, &z);
    // Le premier essai vient trop tôt : l'ancre rend encore l'ancien chemin.
    attendre_le_compte(&surveillant, |c| &c.reouvertures_remises, 1);
    assert_eq!(
        renommage.try_recv().err(),
        Some(TryRecvError::Empty),
        "le renommage n'a pas attendu"
    );
    drop(autre);
    attendre_ailleurs(&mut tmp, &renommage).expect("le dossier se renomme");
    // Un essai suivant le lit, sans que la poignée se soit rouverte.
    assert_eq!(lot_suivant(&reception), vec![Deplace(nom_long(&z))]);
    assert_eq!(compte(&surveillant, |c| &c.reouvertures), 0);
}

#[test]
fn un_autre_dossier_au_meme_chemin_ne_passe_pas_pour_le_dossier_surveille() {
    let mut tmp = tempfile::tempdir().unwrap();
    let [a, z, autre_dossier, lien] = ["a", "z", "autre", "lien"].map(|nom| tmp.path().join(nom));
    fs::create_dir(&a).unwrap();
    fs::create_dir(&autre_dossier).unwrap();
    jonction(&lien, &a);
    let (surveillant, reception) = surveiller_vers_canal_regle(&lien, SANS_ECHEANCE);
    // La poignée se lâche et se rouvre sans cesse : pendant ce temps, le chemin mène ailleurs.
    let (autre, renommage) = renommage_qui_attend(&a, &z);
    attendre_le_compte(&surveillant, |c| &c.reouvertures, 1);
    fs::remove_dir(&lien).unwrap();
    jonction(&lien, &autre_dossier);
    // Le dossier surveillé est encore à son vrai chemin : c'est là qu'il se suit.
    deplacement_vers(&reception, &nom_long(&a));
    drop(autre);
    attendre_ailleurs(&mut tmp, &renommage).expect("le dossier se renomme");
    deplacement_vers(&reception, &nom_long(&z));
}

#[test]
fn le_lot_retenu_part_au_bout_de_la_retenue() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir(&a).unwrap();
    let (_surveillant, reception) = surveiller_vers_canal_regle(
        &a,
        Reglages {
            retenue: Duration::from_millis(50),
            ..REGLAGES
        },
    );
    let (autre, renommage) = renommage_qui_attend(&a, &z);
    // Le renommage attend toujours : au bout de la retenue, tout est à relire quand même.
    assert_eq!(lot_suivant(&reception), vec![ARelire]);
    assert_eq!(
        renommage.try_recv().err(),
        Some(TryRecvError::Empty),
        "le renommage n'a pas attendu"
    );
    drop(autre);
    attendre_ailleurs(&mut tmp, &renommage).expect("le dossier se renomme");
    deplacement_vers(&reception, &nom_long(&z));
}

#[test]
fn une_rupture_sans_ancre_vers_un_dossier_parti_s_arrete_aussitot() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir_all(a.join("b")).unwrap();
    let (_surveillant, reception) = surveiller_vers_canal_regle(
        &a.join("b"),
        Reglages {
            ancre: false,
            ..REGLAGES
        },
    );
    renommer_ailleurs(&mut tmp, &a, &z).expect("le parent se renomme");
    // Sans ancre, rien ne dit où est parti le dossier : tout relire et s'arrêter, sans
    // attendre les essais d'un volume démonté (deux minutes).
    arret_apres_relecture(&reception);
}

/// Un code inconnu qui exige un droit d'écriture que la poignée n'a pas : Windows le refuse
/// (`ERROR_ACCESS_DENIED`) avant même de le passer au système de fichiers, un refus qui peut
/// ne valoir que cette fois.
const DEMANDE_INTERDITE: u32 = 0x0009_BFFC;

/// Des relances qui ne viennent pas pendant l'essai : seule la vérification du chemin relance.
const UNE_HEURE: &[Duration] = &[Duration::from_secs(3600)];

#[test]
fn un_verrou_refuse_cette_fois_est_repris_sur_la_meme_poignee() {
    for (reprises, par_la_verification) in [(UNE_HEURE, true), (&REPRISES[..], false)] {
        let mut tmp = tempfile::tempdir().unwrap();
        let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
        let b = a.join("b");
        fs::create_dir_all(&b).unwrap();
        let (surveillant, reception) = surveiller_vers_canal_regle(
            &b,
            Reglages {
                reprises,
                demande_au_depart: DEMANDE_INTERDITE,
                ..REGLAGES
            },
        );
        let retenus = surveillant.parents_retenus().expect("le refus est dit");
        assert!(!retenus.volume_sans_verrou, "{retenus:?}");
        if par_la_verification {
            surveillant.verifier_chemin();
        }
        attendre_le_verrou(&surveillant);
        // Sur la même poignée : rien n'a été fermé, rouvert ni relu.
        assert_eq!(compte(&surveillant, |c| &c.fermetures_sur_rupture), 0);
        assert_eq!(compte(&surveillant, |c| &c.reouvertures), 0);
        assert!(reception.try_recv().is_err(), "un lot sans changement");
        // Avec son verrou, le parent se renomme.
        renommer_ailleurs(&mut tmp, &a, &z).expect("le parent se renomme");
        // La poignée peut se rouvrir trop tôt, avant la fin du renommage : le nouveau chemin se lit alors à
        // la reprise suivante, qui ne vient pas quand elle attend une heure.
        if !par_la_verification {
            deplacement_vers(&reception, &nom_long(&z).join("b"));
        }
    }
}

#[test]
fn un_volume_revenu_sans_verrou_garde_sa_surveillance() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    let b = a.join("b");
    fs::create_dir_all(&b).unwrap();
    // Le verrou à l'ouverture, puis refusé comme sur un volume qui ne le prend pas en charge.
    let (surveillant, reception) = surveiller_vers_canal_regle(
        &b,
        Reglages {
            demande_du_verrou: DEMANDE_INCONNUE,
            ..REGLAGES
        },
    );
    assert_eq!(surveillant.parents_retenus(), None);
    renommer_ailleurs(&mut tmp, &a, &z).expect("le parent se renomme");
    deplacement_vers(&reception, &nom_long(&z).join("b"));
    // Rouverte sans verrou plutôt que perdue : la surveillance continue au nouveau chemin.
    fs::write(z.join("b").join("f.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(lot.contains(&Ajoute(s("f.txt"))), "{lot:?}");
    assert_eq!(compte(&surveillant, |c| &c.reouvertures), 1);
}

#[test]
fn sans_verrou_la_surveillance_reste_celle_d_avant() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    let b = a.join("b");
    fs::create_dir_all(&b).unwrap();
    let (surveillant, reception) = surveiller_vers_canal_regle(&b, SANS_VERROU);
    let retenus = surveillant.parents_retenus().expect("le refus est dit");
    assert!(retenus.volume_sans_verrou, "{retenus:?}");
    assert!(!retenus.raison.is_empty(), "{retenus:?}");
    // La racine du volume, comme l'écrit Windows (`C:\`).
    let racine = retenus.racine.to_string_lossy().to_lowercase();
    assert!(
        racine.ends_with('\\')
            && nom_long(&b)
                .to_string_lossy()
                .to_lowercase()
                .starts_with(&racine),
        "{retenus:?}"
    );
    // Le parent reste retenu (R232).
    let refus = renommer_ailleurs(&mut tmp, &a, &z).expect_err("le parent est retenu");
    assert_eq!(refus.raw_os_error(), Some(5), "{refus}");
    fs::write(b.join("f.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(lot.contains(&Ajoute(s("f.txt"))), "{lot:?}");
    assert!(
        !exclusive_ailleurs(&mut tmp, &b),
        "la surveillance tient le dossier"
    );
}

#[test]
fn dossier_surveille_renomme() {
    for reglages in [REGLAGES, SANS_VERROU] {
        let mut tmp = tempfile::tempdir().unwrap();
        let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
        fs::create_dir(&a).unwrap();
        let reel = nom_long(&a);
        let (surveillant, reception) = surveiller_vers_canal_regle(&a, reglages);
        assert_eq!(surveillant.chemin_reel(), Some(reel.as_path()));
        // La poignée du dossier le partage pour la suppression : on peut le renommer.
        renommer_ailleurs(&mut tmp, &a, &z).expect("le dossier surveillé se renomme");
        surveillant.verifier_chemin();
        deplacement_vers(&reception, &nom_long(&z));
        // Le déplacement n'est dit qu'une fois : la salve suivante ne le redit pas.
        fs::write(z.join("après.txt"), b"x").unwrap();
        let lot = lot_suivant(&reception);
        assert!(lot.contains(&Ajoute(s("après.txt"))), "{lot:?}");
        assert!(sans_deplacement(&lot), "{lot:?}");
        // Le chemin réel rendu reste celui de l'ouverture.
        assert_eq!(surveillant.chemin_reel(), Some(reel.as_path()));
    }
}

#[test]
fn dossier_surveille_deplace_ou_qui_change_de_casse() {
    for reglages in [REGLAGES, SANS_VERROU] {
        let mut tmp = tempfile::tempdir().unwrap();
        let (a, sous) = (tmp.path().join("a"), tmp.path().join("sous"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&sous).unwrap();
        let (surveillant, reception) = surveiller_vers_canal_regle(&a, reglages);
        // Seule la casse change : c'est un déplacement.
        let grand_a = tmp.path().join("A");
        renommer_ailleurs(&mut tmp, &a, &grand_a).unwrap();
        surveillant.verifier_chemin();
        deplacement_vers(&reception, &nom_long(tmp.path()).join("A"));
        // Puis déplacé dans un autre dossier.
        renommer_ailleurs(&mut tmp, &grand_a, &sous.join("A")).unwrap();
        surveillant.verifier_chemin();
        deplacement_vers(&reception, &nom_long(&sous).join("A"));
    }
}

#[test]
fn sans_verrou_apres_une_salve_le_chemin_se_relit() {
    // Avec le verrou, le renommage le rompt et le nouveau chemin part aussitôt, seul.
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
    fs::create_dir(&a).unwrap();
    let (_surveillant, reception) = surveiller_vers_canal_regle(&a, SANS_VERROU);
    renommer_ailleurs(&mut tmp, &a, &z).unwrap();
    // Une salve, sans demande : le chemin se relit à sa fin, et le déplacement vient en
    // tête du lot ; les noms qui le suivent sont relatifs au dossier.
    fs::write(z.join("f.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert_eq!(lot.first(), Some(&Deplace(nom_long(&z))), "{lot:?}");
    assert!(lot.contains(&Ajoute(s("f.txt"))), "{lot:?}");
}

#[test]
fn verifier_un_chemin_qui_n_a_pas_bouge_ne_remet_rien() {
    let tmp = tempfile::tempdir().unwrap();
    let (surveillant, reception) = surveiller_vers_canal(tmp.path());
    surveillant.verifier_chemin();
    // Le premier lot est celui du fichier écrit ensuite, sans déplacement.
    fs::write(tmp.path().join("f.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(lot.contains(&Ajoute(s("f.txt"))), "{lot:?}");
    assert!(sans_deplacement(&lot), "{lot:?}");
}

#[test]
fn confirmer_le_chemin_a_toujours_une_reponse() {
    for reglages in [REGLAGES, SANS_VERROU] {
        let mut tmp = tempfile::tempdir().unwrap();
        let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
        fs::create_dir(&a).unwrap();
        let (surveillant, reception) = surveiller_vers_canal_regle(&a, reglages);
        // Rien n'a bougé : tout est à relire, la surveillance tient le dossier où on le cherche.
        surveillant.confirmer_chemin();
        assert_eq!(lot_suivant(&reception), vec![ARelire]);
        assert!(!surveillant.arretee(), "la surveillance vit");
        // Renommé : le nouveau chemin (sans verrou, c'est la confirmation qui le lit).
        renommer_ailleurs(&mut tmp, &a, &z).unwrap();
        surveillant.confirmer_chemin();
        deplacement_vers(&reception, &nom_long(&z));
    }
}

#[test]
fn une_surveillance_qui_s_arrete_le_dit_avant_son_dernier_lot() {
    let mut tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    fs::create_dir(&a).unwrap();
    // Le rappel attend que l'essai ait lu `arretee` avant de rendre la main au fil : ce qui
    // est dit l'est avant le rappel.
    let (envoi, reception) = mpsc::channel();
    let (lu, attente_de_lecture) = mpsc::channel::<()>();
    let surveillant = surveiller_avec(
        &a,
        REGLAGES,
        dans_la_corbeille,
        Box::new(move |lot| {
            let _ = envoi.send(lot);
            let _ = attente_de_lecture.recv_timeout(GARDE_FOU);
        }),
    )
    .expect("surveiller");
    assert!(!surveillant.arretee());
    let dossier = a.clone();
    ailleurs(&mut tmp, move || fs::remove_dir(&dossier)).expect("le dossier se supprime");
    let mut arretee_au_dernier = false;
    loop {
        match reception.recv_timeout(GARDE_FOU) {
            Ok(lot) => {
                assert_eq!(lot, vec![ARelire]);
                arretee_au_dernier = surveillant.arretee();
                lu.send(()).unwrap();
            }
            Err(fin) => {
                assert_eq!(fin, RecvTimeoutError::Disconnected, "elle s'arrête");
                break;
            }
        }
    }
    assert!(arretee_au_dernier);
}

#[test]
fn une_jonction_renommee_ne_mene_plus_au_dossier() {
    let mut tmp = tempfile::tempdir().unwrap();
    let (vue, reel) = (tmp.path().join("vue"), tmp.path().join("reel"));
    fs::create_dir_all(reel.join("a")).unwrap();
    fs::create_dir(&vue).unwrap();
    jonction(&vue.join("a"), &reel.join("a"));
    let (surveillant, reception) = surveiller_vers_canal(&vue.join("a"));
    assert_eq!(
        surveillant.chemin_reel(),
        Some(nom_long(&reel).join("a").as_path())
    );
    // Intacte, la jonction mène au dossier : rien à dire.
    surveillant.verifier_chemin();
    fs::write(reel.join("a").join("f.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(sans_deplacement(&lot), "{lot:?}");
    // Renommée par un autre programme, elle n'y mène plus, sans que le chemin réel bouge :
    // le chemin réel est remis.
    renommer_ailleurs(&mut tmp, &vue.join("a"), &vue.join("c")).unwrap();
    surveillant.verifier_chemin();
    assert_eq!(
        lot_suivant(&reception),
        vec![Deplace(nom_long(&reel).join("a"))]
    );
    // Dit une seule fois.
    surveillant.verifier_chemin();
    fs::write(reel.join("a").join("g.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(sans_deplacement(&lot), "{lot:?}");
    drop(surveillant);
    fs::remove_dir(vue.join("c")).unwrap();
}

/// Pour les essais : tout dossier `$Recycle.Bin`, où qu'il soit, compte pour la corbeille.
/// La vraie, à la racine du volume, est celle de l'utilisateur : aucun essai n'y touche.
fn corbeille_d_essai(chemin: &Path) -> bool {
    chemin
        .components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"))
}

#[test]
fn dossier_parti_a_la_corbeille_suivi_comme_supprime() {
    for reglages in [REGLAGES, SANS_VERROU] {
        let mut tmp = tempfile::tempdir().unwrap();
        let (a, corbeille) = (tmp.path().join("a"), tmp.path().join("$Recycle.Bin"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&corbeille).unwrap();
        let (surveillant, reception) = surveiller_vers_canal_avec(&a, reglages, corbeille_d_essai);
        let jete = corbeille.join("$R0A1B2C");
        renommer_ailleurs(&mut tmp, &a, &jete).unwrap();
        surveillant.verifier_chemin();
        // Jamais suivi dans la corbeille : tout relire, puis la surveillance s'arrête et rend
        // sa poignée, comme pour un dossier supprimé.
        arret_apres_relecture(&reception);
        assert!(exclusive_ailleurs(&mut tmp, &jete));
    }
}

#[test]
fn la_corbeille_surveillee_n_est_pas_un_dossier_jete() {
    // Le chemin d'une vraie, vue depuis la racine de son volume.
    let vraie = Path::new(r"\$Recycle.Bin\S-1-5-21-1");
    assert!(dans_la_corbeille(vraie) && !JAMAIS_JETEE(vraie));

    // Son chemin change : elle est suivie, là où la règle des autres dossiers l'arrêterait.
    for (regle, suivie) in [
        (JAMAIS_JETEE, true),
        (corbeille_d_essai as fn(&Path) -> bool, false),
    ] {
        let mut tmp = tempfile::tempdir().unwrap();
        let (a, z) = (tmp.path().join("a"), tmp.path().join("z"));
        let sous = Path::new("$Recycle.Bin").join("S-1-5-21-1");
        fs::create_dir_all(a.join(&sous)).unwrap();
        let (_surveillant, reception) = surveiller_vers_canal_avec(&a.join(&sous), REGLAGES, regle);
        renommer_ailleurs(&mut tmp, &a, &z).expect("un parent se renomme");
        if !suivie {
            arret_apres_relecture(&reception);
            continue;
        }
        deplacement_vers(&reception, &nom_long(&z).join(&sous));
        fs::write(z.join(&sous).join("$RABCDEF.txt"), b"x").unwrap();
        let lot = lot_suivant(&reception);
        assert!(lot.contains(&Ajoute(s("$RABCDEF.txt"))), "{lot:?}");
    }
}

#[test]
fn un_faux_dossier_de_corbeille_hors_de_la_racine_est_un_deplacement() {
    // La règle de Récif : la corbeille est le `$Recycle.Bin` de la racine du volume.
    let mut tmp = tempfile::tempdir().unwrap();
    let (a, faux) = (tmp.path().join("a"), tmp.path().join("$Recycle.Bin"));
    fs::create_dir(&a).unwrap();
    fs::create_dir(&faux).unwrap();
    let (surveillant, reception) = surveiller_vers_canal(&a);
    renommer_ailleurs(&mut tmp, &a, &faux.join("a")).unwrap();
    surveillant.verifier_chemin();
    deplacement_vers(&reception, &nom_long(&faux).join("a"));
}

#[test]
fn le_deplacement_reste_en_tete_meme_quand_tout_est_a_relire() {
    let ici = |chemin: &str| Deplace(PathBuf::from(chemin));
    let mut lot = Lot::default();
    lot.ajouter(Ajoute(s("a")));
    lot.ajouter(ici(r"C:\z"));
    assert_eq!(lot.prendre(), vec![ici(r"C:\z"), Ajoute(s("a"))]);
    // Le dernier chemin l'emporte, et un `ARelire` ne l'efface pas.
    lot.ajouter(ici(r"C:\y"));
    lot.ajouter(ARelire);
    lot.ajouter(ici(r"C:\z"));
    lot.ajouter(Ajoute(s("b")));
    assert_eq!(lot.prendre(), vec![ici(r"C:\z"), ARelire]);
    assert!(lot.est_vide());
    lot.ajouter(ici(r"C:\x"));
    assert!(!lot.est_vide());
    assert_eq!(lot.prendre(), vec![ici(r"C:\x")]);
}

/// Un tampon comme Windows le remplit : entrées alignées sur 4 octets, la dernière avec
/// un `NextEntryOffset` nul.
fn tampon(entrees: &[(FILE_ACTION, &str)]) -> Vec<u8> {
    let entrees: Vec<(FILE_ACTION, Vec<u16>)> = entrees
        .iter()
        .map(|(action, nom)| (*action, nom.encode_utf16().collect()))
        .collect();
    tampon_d_unites(&entrees)
}

/// Comme [`tampon`], avec des noms donnés en unités UTF-16 (isolées comprises).
fn tampon_d_unites(entrees: &[(FILE_ACTION, Vec<u16>)]) -> Vec<u8> {
    let mut octets = Vec::new();
    for (i, (action, nom)) in entrees.iter().enumerate() {
        let longueur = nom.len() * 2;
        let taille = (12 + longueur).next_multiple_of(4);
        let suivant = if i + 1 == entrees.len() { 0 } else { taille };
        octets.extend((suivant as u32).to_ne_bytes());
        octets.extend(action.0.to_ne_bytes());
        octets.extend((longueur as u32).to_ne_bytes());
        octets.extend(nom.iter().flat_map(|u| u.to_ne_bytes()));
        octets.resize(octets.len().next_multiple_of(4), 0);
    }
    octets
}

fn s(texte: &str) -> OsString {
    OsString::from(texte)
}

#[test]
fn traduit_dans_l_ordre_avec_le_renommage_apparie() {
    let octets = tampon(&[
        (FILE_ACTION_ADDED, "a.txt"),
        (FILE_ACTION_MODIFIED, "a.txt"),
        (FILE_ACTION_RENAMED_OLD_NAME, "a.txt"),
        (FILE_ACTION_RENAMED_NEW_NAME, "été 🐠.txt"),
        (FILE_ACTION_REMOVED, "été 🐠.txt"),
    ]);
    assert_eq!(
        traduire(&octets),
        vec![
            Ajoute(s("a.txt")),
            Modifie(s("a.txt")),
            Renomme {
                ancien: s("a.txt"),
                nouveau: s("été 🐠.txt")
            },
            Supprime(s("été 🐠.txt")),
        ]
    );
}

#[test]
fn renommage_vers_un_nom_hors_unicode() {
    // a, U+D800 seul, b, « .txt » : le nom d'arrivée garde ses unités exactement.
    let casse: Vec<u16> = vec![0x61, 0xD800, 0x62, 0x2E, 0x74, 0x78, 0x74];
    let octets = tampon_d_unites(&[
        (
            FILE_ACTION_RENAMED_OLD_NAME,
            "a.txt".encode_utf16().collect(),
        ),
        (FILE_ACTION_RENAMED_NEW_NAME, casse.clone()),
    ]);
    assert_eq!(
        traduire(&octets),
        vec![Renomme {
            ancien: s("a.txt"),
            nouveau: OsString::from_wide(&casse),
        }]
    );
}

#[test]
fn ancien_nom_orphelin_supprime_nouveau_nom_orphelin_ajoute() {
    let octets = tampon(&[
        (FILE_ACTION_RENAMED_NEW_NAME, "venu.txt"),
        (FILE_ACTION_RENAMED_OLD_NAME, "parti.txt"),
        (FILE_ACTION_ADDED, "autre.txt"),
        (FILE_ACTION_RENAMED_OLD_NAME, "dernier.txt"),
    ]);
    assert_eq!(
        traduire(&octets),
        vec![
            Ajoute(s("venu.txt")),
            Supprime(s("parti.txt")),
            Ajoute(s("autre.txt")),
            Supprime(s("dernier.txt")),
        ]
    );
}

#[test]
fn action_inconnue_ignoree() {
    let octets = tampon(&[(FILE_ACTION(99), "x"), (FILE_ACTION_ADDED, "y")]);
    assert_eq!(traduire(&octets), vec![Ajoute(s("y"))]);
}

#[test]
fn ne_lit_jamais_hors_du_tampon() {
    assert_eq!(traduire(&[]), vec![]);
    let complet = tampon(&[(FILE_ACTION_ADDED, "un"), (FILE_ACTION_ADDED, "deux")]);
    // Entrée coupée en plein nom : seules les entrées entières sont rendues.
    assert_eq!(
        traduire(&complet[..complet.len() - 2]),
        vec![Ajoute(s("un"))]
    );
    // En-tête coupé.
    assert_eq!(traduire(&complet[..6]), vec![]);
    // Décalage vers l'au-delà du tampon.
    let mut loin = tampon(&[(FILE_ACTION_ADDED, "un")]);
    loin[..4].copy_from_slice(&u32::MAX.to_ne_bytes());
    assert_eq!(traduire(&loin), vec![Ajoute(s("un"))]);
    // Longueur de nom démesurée.
    let mut long = tampon(&[(FILE_ACTION_ADDED, "un")]);
    long[8..12].copy_from_slice(&u32::MAX.to_ne_bytes());
    assert_eq!(traduire(&long), vec![]);
}

fn regrouper(changements: Vec<Changement>) -> Vec<Changement> {
    let mut lot = Lot::default();
    for c in changements {
        lot.ajouter(c);
    }
    lot.prendre()
}

#[test]
fn modifie_repetes_fusionnes() {
    assert_eq!(
        regrouper(vec![
            Ajoute(s("a")),
            Modifie(s("a")),
            Modifie(s("b")),
            Modifie(s("a")),
            Modifie(s("a")),
        ]),
        vec![Ajoute(s("a")), Modifie(s("a")), Modifie(s("b"))]
    );
}

#[test]
fn modifie_separes_par_un_autre_changement_du_meme_nom_gardes() {
    let changements = vec![
        Modifie(s("a")),
        Renomme {
            ancien: s("a"),
            nouveau: s("b"),
        },
        Modifie(s("a")),
        Supprime(s("c")),
        Modifie(s("c")),
        Ajoute(s("c")),
        Modifie(s("c")),
    ];
    assert_eq!(regrouper(changements.clone()), changements);
}

#[test]
fn a_relire_remplace_tout_le_lot() {
    let mut lot = Lot::default();
    assert!(lot.est_vide());
    lot.ajouter(Ajoute(s("a")));
    lot.ajouter(ARelire);
    lot.ajouter(Modifie(s("b")));
    lot.ajouter(ARelire);
    assert!(!lot.est_vide());
    assert_eq!(lot.prendre(), vec![ARelire]);
    assert!(lot.est_vide());
    // Le lot suivant repart de zéro.
    lot.ajouter(Modifie(s("b")));
    assert_eq!(lot.prendre(), vec![Modifie(s("b"))]);
}
