use std::cell::Cell;

use recif_distant::Faux;
use recif_distant::faux::Geste;

use super::*;

fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

fn demande(faits: &mpsc::Sender<bool>) -> Demande {
    let faits = faits.clone();
    Demande::nouvelle(move |session| {
        let deja = session.est_ouverte();
        let depart = session.faire(&jeton(), |l| l.depart(&jeton()));
        assert!(depart.is_ok());
        faits.send(deja).unwrap();
    })
}

/// L'horloge est donnée : l'attente dit combien elle aurait duré, et ce qui en sort.
#[test]
fn soixante_secondes_sans_demande_ferment_la_session() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    let (fil, demandes) = mpsc::channel();
    let (faits, vus) = mpsc::channel();
    for _ in 0..3 {
        fil.send(demande(&faits)).unwrap();
    }
    let attentes = Cell::new(0);
    let session = Session::nouvelle(Arc::new(faux.clone()), hote);
    let jointe = Arc::clone(&session.jointe);
    servir(session, &demandes, |demandes, duree| {
        assert_eq!(duree, Duration::from_secs(60));
        assert!(jointe.load(Ordering::Relaxed));
        assert_eq!(faux.sessions_ouvertes(), 1);
        attentes.set(attentes.get() + 1);
        match attentes.get() {
            // La deuxième arrive à temps, la troisième après une minute sans rien.
            1 => demandes.try_recv().map_err(|_| RecvTimeoutError::Timeout),
            2 => Err(RecvTimeoutError::Timeout),
            _ => Err(RecvTimeoutError::Disconnected),
        }
    });
    assert_eq!(attentes.get(), 3);
    assert_eq!(vus.try_iter().collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(faux.compte(Geste::Ouvrir), 2, "refermée, puis rouverte");
    assert_eq!(faux.sessions_ouvertes(), 0);
}

/// Un onglet quitté avant même que sa demande ne commence : personne n'est joint pour lui.
#[test]
fn une_demande_perimee_ne_connecte_personne() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    let mut session = Session::nouvelle(Arc::new(faux.clone()), hote);
    let perime = Jeton::new(Arc::default(), 1);
    let rendu = session.faire(&perime, |lointain| lointain.depart(&perime));
    assert_eq!(rendu, Err(Panne::Arretee));
    assert_eq!(faux.gestes(), []);
}

/// Trois onglets attendent un hôte qui n'ouvre pas : une seule connexion leur répond à tous. Un geste d'après réessaie.
#[test]
fn un_echec_repond_aussi_a_ceux_qui_attendaient() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    faux.fermer(&hote, Some(Panne::Injoignable));
    let (fil, demandes) = mpsc::channel();
    let (rendus, vus) = mpsc::channel();
    let demande = |rendus: &mpsc::Sender<_>| {
        let rendus = rendus.clone();
        Demande::nouvelle(move |session| {
            let depart = session.faire(&jeton(), |l| l.depart(&jeton()));
            rendus.send(depart.map(drop)).unwrap();
        })
    };
    for _ in 0..3 {
        fil.send(demande(&rendus)).unwrap();
    }
    let (suite, ouvert) = (fil.clone(), faux.clone());
    let (hote_ouvert, rendus) = (hote.clone(), rendus);
    fil.send(Demande::nouvelle(move |_| {
        ouvert.fermer(&hote_ouvert, None);
        // L'horloge avance par à-coups.
        let echec = Instant::now();
        while Instant::now() == echec {}
        suite.send(demande(&rendus)).unwrap();
    }))
    .unwrap();
    drop(fil);
    let session = Session::nouvelle(Arc::new(faux.clone()), hote);
    servir(session, &demandes, Receiver::recv_timeout);
    let refus = Err(Panne::Injoignable);
    let rendus: Vec<_> = vus.try_iter().collect();
    assert_eq!(rendus, [refus, refus, refus, Ok(())]);
    assert_eq!(faux.compte(Geste::Ouvrir), 2);
}

/// Une demande qui panique ne prend pas le fil avec elle : la suivante a sa réponse.
#[test]
fn une_demande_qui_panique_n_emporte_pas_les_suivantes() {
    let faux = Faux::default();
    let hote = faux.serveur("alpha");
    let (fil, demandes) = mpsc::channel();
    let (faits, vus) = mpsc::channel();
    fil.send(Demande::nouvelle(|_| panic!("essai"))).unwrap();
    fil.send(demande(&faits)).unwrap();
    drop(fil);
    let session = Session::nouvelle(Arc::new(faux), hote);
    servir(session, &demandes, Receiver::recv_timeout);
    assert_eq!(vus.try_iter().collect::<Vec<_>>(), [false]);
}
