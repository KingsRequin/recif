//! Le serveur adb : lequel, quels téléphones, et ce qui ne se fait jamais.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Instant;

use super::super::poste::{Local, Poste, cable, est_regle_ailleurs, telephones};
use super::super::prise::{Cable, Prise};
use super::*;

fn noms(telephone: &Telephone, geste: bool) -> Result<Vec<(String, Option<Panne>)>, Panne> {
    let vus = telephones(telephone, geste, &jeton())?;
    Ok(vus.into_iter().map(|a| (a.nom, a.panne)).collect())
}

/// Le faux note chaque service demandé : aucun n'arrête, ne joint ni ne quitte quoi que ce soit.
#[test]
fn un_serveur_adb_d_une_autre_version_n_est_jamais_arrete() {
    for version in ["001f", "0028", "0029", "002a", "00ff"] {
        let telephone = un_peu_de_tout();
        telephone.etat().version = version;
        assert_eq!(noms(&telephone, true).unwrap().len(), 1);
        assert_eq!(tout_demander(&mut session(&telephone)), [Ok(()); 3]);
        let etat = telephone.etat();
        assert_eq!(etat.demarrages, 0);
        assert_eq!(
            etat.services,
            [
                "host:version".to_owned(),
                "host:devices-l".to_owned(),
                format!("host:transport:{SERIE}"),
                adb::SE_PRESENTER.to_owned(),
                "host:version".to_owned(),
                format!("host-serial:{SERIE}:features"),
                format!("host:transport:{SERIE}"),
                "sync:".to_owned(),
            ]
        );
    }
}

#[test]
fn chaque_telephone_a_son_nom_ou_sa_panne() {
    let telephone = un_peu_de_tout();
    let nom = |telephone: &Telephone| noms(telephone, false).unwrap()[0].0.clone();
    assert_eq!(nom(&telephone), "Téléphone d'essai");
    telephone.etat().nom = "\n";
    assert_eq!(nom(&telephone), "Essai 9");
    telephone.etat().nom = "Es\u{202E}sai\n";
    assert_eq!(nom(&telephone), "Es\u{FFFD}sai");

    let autres = "A offline transport_id:2\nB unauthorized transport_id:3\nC recovery model:C_1\n";
    telephone.etat().appareils.push_str(autres);
    let attendus = [
        ("Es\u{FFFD}sai", None),
        ("Téléphone", Some(Panne::HorsLigne)),
        ("Téléphone", Some(Panne::NonAutorise)),
        ("C 1", Some(Panne::ConnexionEchouee)),
    ];
    let attendus = attendus.map(|(nom, panne)| (nom.to_owned(), panne));
    assert_eq!(noms(&telephone, false).unwrap(), attendus);

    telephone.etat().appareils.clear();
    assert_eq!(noms(&telephone, true), Err(Panne::AucunAppareil));
}

#[test]
fn ouvrir_dit_pourquoi_il_ne_peut_pas() {
    for (etat, panne) in [
        ("offline", Panne::HorsLigne),
        ("unauthorized", Panne::NonAutorise),
    ] {
        let telephone = un_peu_de_tout();
        telephone.etat().appareils = format!("{SERIE} {etat} transport_id:1\n");
        assert_eq!(ouvrir(&telephone).err(), Some(panne));
        assert!(panne.empeche_la_connexion());
    }
    for fonctions in ["shell_v2,cmd,stat_v2", "ls_v2", ""] {
        let telephone = un_peu_de_tout();
        telephone.etat().fonctions = fonctions;
        assert_eq!(ouvrir(&telephone).err(), Some(Panne::TelephoneTropAncien));
        assert_eq!(telephone.compte("sync:"), 0);
    }
    // Un autre programme tient ce port.
    let telephone = un_peu_de_tout();
    telephone.etat().version = "pas une version";
    assert_eq!(ouvrir(&telephone).err(), Some(Panne::ReponseIllisible));
}

/// Personne n'écoute : le serveur ne se démarre que sur un geste, et laisse le temps à ses téléphones d'arriver.
#[test]
fn le_serveur_ne_se_demarre_que_sur_un_geste() {
    let telephone = un_peu_de_tout();
    telephone.etat().ecoute = false;
    assert_eq!(noms(&telephone, false), Err(Panne::AucunAppareil));
    assert_eq!(telephone.etat().demarrages, 0);

    let pret = telephone.etat().appareils.clone();
    let hors_ligne = format!("{SERIE} offline transport_id:1\n");
    telephone.etat().appareils.clear();
    telephone.etat().apres_le_demarrage = vec![hors_ligne, pret.clone()];
    let vus = noms(&telephone, true).unwrap();
    assert_eq!(vus, [("Téléphone d'essai".to_owned(), None)]);
    assert_eq!(telephone.etat().demarrages, 1);

    telephone.etat().ecoute = false;
    assert!(ouvrir(&telephone).is_ok());
    assert_eq!(telephone.etat().demarrages, 2);
}

/// Une ligne de `host:devices-l`, et sa liaison.
fn ligne(serie: &str, etat: &str, transport: u32) -> String {
    format!("{serie} {etat} model:Essai_9 transport_id:{transport}\n")
}

/// Le câble répond d'abord, le Wi-Fi ensuite : rien ne se choisit avant que les deux soient là.
#[test]
fn deux_telephones_arrivent_l_un_apres_l_autre() {
    let telephone = un_peu_de_tout();
    let (un, deux) = (ligne("A", "device", 1), ligne("B", "device", 2));
    let en_route = ligne("B", "offline", 2);
    telephone.etat().ecoute = false;
    telephone.etat().appareils.clear();
    telephone.etat().apres_le_demarrage = vec![
        un.clone(),
        un.clone(),
        un.clone(),
        [&un[..], &en_route].concat(),
        [un, deux].concat(),
    ];
    let vus = noms(&telephone, true).unwrap();
    assert_eq!(vus.iter().map(|v| v.1).collect::<Vec<_>>(), [None, None]);
}

/// « Arrêter », puis un nouveau clic : le serveur répond déjà, mais ses téléphones arrivent encore.
#[test]
fn recliquer_n_evite_pas_l_attente() {
    let telephone = un_peu_de_tout();
    let (un, deux) = (ligne("A", "device", 1), ligne("B", "device", 2));
    telephone.etat().ecoute = false;
    telephone.etat().appareils.clear();
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    assert!(telephones(&telephone, true, &perime).is_err());
    // Arrêté pendant l'attente : le serveur, lui, a démarré.
    telephone.etat().ecoute = false;
    telephone.etat().arreter_au_demarrage = Some(Arc::default());
    let courante = telephone.etat().arreter_au_demarrage.clone().unwrap();
    let arrete = telephones(&telephone, true, &Jeton::new(courante, 0));
    assert_eq!(arrete.err(), Some(Panne::Arretee));
    telephone.etat().appareils = un.clone();
    telephone.etat().apres_le_demarrage = vec![un.clone(), un.clone(), [un, deux].concat()];
    assert_eq!(noms(&telephone, true).unwrap().len(), 2);
    assert_eq!(telephone.etat().demarrages, 1);
    // Ils sont là : plus rien à attendre.
    telephone.etat().services.clear();
    noms(&telephone, true).unwrap();
    assert_eq!(telephone.compte("host:devices-l"), 1);
}

/// Ouvrir attend le téléphone voulu, et pas le premier venu.
#[test]
fn ouvrir_attend_le_sien() {
    let telephone = un_peu_de_tout();
    let (autre, sien) = (ligne("A", "device", 1), ligne(SERIE, "device", 2));
    telephone.etat().ecoute = false;
    telephone.etat().appareils = autre.clone();
    telephone.etat().apres_le_demarrage =
        vec![autre.clone(), autre.clone(), [autre, sien].concat()];
    assert!(ouvrir(&telephone).is_ok());
}

/// Rien ne dit « aucun téléphone » quand un autre est là ; et rien n'attend le sien, si le serveur tournait déjà.
#[test]
fn un_numero_inconnu_n_est_plus_joint() {
    let telephone = un_peu_de_tout();
    telephone.etat().appareils = ligne("A", "device", 1);
    let panne = ouvrir(&telephone).err().unwrap();
    assert_eq!(panne, Panne::TelephoneParti);
    assert_eq!(
        panne.phrase(),
        "Ce téléphone n'est plus joint de cette façon."
    );
    assert!(panne.empeche_la_connexion());
    assert_eq!(telephone.compte("host:devices-l"), 0);
}

const CABLE_ET_WIFI: &str = "\
    device {\n  serial: \"W\"\n  connection_type: SOCKET\n  transport_id: 1\n}\n\
    device {\n  serial: \"C\"\n  connection_type: USB\n  transport_id: 2\n}\n";

fn series(telephone: &Telephone) -> Vec<(String, String)> {
    let vus = telephones(telephone, false, &jeton()).unwrap();
    let vus = vus.into_iter();
    vus.map(|a| (a.serie.texte().to_owned(), a.nom)).collect()
}

fn paires<const N: usize>(attendus: [(&str, &str); N]) -> Vec<(String, String)> {
    let attendus = attendus.into_iter();
    attendus.map(|(a, b)| (a.into(), b.into())).collect()
}

/// Le même démarrage de Linux : c'est le même téléphone, montré une fois, par le câble s'il se sait.
#[test]
fn le_meme_telephone_deux_fois_joint_se_montre_une_fois() {
    const UN: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
    const AUTRE: &str = "1f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
    let telephone = un_peu_de_tout();
    let dire = |demarrages: [&str; 3]| {
        let mut etat = telephone.etat();
        for (serie, demarrage) in ["W", "C", "D"].into_iter().zip(demarrages) {
            let dit = format!("Essai\n{demarrage}\n");
            etat.presentations.insert(serie, dit);
        }
    };
    let trois = [
        ligne("W", "device", 1),
        ligne("C", "device", 2),
        ligne("D", "device", 3),
    ];
    telephone.etat().appareils = trois.concat();
    telephone.etat().liaisons = CABLE_ET_WIFI;
    dire([UN, UN, AUTRE]);
    assert_eq!(series(&telephone), paires([("C", "Essai"), ("D", "Essai")]));
    // Un serveur qui ne dit pas les liaisons : une seule ligne quand même.
    telephone.etat().liaisons = "";
    assert_eq!(series(&telephone), paires([("W", "Essai"), ("D", "Essai")]));

    // Rien ne prouve que ce soit le même : deux lignes, qui se distinguent.
    telephone.etat().liaisons = CABLE_ET_WIFI;
    dire(["", "", ""]);
    let distingues = [
        ("W", "Essai (Wi-Fi)"),
        ("C", "Essai (câble)"),
        ("D", "Essai"),
    ];
    assert_eq!(series(&telephone), paires(distingues));
    // Seul, il n'a rien à préciser, et rien ne se demande.
    telephone.etat().appareils = ligne("C", "device", 2);
    telephone.etat().services.clear();
    assert_eq!(series(&telephone), paires([("C", "Essai")]));
    assert_eq!(telephone.compte("host:track-devices-proto-text"), 0);
}

/// Un octet de temps en temps n'est jamais un silence : le total, lui, a une fin.
#[test]
fn un_bavard_trop_lent_ne_retient_pas_la_liste() {
    struct Lent(Sender<()>);
    impl Read for Lent {
        fn read(&mut self, place: &mut [u8]) -> io::Result<usize> {
            thread::sleep(Duration::from_millis(10));
            place[0] = b'x';
            self.0.send(()).map(|()| 1).map_err(io::Error::other)
        }
    }
    let (compte, comptes) = channel();
    let cable = Cable {
        vers: Box::new(io::sink()),
        de: Box::new(Lent(compte)),
        fermeture: Box::new(()),
    };
    let prise = Prise::nouvelle(cable, GARDE_FOU).unwrap();
    let mut prise = prise.jusqu_a(Some(std::time::Instant::now() + Duration::from_millis(200)));
    let debut = Instant::now();
    assert_eq!(prise.octets(2000, &jeton()), Err(Panne::Muet));
    assert!(debut.elapsed() < Duration::from_secs(10));
    drop(comptes);
}

#[test]
fn une_variable_peut_placer_le_serveur_ailleurs() {
    let regle = |nom: &'static str, valeur: &'static str| {
        est_regle_ailleurs(|voulu| (voulu == nom).then(|| valeur.to_owned()))
    };
    assert!(!est_regle_ailleurs(|_| None));
    for (nom, ici, ailleurs) in [
        (
            "ADB_SERVER_SOCKET",
            "tcp:localhost:5037",
            "tcp:192.0.2.7:5037",
        ),
        ("ADB_SERVER_SOCKET", "tcp:5037", "tcp:5038"),
        ("ANDROID_ADB_SERVER_PORT", "5037", "5038"),
        ("ANDROID_ADB_SERVER_ADDRESS", "localhost", "192.0.2.7"),
        ("ANDROID_ADB_SERVER_ADDRESS", "127.0.0.1", "machine"),
    ] {
        assert!(!regle(nom, ici), "{nom}={ici}");
        assert!(!regle(nom, ""), "{nom} vide");
        assert!(regle(nom, ailleurs), "{nom}={ailleurs}");
    }
}

/// Un port de ce PC où personne n'écoute, et un `Local` qui le vise.
fn local(adresse: SocketAddr, programme: fn() -> Option<std::path::PathBuf>) -> Local {
    Local {
        adresse,
        programme,
        ailleurs: false,
    }
}

/// Un port où personne n'écoute.
fn libre() -> SocketAddr {
    let ecoute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    ecoute.local_addr().unwrap()
}

#[test]
fn personne_n_ecoute_et_pas_de_sdk() {
    let mut poste = local(libre(), || None);
    assert!(poste.joindre().unwrap().is_none());
    assert_eq!(poste.demarrer(&jeton()), Err(Panne::SansSdk));
    poste.ailleurs = true;
    assert_eq!(poste.demarrer(&jeton()), Err(Panne::ConnexionEchouee));
}

/// `adb.exe` est là, mais Windows ne le lance pas, ou bien il finit sans avoir servi : le SDK n'y est pour rien.
#[test]
fn un_adb_qui_ne_sert_pas_n_est_pas_un_sdk_absent() {
    let abime = local(libre(), || Some(r"C:\Windows\win.ini".into()));
    assert_eq!(abime.demarrer(&jeton()), Err(Panne::ConnexionEchouee));
    // Ce programme d'essai ne comprend pas ces arguments, et finit aussitôt.
    let autre = local(libre(), || std::env::current_exe().ok());
    assert_eq!(autre.demarrer(&jeton()), Err(Panne::ConnexionEchouee));
}

/// Windows met 2 s à dire que personne n'écoute : un arrêt ne les attend pas.
#[test]
fn chercher_un_serveur_se_laisse_arreter() {
    let poste = local(libre(), || panic!("adb.exe cherché"));
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    let debut = Instant::now();
    assert_eq!(poste.demarrer(&perime), Err(Panne::Arretee));
    assert!(debut.elapsed() < Duration::from_secs(1));
}

/// Un vrai serveur, à un port à lui, par `RECIF_ESSAI_ADB` (le chemin d'`adb.exe`) : il se démarre, et un second au même
/// port renonce sans le gêner. À lancer avec `ADB_USB=0`, `ADB_EMU=0`, `ADB_MDNS=0` et `ADB_MDNS_AUTO_CONNECT=0` : il ne
/// cherche alors aucun téléphone. Il survit à l'essai : à arrêter par le numéro de processus qui tient son port.
#[test]
#[ignore = "démarre un vrai serveur adb : à lancer à la main"]
fn un_vrai_serveur_se_demarre() {
    for coupee in ["ADB_USB", "ADB_EMU", "ADB_MDNS", "ADB_MDNS_AUTO_CONNECT"] {
        assert_eq!(std::env::var(coupee).as_deref(), Ok("0"), "{coupee}");
    }
    let adb = || std::env::var_os("RECIF_ESSAI_ADB").map(Into::into);
    let poste = local(libre(), adb);
    let version = || {
        let mut prise = Prise::nouvelle(poste.joindre().unwrap().unwrap(), GARDE_FOU).unwrap();
        appeler(&mut prise, "host:version", &jeton())
            .unwrap()
            .unwrap();
        prise.octets(8, &jeton()).unwrap()
    };
    let debut = Instant::now();
    assert_eq!(poste.demarrer(&jeton()), Ok(()));
    println!(
        "port {}, joint en {:?}",
        poste.adresse.port(),
        debut.elapsed()
    );
    let dite = version();
    println!("répond en {:?}", debut.elapsed());
    let second = poste.lancer().unwrap();
    let code = second.code_de_fin(GARDE_FOU);
    println!("le second finit, {code:?}, en {:?}", debut.elapsed());
    assert!(code.is_some_and(|code| code != 0));
    assert_eq!(version(), dite);
}

/// Quelqu'un s'est mis à écouter entre-temps : `adb.exe` ne se cherche même pas.
#[test]
fn le_port_se_reverifie_avant_de_lancer() {
    let ecoute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let poste = local(ecoute.local_addr().unwrap(), || panic!("adb.exe cherché"));
    assert_eq!(poste.demarrer(&jeton()), Ok(()));
}

/// Par une vraie prise réseau : elle porte les deux sens, et lâchée, elle se ferme.
#[test]
fn une_vraie_prise_parle_et_se_ferme() {
    let ecoute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let poste = local(ecoute.local_addr().unwrap(), || None);
    let serveur = thread::spawn(move || {
        let (mut flux, _) = ecoute.accept().unwrap();
        flux.set_read_timeout(Some(GARDE_FOU)).unwrap();
        let mut recu = [0; 16];
        flux.read_exact(&mut recu).unwrap();
        flux.write_all(b"OKAY").unwrap();
        let fin = flux.read(&mut [0; 1]);
        (recu, fin.is_ok_and(|lus| lus == 0))
    });
    let mut prise = Prise::nouvelle(poste.joindre().unwrap().unwrap(), GARDE_FOU).unwrap();
    assert_eq!(appeler(&mut prise, "host:version", &jeton()), Ok(Ok(())));
    drop(prise);
    assert_eq!(serveur.join().unwrap(), (*b"000chost:version", true));
}

/// Personne n'a rien fermé : une écriture que l'autre bout ne lit pas finit quand même, à son délai.
#[test]
fn une_ecriture_bloquee_sur_une_vraie_prise_finit() {
    let ecoute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let flux = TcpStream::connect(ecoute.local_addr().unwrap()).unwrap();
    let mut cable = cable(flux, Duration::from_millis(200)).unwrap();
    // Il accepte, et ne lit jamais.
    let _sourd = ecoute.accept().unwrap();
    let (finir, fini) = channel();
    thread::spawn(move || {
        while cable.vers.write_all(&[0; 64 << 10]).is_ok() {}
        finir.send(())
    });
    assert_eq!(fini.recv_timeout(GARDE_FOU), Ok(()));
}

/// L'autre bout se tait et ne ferme jamais : la connexion lâchée libère quand même le fil qui y lit.
#[test]
fn une_lecture_bloquee_finit_avec_sa_prise() {
    let ecoute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let flux = TcpStream::connect(ecoute.local_addr().unwrap()).unwrap();
    let _muet = ecoute.accept().unwrap();
    let mut cable = cable(flux, GARDE_FOU).unwrap();
    let ((lire, lit), (finir, fini)) = (channel(), channel());
    thread::spawn(move || {
        lire.send(()).unwrap();
        let _ = cable.de.read(&mut [0; 1]);
        finir.send(())
    });
    lit.recv().unwrap();
    // Qu'elle soit bien en train de lire ; trop court, l'essai serait moins sévère, et vert.
    thread::sleep(Duration::from_millis(100));
    drop(cable.fermeture);
    assert_eq!(fini.recv_timeout(Duration::from_secs(20)), Ok(()));
}

/// Une écriture abandonnée en son milieu rompt la connexion : la réponse attendue ne viendra plus, et cela se sait tout de suite.
#[test]
fn une_ecriture_abandonnee_ferme_sa_prise() {
    let ecoute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let flux = TcpStream::connect(ecoute.local_addr().unwrap()).unwrap();
    let cable = cable(flux, Duration::from_millis(200)).unwrap();
    let _sourd = ecoute.accept().unwrap();
    let mut prise = Prise::nouvelle(cable, Duration::from_secs(20)).unwrap();
    // Windows garde le premier envoi en entier, si long soit-il ; le suivant attend qu'on lise.
    for _ in 0..4 {
        prise.envoyer(vec![0; 4 << 20]).unwrap();
    }
    assert_eq!(prise.fixe::<4>(&jeton()), Err(Panne::Coupee));
}

/// Un serveur qui ne lit ni ne répond : une écriture y resterait pour toujours, comme une lecture.
struct Sourd(Receiver<()>, #[expect(dead_code)] Sender<()>);

impl Write for Sourd {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        let _ = self.0.recv();
        Err(io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Sourd {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        let _ = self.0.recv();
        Ok(0)
    }
}

#[test]
fn un_serveur_sourd_et_muet_ne_retient_personne() {
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    for (patience, jeton, panne) in [
        (Duration::ZERO, jeton(), Panne::Muet),
        (GARDE_FOU, perime, Panne::Arretee),
    ] {
        let ((ecrit, a), (lit, b)) = (channel(), channel());
        let (fini, finis) = channel();
        let cable = Cable {
            vers: Box::new(Sourd(a, fini.clone())),
            de: Box::new(Sourd(b, fini)),
            fermeture: Box::new((ecrit, lit)),
        };
        let mut prise = Prise::nouvelle(cable, patience).unwrap();
        assert_eq!(appeler(&mut prise, "host:version", &jeton), Err(panne));
        // Demander sans être lu ne s'entasse pas non plus.
        let pleine = (0..100).find_map(|_| prise.envoyer(vec![0]).err());
        assert_eq!(pleine, Some(Panne::ReponseIllisible));
        // Lâchée, elle libère ses deux fils.
        drop(prise);
        assert!(finis.recv_timeout(GARDE_FOU).is_err());
        assert_eq!(
            finis.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );
    }
}
