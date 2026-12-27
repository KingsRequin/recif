//! La file du service et ses ouvriers, avec un calcul injecté.

use super::*;
use std::iter;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const ATTENTE: Duration = Duration::from_secs(10);

fn demande(generation: u64, cle: u64, chemin: &str) -> DemandeImage {
    DemandeImage {
        generation,
        cle,
        chemin: PathBuf::from(chemin),
        genre: GenreImage::Vignette,
        taille_px: 16,
    }
}

fn vider(file: &mut File) -> Vec<(u64, u64, PathBuf)> {
    iter::from_fn(|| file.prendre())
        .map(|d| (d.generation, d.cle, d.chemin))
        .collect()
}

fn rang(generation: u64, cle: u64, chemin: &str) -> (u64, u64, PathBuf) {
    (generation, cle, PathBuf::from(chemin))
}

#[test]
fn file_generation_recente_d_abord_puis_derniere_demande() {
    let mut file = File::default();
    for (generation, cle) in [(1, 1), (2, 2), (1, 3), (3, 4), (2, 5)] {
        file.ajouter(demande(generation, cle, "x"));
    }
    assert_eq!(
        vider(&mut file),
        [
            rang(3, 4, "x"),
            rang(2, 5, "x"),
            rang(2, 2, "x"),
            rang(1, 3, "x"),
            rang(1, 1, "x"),
        ]
    );
    assert!(file.prendre().is_none());
}

#[test]
fn file_meme_cle_dans_une_generation_remplacee_par_la_plus_recente() {
    let mut file = File::default();
    file.ajouter(demande(1, 7, "ancien"));
    file.ajouter(demande(1, 8, "autre"));
    file.ajouter(demande(1, 7, "nouveau"));
    file.ajouter(demande(2, 7, "autre génération"));
    // La clé 7 n'est calculée qu'une fois, dans la génération la plus récente.
    assert_eq!(
        vider(&mut file),
        [rang(2, 7, "autre génération"), rang(1, 8, "autre")]
    );
    // Une fois sa réponse partie, la clé peut revenir.
    file.fini(7);
    file.ajouter(demande(1, 7, "encore"));
    assert_eq!(vider(&mut file), [rang(1, 7, "encore")]);
}

#[test]
fn file_oublier_avant_jette_les_vieilles_generations() {
    let mut file = File::default();
    for generation in 1..=4 {
        file.ajouter(demande(generation, generation, "x"));
    }
    file.oublier_avant(3);
    // Trop vieille : ignorée.
    file.ajouter(demande(2, 20, "x"));
    // Le plancher ne redescend pas.
    file.oublier_avant(1);
    file.ajouter(demande(1, 10, "x"));
    assert!(!file.attend_encore(2));
    assert!(file.attend_encore(3));
    assert_eq!(vider(&mut file), [rang(4, 4, "x"), rang(3, 3, "x")]);
}

#[test]
fn file_arretee_vide_et_refuse() {
    let mut file = File::default();
    file.ajouter(demande(1, 1, "x"));
    file.arreter();
    file.ajouter(demande(2, 2, "x"));
    assert!(file.prendre().is_none());
    assert!(!file.attend_encore(2));
}

/// Un service à un fil dont le calcul signale chaque clé reçue et retient la clé 1 jusqu'à
/// la libération ; les réponses arrivent sur `reponses`.
struct ServiceRetenu {
    service: ServiceImages,
    debuts: Receiver<u64>,
    reponses: Receiver<ReponseImage>,
    liberation: Sender<()>,
}

fn service_retenu() -> ServiceRetenu {
    let (debut, debuts) = mpsc::channel();
    let (liberation, attente) = mpsc::channel::<()>();
    let attente = Mutex::new(attente);
    let calcul: Arc<Calcul> = Arc::new(move |d: &DemandeImage| {
        let _ = debut.send(d.cle);
        if d.cle == 1 {
            let _ = attente.lock().unwrap().recv_timeout(ATTENTE);
        }
        None
    });
    let (envoi, reponses) = mpsc::channel();
    let service = ServiceImages::avec_calcul(
        1,
        calcul,
        Arc::new(move |r| {
            let _ = envoi.send(r);
        }),
    );
    ServiceRetenu {
        service,
        debuts,
        reponses,
        liberation,
    }
}

#[test]
fn paniques_du_calcul_et_du_rappel_signalees_le_fil_continue() {
    crate::incidents::signales();
    let calcul: Arc<Calcul> = Arc::new(|d: &DemandeImage| {
        if d.cle == 3 {
            panic!("calcul d'essai 4d1e");
        }
        None
    });
    let (envoi, reponses) = mpsc::channel();
    let service = ServiceImages::avec_calcul(
        1,
        calcul,
        Arc::new(move |r: ReponseImage| {
            let cle = r.cle;
            let _ = envoi.send(r);
            if cle == 4 {
                panic!("rappel d'essai 8b0f");
            }
        }),
    );
    service.demander(demande(1, 3, "x"));
    let reponse = reponses.recv_timeout(ATTENTE).unwrap();
    assert_eq!((reponse.cle, reponse.image), (3, None), "calcul sans image");
    service.demander(demande(1, 4, "x"));
    assert_eq!(reponses.recv_timeout(ATTENTE).unwrap().cle, 4);
    service.demander(demande(1, 5, "x"));
    assert_eq!(
        reponses.recv_timeout(ATTENTE).unwrap().cle,
        5,
        "le fil sert"
    );
    // La réponse 5 suit les signalements, faits sur le même fil.
    let signales = crate::incidents::signales();
    for attendu in [
        "Calcul d'une image : panique : calcul d'essai 4d1e",
        "Rappel des images : panique : rappel d'essai 8b0f",
    ] {
        assert!(signales.iter().any(|s| s == attendu), "{signales:?}");
    }
}

/// Attend que le service n'ait plus rien à faire : file vide et aucun calcul en cours. Une
/// réponse part avant que sa clé quitte les calculs : ensuite, plus rien n'arrive.
fn attendre_le_repos(service: &ServiceImages) {
    let limite = Instant::now() + ATTENTE;
    loop {
        {
            let file = service.partage.file();
            if file.generations.is_empty() && file.en_calcul.is_empty() {
                return;
            }
        }
        assert!(
            Instant::now() < limite,
            "le service ne s'arrête pas de calculer"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn une_generation_oubliee_n_est_jamais_rendue() {
    let s = service_retenu();
    s.service.demander(demande(2, 1, "x"));
    assert_eq!(s.debuts.recv_timeout(ATTENTE), Ok(1));
    for cle in 10..20 {
        s.service.demander(demande(1, cle, "x"));
    }
    s.service.oublier_avant(2);
    // Arrivée après l'oubli : ignorée aussi.
    s.service.demander(demande(1, 20, "x"));
    s.service.demander(demande(2, 99, "x"));
    s.liberation.send(()).unwrap();
    attendre_le_repos(&s.service);
    let rendues: Vec<(u64, u64)> = s
        .reponses
        .try_iter()
        .map(|r| (r.generation, r.cle))
        .collect();
    assert_eq!(rendues, [(2, 1), (2, 99)]);
    assert_eq!(s.debuts.try_iter().collect::<Vec<_>>(), [99]);
}

#[test]
fn image_oubliee_pendant_son_calcul_est_transmise_quand_meme() {
    // Sa clé désigne le fichier : l'image servira, et la refaire coûterait le même calcul.
    let s = service_retenu();
    s.service.demander(demande(1, 1, "x"));
    assert_eq!(s.debuts.recv_timeout(ATTENTE), Ok(1));
    s.service.oublier_avant(2);
    s.service.demander(demande(2, 2, "x"));
    s.liberation.send(()).unwrap();
    let reponses: Vec<(u64, u64)> = (0..2)
        .map(|_| s.reponses.recv_timeout(ATTENTE).unwrap())
        .map(|r| (r.generation, r.cle))
        .collect();
    assert_eq!(reponses, [(1, 1), (2, 2)]);
}

#[test]
fn cle_en_calcul_pas_redemandee_avant_sa_reponse() {
    let s = service_retenu();
    s.service.demander(demande(1, 1, "x"));
    assert_eq!(s.debuts.recv_timeout(ATTENTE), Ok(1));
    // Redemandée pendant son calcul, sous une autre génération : sa réponse viendra.
    s.service.oublier_avant(2);
    s.service.demander(demande(2, 1, "x"));
    s.service.demander(demande(2, 2, "x"));
    s.liberation.send(()).unwrap();
    assert_eq!(s.reponses.recv_timeout(ATTENTE).unwrap().cle, 1);
    assert_eq!(s.reponses.recv_timeout(ATTENTE).unwrap().cle, 2);
    assert_eq!(s.debuts.recv_timeout(ATTENTE), Ok(2));
    attendre_le_repos(&s.service);
    assert!(
        s.debuts.try_iter().next().is_none(),
        "la clé 1 n'est pas calculée deux fois"
    );
    // Sa réponse partie, elle peut être redemandée (fichier modifié, mémoire vidée).
    s.service.demander(demande(3, 1, "x"));
    assert_eq!(s.debuts.recv_timeout(ATTENTE), Ok(1));
    s.liberation.send(()).unwrap();
}

#[test]
fn file_cle_en_calcul_ignoree_jusqu_a_sa_fin() {
    let mut file = File::default();
    file.ajouter(demande(1, 7, "x"));
    assert_eq!(file.prendre().map(|d| d.cle), Some(7));
    file.ajouter(demande(2, 7, "x"));
    assert!(file.prendre().is_none());
    file.fini(7);
    file.ajouter(demande(2, 7, "x"));
    assert_eq!(file.prendre().map(|d| d.cle), Some(7));
}

#[test]
fn lacher_le_service_n_attend_pas_le_calcul_en_cours() {
    let s = service_retenu();
    s.service.demander(demande(1, 1, "x"));
    assert_eq!(s.debuts.recv_timeout(ATTENTE), Ok(1));
    s.service.demander(demande(1, 2, "x"));

    let avant = Instant::now();
    drop(s.service);
    // Attendre le calcul retenu prendrait ATTENTE.
    assert!(avant.elapsed() < ATTENTE / 2, "{:?}", avant.elapsed());

    s.liberation.send(()).unwrap();
    // Le fil finit son image sans la transmettre, ne prend pas la clé 2 et s'arrête : le
    // rappel et le calcul, qui tiennent les envois, sont lâchés avec lui.
    assert_eq!(
        s.reponses.recv_timeout(ATTENTE),
        Err(RecvTimeoutError::Disconnected)
    );
    assert_eq!(
        s.debuts.recv_timeout(ATTENTE),
        Err(RecvTimeoutError::Disconnected)
    );
}
