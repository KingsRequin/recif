mod en_retard;
mod le_vrai;

use super::fausse::{Demande, Fausse, GARDE_FOU, Reglages, Resultat, Suite, composer};
use super::*;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};

fn fausse(repondre: impl FnMut(&Demande) -> Suite + Send + 'static) -> Fausse {
    Fausse::new(Reglages {
        charge: true,
        disques: "CE",
        repondre: Box::new(repondre),
    })
}

fn client(fausse: &Fausse) -> Client {
    fausse::client(fausse.classe()).unwrap()
}

/// Une réponse d'un seul fichier.
fn un(chemin: &str) -> Vec<u8> {
    let resultat = Resultat {
        drapeaux: 0,
        chemin: chemin.encode_utf16().collect(),
        taille: 3,
        date: 0,
        attributs: 0x20,
    };
    composer(1, &[resultat])
}

fn chercher(client: &Client) -> Result<Reponse, Erreur> {
    client.chercher("\"a\"", TriIpc::Nom, 10, &|| true)
}

#[track_caller]
fn trouve(reponse: Result<Reponse, Erreur>, chemin: &str) {
    let trouves = reponse.unwrap().trouves;
    let chemins: Vec<_> = trouves.into_iter().map(|t| t.chemin).collect();
    assert_eq!(chemins, [PathBuf::from(chemin)]);
}

#[test]
fn une_reponse_juste() {
    let (envoi, demandes) = mpsc::channel();
    let fausse = fausse(move |demande| {
        envoi.send(demande.clone()).unwrap();
        Suite {
            apres: vec![(demande.numero as usize, un(r"D:\a"))],
            ..Suite::default()
        }
    });
    let client = client(&fausse);
    let reponse = client.chercher(
        "\"été\" !\"ガ\"",
        TriIpc::DateDecroissante,
        10_000,
        &|| true,
    );
    trouve(reponse, r"D:\a");
    let demande = demandes.recv().unwrap();
    assert_eq!(demande.texte, "\"été\" !\"ガ\"");
    assert_eq!((demande.tri, demande.limite), (14, 10_000));
    assert_eq!((demande.champs, demande.options), (0x154, 0));
    // Le même client sert encore, sous un autre numéro.
    trouve(chercher(&client), r"D:\a");
    assert_ne!(demandes.recv().unwrap().numero, demande.numero);
}

#[test]
fn une_reponse_donnee_pendant_l_envoi() {
    let fausse = fausse(|demande| Suite {
        pendant: vec![(demande.numero as usize, un(r"D:\a"))],
        ..Suite::default()
    });
    // Elle se prend sans redemander si elle sert encore : à l'appelant de le revoir avant de s'en servir.
    let demandes = std::cell::Cell::new(0);
    let continuer = || {
        demandes.set(demandes.get() + 1);
        true
    };
    let reponse = client(&fausse).chercher("a", TriIpc::Nom, 10, &continuer);
    trouve(reponse, r"D:\a");
    assert_eq!(demandes.get(), 1);
}

#[test]
fn une_reponse_d_un_autre_numero_est_ignoree() {
    let fausse = fausse(|demande| {
        let numero = demande.numero as usize;
        Suite {
            pendant: vec![(numero.wrapping_sub(1), un(r"D:\avant"))],
            // Le même sur 32 bits seulement : ce n'est pas lui.
            apres: vec![
                (numero | 1 << 32, un(r"D:\autre")),
                (0, Vec::new()),
                (numero, un(r"D:\juste")),
            ],
            ..Suite::default()
        }
    });
    trouve(chercher(&client(&fausse)), r"D:\juste");
}

#[test]
fn une_reponse_en_retard_n_est_pas_celle_de_la_requete_suivante() {
    let mut avant = None;
    let fausse = fausse(move |demande| {
        let numero = demande.numero as usize;
        let Some(avant) = avant.replace(numero) else {
            return Suite {
                refuse: true,
                ..Suite::default()
            };
        };
        Suite {
            apres: vec![(avant, un(r"D:\avant")), (numero, un(r"D:\juste"))],
            ..Suite::default()
        }
    });
    let client = client(&fausse);
    assert_eq!(chercher(&client), Err(Erreur::Refuse));
    trouve(chercher(&client), r"D:\juste");
}

#[test]
fn une_fenetre_muette() {
    let fausse = fausse(|_| Suite::default());
    let mut client = client(&fausse);
    client.delais.reponse = Duration::from_millis(40);
    assert_eq!(chercher(&client), Err(Erreur::Muet));
}

/// Cherche jusqu'à ce que la fausse fenêtre, qui le dit par `arrivee` et se fige, ait bien une requête :
/// son envoi dépasse son délai, court pour lui seul.
#[track_caller]
fn figer(client: &mut Client, arrivee: &mpsc::Receiver<()>) {
    client.delais.envoi = Duration::from_millis(40);
    let arrivee = (0..GARDE_FOU.as_secs()).any(|_| {
        // Le délai a pu passer avant même que la fausse fenêtre ne tourne : rien ne serait prouvé.
        assert_eq!(chercher(client), Err(Erreur::Muet));
        arrivee.recv_timeout(Duration::from_secs(1)).is_ok()
    });
    assert!(arrivee, "aucune requête n'est arrivée");
    client.delais.envoi = GARDE_FOU;
}

#[test]
fn une_fenetre_figee_pendant_l_envoi() {
    let (liberer, attendre) = mpsc::channel::<()>();
    let (dire, arrivee) = mpsc::channel();
    let fausse = fausse(move |_| {
        let _ = dire.send(());
        let _ = attendre.recv();
        Suite::default()
    });
    // Lâché avant la fausse fenêtre, qui attend son fil, même si l'essai échoue.
    let _liberer = liberer;
    figer(&mut client(&fausse), &arrivee);
}

#[test]
#[should_panic(expected = "la faute de l'essai")]
fn une_panique_de_la_fausse_fenetre_fait_echouer_l_essai() {
    let fausse = fausse(|_| panic!("la faute de l'essai"));
    // Son client n'attend pas une réponse qui ne viendra plus.
    assert!(chercher(&client(&fausse)).is_err());
}

#[test]
fn une_requete_refusee() {
    let fausse = fausse(|_| Suite {
        refuse: true,
        ..Suite::default()
    });
    assert_eq!(chercher(&client(&fausse)), Err(Erreur::Refuse));
}

#[test]
fn un_zero_dans_la_requete_n_en_coupe_pas_la_fin() {
    let (envoi, demandes) = mpsc::channel();
    let fausse = fausse(move |demande| {
        envoi.send(demande.clone()).unwrap();
        Suite::default()
    });
    let reponse = client(&fausse).chercher("a\0 !b", TriIpc::Nom, 10, &|| true);
    assert_eq!(reponse, Err(Erreur::Refuse));
    assert!(demandes.try_recv().is_err(), "rien n'est parti");
}

#[test]
fn une_reponse_illisible() {
    let fausse = fausse(|demande| Suite {
        apres: vec![(demande.numero as usize, vec![0; 7])],
        ..Suite::default()
    });
    assert_eq!(chercher(&client(&fausse)), Err(Erreur::Abime));
}

#[test]
fn une_recherche_annulee() {
    let partie = Arc::new(AtomicBool::new(false));
    let vue = Arc::clone(&partie);
    let fausse = fausse(move |_| {
        vue.store(true, Ordering::SeqCst);
        Suite::default()
    });
    let client = client(&fausse);
    let continuer = || !partie.load(Ordering::SeqCst);
    let reponse = client.chercher("a", TriIpc::Nom, 10, &continuer);
    assert_eq!(reponse, Err(Erreur::Annule));
    // Annulée d'avance, elle ne part pas.
    partie.store(false, Ordering::SeqCst);
    let reponse = client.chercher("a", TriIpc::Nom, 10, &|| false);
    assert_eq!(reponse, Err(Erreur::Annule));
    assert!(!partie.load(Ordering::SeqCst));
}

#[test]
fn everything_quitte_en_route() {
    let fausse = fausse(|_| Suite {
        disparait: true,
        ..Suite::default()
    });
    let client = client(&fausse);
    assert_eq!(client.etat(), EtatEverything::Pret);
    assert_eq!(chercher(&client), Err(Erreur::Absent));
    assert_eq!(client.etat(), EtatEverything::Absent);
    assert_eq!(chercher(&client), Err(Erreur::Absent));
}

#[test]
fn everything_lit_encore_son_index() {
    let fausse = Fausse::new(Reglages {
        charge: false,
        disques: "",
        repondre: Box::new(|_| panic!("aucune requête ne doit partir")),
    });
    let client = client(&fausse);
    assert_eq!(client.etat(), EtatEverything::Charge);
    assert_eq!(chercher(&client), Err(Erreur::EnChargement));
    // Son index peut encore changer : il ne dit rien d'un disque.
    assert_eq!(client.indexe('C'), Err(Erreur::EnChargement));
}

#[test]
fn les_disques_de_l_index() {
    let fausse = fausse(|_| Suite::default());
    let client = client(&fausse);
    for lettre in ['C', 'e'] {
        assert_eq!(client.indexe(lettre), Ok(true), "{lettre}");
    }
    for lettre in ['D', '1', 'é', '\\'] {
        assert_eq!(client.indexe(lettre), Ok(false), "{lettre}");
    }
    let absent = Client::pour_la_classe("Recif.FauxEverything.Aucun").unwrap();
    assert_eq!(absent.indexe('C'), Err(Erreur::Absent));
}
