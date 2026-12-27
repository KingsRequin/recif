mod etages;
mod file_d_attente;
mod mesures;
mod sans_everything;
mod tailles;

use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use recif_core::entree::attr;
use recif_core::famille::Famille;
use recif_core::tri::Colonne;
use recif_sys::essais::jonction;
use recif_sys::everything::fausse::{
    self, Demande, Fausse, GARDE_FOU, Reglages, Resultat, Suite, composer,
};
use recif_sys::everything::{Erreur, Trouve};

use super::conduite::{entree, interroger, tri_ipc};
use super::*;
use crate::ouvriers::nouvelle_generation;

/// Un ouvrier face à une fausse fenêtre d'Everything, à une horloge que l'essai fait avancer.
struct Banc {
    // Lâché avant la fausse fenêtre, qu'il interroge peut-être.
    ouvrier: Ouvrier,
    heure: Arc<Mutex<Instant>>,
    /// L'heure de chaque regard de l'ouvrier sur l'horloge.
    regards: Receiver<Instant>,
    /// Combien de clients ont été ouverts.
    clients: Arc<AtomicUsize>,
    /// Ce que l'ouvrier écrit au journal.
    incidents: Receiver<String>,
    requetes: Receiver<Demande>,
    envoi: Sender<Trouvailles>,
    recues: Receiver<Trouvailles>,
    classe: String,
    fausse: Option<Fausse>,
}

fn canonique(chemin: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(chemin)
}

impl Banc {
    fn nouveau(repondre: impl FnMut(&Demande) -> Suite + Send + 'static) -> Self {
        Self::avec(Some((true, "C")), canonique, repondre)
    }

    /// Everything a chargé son index ou non, et il a ces disques ; `None` : il ne tourne pas.
    fn avec(
        everything: Option<(bool, &'static str)>,
        chemin_reel: impl Fn(&Path) -> io::Result<PathBuf> + Send + Sync + 'static,
        repondre: impl FnMut(&Demande) -> Suite + Send + 'static,
    ) -> Self {
        Self::avec_ce_client(fausse::client, everything, chemin_reel, repondre)
    }

    fn avec_ce_client(
        client: fn(&str) -> io::Result<Client>,
        everything: Option<(bool, &'static str)>,
        chemin_reel: impl Fn(&Path) -> io::Result<PathBuf> + Send + Sync + 'static,
        mut repondre: impl FnMut(&Demande) -> Suite + Send + 'static,
    ) -> Self {
        let (dire, requetes) = mpsc::channel();
        let classe = fausse::nouvelle_classe();
        let fausse = everything.map(|(charge, disques)| {
            let reglages = Reglages {
                charge,
                disques,
                repondre: Box::new(move |demande| {
                    let _ = dire.send(demande.clone());
                    repondre(demande)
                }),
            };
            Fausse::sous_la_classe(classe.clone(), reglages)
        });
        let clients = Arc::<AtomicUsize>::default();
        let ouvrir = {
            let (classe, clients) = (classe.clone(), Arc::clone(&clients));
            move || {
                clients.fetch_add(1, Ordering::SeqCst);
                client(&classe)
            }
        };
        let heure = Arc::new(Mutex::new(Instant::now()));
        let (regarder, regards) = mpsc::channel();
        let maintenant = {
            let heure = Arc::clone(&heure);
            move || {
                let heure = *heure.lock().unwrap();
                if thread::current().name() == Some("recif-recherche") {
                    let _ = regarder.send(heure);
                }
                heure
            }
        };
        let (envoi, recues) = mpsc::channel();
        let (noter, incidents) = mpsc::channel();
        Self {
            ouvrier: Ouvrier::nouveau(Acces {
                ouvrir: Box::new(ouvrir),
                maintenant: Box::new(maintenant),
                chemin_reel: Box::new(chemin_reel),
                installe: Box::new(|| {
                    // Il lit le registre et le disque : jamais sur le fil qui sert tous les onglets.
                    assert_ne!(thread::current().name(), Some("recif-recherche"));
                    true
                }),
                signaler: Box::new(move |incident| {
                    let _ = noter.send(incident.to_string());
                }),
            }),
            heure,
            regards,
            clients,
            incidents,
            requetes,
            envoi,
            recues,
            classe,
            fausse,
        }
    }

    fn chercher(&self, demande: &DemandeRecherche) {
        let envoi = self.envoi.clone();
        let retour = move |trouvailles| {
            let _ = envoi.send(trouvailles);
        };
        self.ouvrier.chercher(demande.clone(), Arc::new(retour));
    }

    fn avancer(&self, millisecondes: u64) {
        *self.heure.lock().unwrap() += Duration::from_millis(millisecondes);
        self.ouvrier.0.reveil.notify_all();
    }

    /// Attend que l'ouvrier, une demande en file, ait vu l'heure : il l'a prise ou laissée. Vrai s'il
    /// l'a laissée.
    fn apres_un_regard(&self) -> bool {
        let heure = *self.heure.lock().unwrap();
        while self.regards.recv_timeout(GARDE_FOU).expect("un regard") != heure {}
        // L'ouvrier regarde et décide verrou tenu.
        self.ouvrier.0.etat().file.reste(heure).is_some()
    }

    /// Cherche, l'attente passée.
    fn chercher_aussitot(&self, demande: &DemandeRecherche) {
        self.chercher(demande);
        self.avancer(50);
    }

    #[track_caller]
    fn requete(&self) -> Demande {
        self.requetes.recv_timeout(GARDE_FOU).expect("une requête")
    }

    #[track_caller]
    fn recue(&self) -> Trouvailles {
        self.recues.recv_timeout(GARDE_FOU).expect("une réponse")
    }

    /// La réponse suivante, un étage : son endroit, son total, ses noms, et si c'est le dernier.
    #[track_caller]
    fn etage(&self, de: &DemandeRecherche) -> (Endroit, u32, Vec<String>, bool) {
        match self.recue() {
            Trouvailles::Etage {
                onglet,
                generation,
                endroit,
                total,
                entrees,
                finie,
            } => {
                assert_eq!((onglet, generation), (de.onglet, de.generation));
                let noms = entrees.iter().map(|e| e.nom.to_str().unwrap().to_owned());
                (endroit, total, noms.collect(), finie)
            }
            echec => panic!("{echec:?}"),
        }
    }

    /// La réponse suivante : pourquoi Everything ne répond pas.
    #[track_caller]
    fn sans(&self, de: &DemandeRecherche) -> Sans {
        match self.recue() {
            Trouvailles::Sans {
                onglet,
                generation,
                sans,
            } => {
                assert_eq!((onglet, generation), (de.onglet, de.generation));
                sans
            }
            autre => panic!("{autre:?}"),
        }
    }

    /// Les deux étages d'une recherche partout, sans autre réponse entre eux.
    #[track_caller]
    fn servie(&self, demande: &DemandeRecherche) {
        let (endroit, _, _, finie) = self.etage(demande);
        assert_eq!((endroit, finie), (Endroit::Courant, false));
        let (endroit, _, _, finie) = self.etage(demande);
        assert_eq!((endroit, finie), (Endroit::Technique, true));
    }

    /// L'ouvrier arrêté, aucune requête ni réponse n'est restée sans être lue.
    #[track_caller]
    fn rien_d_autre(self) {
        let Self {
            ouvrier,
            requetes,
            envoi,
            recues,
            ..
        } = self;
        drop((ouvrier, envoi));
        let autre = recues.recv_timeout(GARDE_FOU);
        assert_eq!(autre, Err(RecvTimeoutError::Disconnected));
        assert!(requetes.try_recv().is_err(), "une requête de trop");
    }
}

fn demande(onglet: u64, texte: &str) -> DemandeRecherche {
    let generation = nouvelle_generation();
    DemandeRecherche {
        onglet,
        fil: onglet,
        generation,
        insister: false,
        courante: Arc::new(AtomicU64::new(generation)),
        recherche: Recherche {
            texte: texte.into(),
            portee: Portee::Partout,
            ..Recherche::default()
        },
        dossier: None,
        voir_caches: false,
        tri: Tri::default(),
    }
}

fn fichier(chemin: &str) -> Resultat {
    Resultat {
        drapeaux: 0,
        chemin: chemin.encode_utf16().collect(),
        taille: 3,
        date: 0,
        attributs: 0x20,
    }
}

/// Rend `resultats`, la main rendue à l'ouvrier.
fn reponse(demande: &Demande, total: u32, resultats: &[Resultat]) -> Suite {
    Suite {
        apres: vec![(demande.numero as usize, composer(total, resultats))],
        ..Suite::default()
    }
}

fn vide(demande: &Demande) -> Suite {
    reponse(demande, 0, &[])
}

/// Everything ne veut pas de la requête, et n'y répond pas.
fn refus() -> Suite {
    Suite {
        refuse: true,
        ..Suite::default()
    }
}
