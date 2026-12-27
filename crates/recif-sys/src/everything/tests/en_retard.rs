//! Une réponse que plus personne n'attend ne bloque pas Everything.

use super::*;

/// Une fausse fenêtre qui répond au feu vert, puis dit qu'elle est libre ; la seconde requête a sa
/// réponse tout de suite.
fn en_retard(refuse: bool) -> (Fausse, mpsc::Sender<()>, mpsc::Receiver<()>) {
    let (donner, feu_vert) = mpsc::channel();
    let (libre, est_libre) = mpsc::channel();
    let mut premiere = Some((feu_vert, libre));
    let fausse = fausse(move |demande| {
        let apres = vec![(demande.numero as usize, un(r"D:\a"))];
        let Some((feu_vert, libre)) = premiere.take() else {
            return Suite {
                apres,
                ..Suite::default()
            };
        };
        Suite {
            refuse,
            apres,
            feu_vert: Some(feu_vert),
            libre: Some(libre),
            ..Suite::default()
        }
    });
    (fausse, donner, est_libre)
}

/// L'envoi se termine alors que ce fil, bloqué ici, ne sert plus rien. Sans cela il durerait deux fois
/// [`GARDE_FOU`].
#[track_caller]
fn everything_est_libre(est_libre: &mpsc::Receiver<()>) {
    let libre = est_libre.recv_timeout(GARDE_FOU);
    assert!(libre.is_ok(), "Everything reste bloqué dans son envoi");
}

#[test]
fn une_reponse_partie_apres_un_abandon_ne_bloque_pas_everything() {
    for attendue in [Erreur::Annule, Erreur::Muet, Erreur::Refuse] {
        let (fausse, donner, est_libre) = en_retard(attendue == Erreur::Refuse);
        let mut client = client(&fausse);
        if attendue == Erreur::Muet {
            client.delais.reponse = Duration::from_millis(40);
        }
        let appels = std::cell::Cell::new(0);
        let continuer = || {
            appels.set(appels.get() + 1);
            // Le premier appel précède l'envoi.
            attendue != Erreur::Annule || appels.get() == 1
        };
        let reponse = client.chercher("a", TriIpc::Nom, 10, &continuer);
        assert_eq!(reponse, Err(attendue));
        donner.send(()).unwrap();
        everything_est_libre(&est_libre);
        client.delais.reponse = GARDE_FOU;
        trouve(chercher(&client), r"D:\a");
    }
}

#[test]
fn une_reponse_arrivee_juste_avant_l_abandon_ne_bloque_pas_everything() {
    let (fausse, donner, est_libre) = en_retard(false);
    let client = client(&fausse);
    let appels = std::cell::Cell::new(0);
    let continuer = || {
        appels.set(appels.get() + 1);
        if appels.get() == 1 {
            return true;
        }
        // Ce fil est encore dans la recherche, et ne sert rien.
        donner.send(()).unwrap();
        everything_est_libre(&est_libre);
        false
    };
    let reponse = client.chercher("a", TriIpc::Nom, 10, &continuer);
    assert_eq!(reponse, Err(Erreur::Annule));
    trouve(chercher(&client), r"D:\a");
}

#[test]
fn un_envoi_au_delai_depasse_ne_bloque_pas_everything() {
    let (liberer, attendre) = mpsc::channel::<()>();
    let (libre, est_libre) = mpsc::channel();
    let (dire, arrivee) = mpsc::channel();
    let fausse = fausse(move |demande| {
        let _ = dire.send(());
        // Une fois `liberer` lâché, rien n'attend.
        let _ = attendre.recv();
        Suite {
            apres: vec![(demande.numero as usize, un(r"D:\a"))],
            libre: Some(libre.clone()),
            ..Suite::default()
        }
    });
    let liberer = liberer;
    let mut client = client(&fausse);
    figer(&mut client, &arrivee);
    drop(liberer);
    everything_est_libre(&est_libre);
    trouve(chercher(&client), r"D:\a");
}
