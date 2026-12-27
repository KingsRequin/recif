//! Les essais de l'instance unique.

use super::*;

#[test]
fn demande_en_json_aller_retour_avec_accents_et_unites_isolees() {
    let mut chemin: Vec<u16> = r"E:\Reçus\a b\".encode_utf16().collect();
    // Une unité UTF-16 isolée, comme en porte un nom de fichier qui n'est pas de l'Unicode.
    chemin.extend([0x61, 0xD800, 0x62]);
    let demande = Demande::Ouvrir {
        chemin: Some(chemin),
    };
    let json = serde_json::to_vec(&demande).unwrap();
    assert_eq!(serde_json::from_slice::<Demande>(&json).unwrap(), demande);
}

#[test]
fn les_unites_du_chemin_font_l_aller_retour() {
    let unites: Vec<u16> = vec![0x45, 0x3A, 0x5C, 0x61, 0xD800, 0x62];
    let chemin = chemin_des_unites(&unites);
    assert_eq!(unites_du_chemin(&chemin), unites);
}

#[test]
fn un_chemin_de_la_longueur_maximale_de_windows_tient_dans_une_demande() {
    // Le pire des cas : 32 767 unités à cinq chiffres, virgule comprise.
    let demande = Demande::Ouvrir {
        chemin: Some(vec![0xFFFF; 32_767]),
    };
    let json = serde_json::to_vec(&demande).unwrap();
    assert!(json.len() <= TAILLE_MAX, "{} octets", json.len());
}

pub(super) fn nom(test: &str) -> String {
    format!("essai-unitaire-{test}-{}", std::process::id())
}

#[test]
fn un_arret_etranger_n_arrete_rien() {
    let nom = nom("arret-etranger");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let fenetre = trouver_fenetre(&nom).expect("fenêtre de messages");
    // Le message d'arrêt, posté par un autre que notre `Drop` (ici, le fil du test).
    // SAFETY: message sans pointeur.
    unsafe { PostMessageW(Some(fenetre), ARRET, WPARAM(0), LPARAM(0)) }.expect("posté");
    thread::sleep(Duration::from_millis(200));
    assert_eq!(trouver_fenetre(&nom), Some(fenetre), "la fenêtre vit");
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::Acceptee)
    );
    drop(recepteur);
    assert_eq!(trouver_fenetre(&nom), None, "le Drop, lui, l'arrête");
}

#[test]
fn porte_fermee_les_demandes_sont_refusees() {
    let nom = nom("porte");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let (envoi, reception) = mpsc::channel();
    recepteur.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));
    let fenetre = trouver_fenetre(&nom).expect("fenêtre de messages");
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::Acceptee)
    );
    assert_eq!(
        reception.recv_timeout(Duration::from_secs(5)),
        Ok(Demande::Quitter)
    );
    // L'arrêt est décidé : le lancement qui transmet l'apprend, et réessaiera.
    recepteur.porte().fermer();
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        None
    );
    assert!(reception.try_recv().is_err(), "rien n'est remis");
}

#[test]
fn une_demande_d_un_autre_format_est_refusee_tout_de_suite() {
    let nom = nom("ancien-format");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let (envoi, reception) = mpsc::channel();
    recepteur.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));
    let fenetre = trouver_fenetre(&nom).expect("fenêtre de messages");
    // L'ancien format : le chemin était une chaîne.
    let erreur = envoyer(fenetre, br#"{"Ouvrir":{"chemin":"E:\\x"}}"#)
        .expect_err("une autre version ne se comprend pas");
    assert_eq!(erreur.kind(), io::ErrorKind::InvalidData);
    assert!(erreur.to_string().contains("autre version"), "{erreur}");
    assert!(reception.try_recv().is_err(), "rien n'est remis");
    // `prendre_ou_envoyer` propage l'erreur au lieu de réessayer jusqu'au délai.
    let ancien = br#"{"Ouvrir":{"chemin":"E:\\x"}}"#;
    let erreur =
        match prendre_ou_envoyer(&nom, ATTENTE_INSTANCE, &|fenetre| envoyer(fenetre, ancien)) {
            Err(e) => e,
            Ok(_) => panic!("l'instance a pris ou accepté"),
        };
    assert_eq!(erreur.kind(), io::ErrorKind::InvalidData, "pas TimedOut");
    // Le format actuel passe toujours.
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::Acceptee)
    );
}

#[test]
fn une_instance_qui_refuse_toujours_est_nommee_apres_le_delai() {
    let nom = nom("refuse");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    recepteur.recevoir(Box::new(|_, _| {}));
    recepteur.porte().fermer();
    // Comme une ancienne instance : elle répond « refusée » sans fin. Le délai est nul : la
    // première réponse refusée suffit, le test ne dépend pas du temps qui passe (R247).
    let erreur = prendre_ou_envoyer(&nom, Duration::ZERO, &|fenetre| {
        transmettre(fenetre, &Demande::Quitter)
    })
    .err()
    .expect("jamais acceptée");
    assert_eq!(erreur.kind(), io::ErrorKind::TimedOut);
    let texte = erreur.to_string();
    assert!(
        texte.contains("ne répond pas, ou est d'une autre version"),
        "{texte}"
    );
    assert!(texte.contains("--quit"), "{texte}");
}

#[test]
fn porte_rouverte_les_demandes_passent_de_nouveau() {
    let nom = nom("porte-rouverte");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let (envoi, reception) = mpsc::channel();
    recepteur.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));
    let fenetre = trouver_fenetre(&nom).expect("fenêtre de messages");
    let porte = recepteur.porte();
    porte.fermer();
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        None
    );
    // L'arrêt de la boucle a échoué : l'instance vit, elle reprend les demandes.
    porte.rouvrir();
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::Acceptee)
    );
    assert_eq!(
        reception.recv_timeout(Duration::from_secs(5)),
        Ok(Demande::Quitter),
        "remise au même rappel"
    );
}

#[test]
fn porte_occupee_l_arret_attend_les_operations() {
    let nom = nom("occupee");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let (envoi, reception) = mpsc::channel();
    recepteur.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));
    let fenetre = trouver_fenetre(&nom).expect("fenêtre de messages");
    let porte = recepteur.porte();
    porte.occupee(true);
    // Le lancement apprend qu'il attendra ; rien n'est remis ni noté (R136).
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::ApresSesOperations)
    );
    assert!(reception.try_recv().is_err(), "rien n'est remis");
    // Une ouverture passe comme d'habitude.
    let ouvrir = Demande::Ouvrir { chemin: None };
    assert_eq!(
        transmettre(fenetre, &ouvrir).expect("envoi"),
        Some(Accord::Acceptee)
    );
    assert_eq!(reception.recv_timeout(Duration::from_secs(5)), Ok(ouvrir));
    // Figée : le pouls a vieilli. L'arrêt est refusé, sans être remis.
    porte.0.lock().unwrap().pouls = Instant::now().checked_sub(FRAICHEUR_POULS * 2);
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::NeRepondPlus)
    );
    assert!(reception.try_recv().is_err(), "rien n'est remis");
    porte.battre();
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::ApresSesOperations)
    );
    assert!(reception.try_recv().is_err(), "rien n'est remis");
    // La dernière opération finie, la demande suivante est acceptée et remise.
    porte.occupee(false);
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::Acceptee)
    );
    assert_eq!(
        reception.recv_timeout(Duration::from_secs(5)),
        Ok(Demande::Quitter)
    );
}

#[test]
fn copydata_etranger_refuse() {
    let json = serde_json::to_vec(&Demande::Quitter).unwrap();
    let mut donnees = COPYDATASTRUCT {
        dwData: SIGNATURE + 1,
        cbData: json.len() as u32,
        lpData: json.as_ptr() as *mut c_void,
    };
    let lparam = LPARAM(&donnees as *const COPYDATASTRUCT as isize);
    // SAFETY: structure locale complète, vivante pendant l'appel.
    assert_eq!(
        unsafe { lire_demande(lparam) },
        Lue::Etrangere,
        "autre signature"
    );
    donnees.dwData = SIGNATURE;
    let lparam = LPARAM(&donnees as *const COPYDATASTRUCT as isize);
    // SAFETY: idem.
    assert_eq!(
        unsafe { lire_demande(lparam) },
        Lue::Demande(Demande::Quitter)
    );
    let texte = b"pas du json";
    donnees.cbData = texte.len() as u32;
    donnees.lpData = texte.as_ptr() as *mut c_void;
    let lparam = LPARAM(&donnees as *const COPYDATASTRUCT as isize);
    // SAFETY: idem.
    assert_eq!(
        unsafe { lire_demande(lparam) },
        Lue::Illisible,
        "JSON invalide"
    );
}
