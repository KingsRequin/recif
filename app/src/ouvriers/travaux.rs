//! Quelques fils qui vivent autant que leur demandeur (les comptes des dossiers et les noms des
//! types de la liste, les lectures de l'aperçu), servis par une file que chaque nouvelle demande
//! remplace. Les demandes qui ne sont plus voulues (lignes sorties de la vue, autre sélection)
//! s'en vont ainsi avant d'être faites.

use std::collections::HashSet;
use std::hash::Hash;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use crate::incidents::signaler;

pub struct Travaux<T> {
    partage: Arc<Partage<T>>,
}

struct Partage<T> {
    etat: Mutex<Etat<T>>,
    reveil: Condvar,
}

struct Etat<T> {
    /// Les demandes voulues ; la dernière est servie d'abord.
    file: Vec<T>,
    /// Les demandes prises par un fil, jusqu'à ce que leur réponse soit reçue.
    en_cours: HashSet<T>,
    arret: bool,
}

impl<T: Clone + Eq + Hash + Send + 'static> Travaux<T> {
    /// Lance `fils` fils nommés `nom`, qui font `travail` pour chaque demande (et rapportent
    /// eux-mêmes le résultat). Un fil qui ne peut pas naître est signalé ; les autres servent.
    pub fn lancer(nom: &str, fils: usize, travail: impl Fn(T) + Send + Sync + 'static) -> Self {
        let partage = Arc::new(Partage {
            etat: Mutex::new(Etat {
                file: Vec::new(),
                en_cours: HashSet::new(),
                arret: false,
            }),
            reveil: Condvar::new(),
        });
        let travail = Arc::new(travail);
        for _ in 0..fils.max(1) {
            let partage = Arc::clone(&partage);
            let travail = Arc::clone(&travail);
            if let Err(e) = super::lancer(nom, move || servir(&partage, &*travail)) {
                signaler(format_args!("Un fil {nom} n'a pas pu naître : {e}"));
            }
        }
        Self { partage }
    }

    /// Les demandes voulues maintenant, la dernière servie d'abord : elles remplacent celles
    /// qui attendaient. Une demande déjà prise par un fil n'est pas refaite.
    pub fn remplacer(&self, mut voulues: Vec<T>) {
        let mut etat = self.partage.etat();
        voulues.retain(|d| !etat.en_cours.contains(d));
        etat.file = voulues;
        drop(etat);
        self.partage.reveil.notify_all();
    }

    /// La réponse de `demande` est arrivée : elle pourra être redemandée.
    pub fn recu(&self, demande: &T) {
        self.partage.etat().en_cours.remove(demande);
    }

    /// Vrai si une demande prise par un fil, dont la réponse n'est pas reçue, vérifie `critere`.
    pub fn en_cours(&self, critere: impl Fn(&T) -> bool) -> bool {
        self.partage.etat().en_cours.iter().any(critere)
    }

    /// Les demandes en file, puis celles qu'un fil a prises et dont la réponse n'est pas reçue.
    pub fn attendues(&self) -> Vec<T> {
        let etat = self.partage.etat();
        etat.file.iter().chain(&etat.en_cours).cloned().collect()
    }

    /// Vrai si aucune demande n'attend ni n'attend sa réponse.
    pub fn au_repos(&self) -> bool {
        let etat = self.partage.etat();
        etat.file.is_empty() && etat.en_cours.is_empty()
    }
}

impl<T> Drop for Travaux<T> {
    /// Les fils finissent la demande en cours, puis s'arrêtent.
    fn drop(&mut self) {
        let mut etat = self.partage.etat();
        etat.arret = true;
        etat.file.clear();
        drop(etat);
        self.partage.reveil.notify_all();
    }
}

impl<T> Partage<T> {
    fn etat(&self) -> MutexGuard<'_, Etat<T>> {
        // Rien ne panique verrou tenu (le travail se fait sans lui) : un verrou empoisonné reste
        // utilisable.
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// La boucle d'un fil : prend la dernière demande, la fait, recommence ; s'arrête avec les
/// travaux.
fn servir<T: Clone + Eq + Hash>(partage: &Partage<T>, travail: &dyn Fn(T)) {
    loop {
        let demande = {
            let mut etat = partage.etat();
            loop {
                if etat.arret {
                    return;
                }
                if let Some(demande) = etat.file.pop() {
                    etat.en_cours.insert(demande.clone());
                    break demande;
                }
                etat = partage
                    .reveil
                    .wait(etat)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        // Un travail qui panique ne rapporte rien : sa demande redevient possible, et le fil
        // reste au service des suivantes.
        let garde = demande.clone();
        if catch_unwind(AssertUnwindSafe(|| travail(demande))).is_err() {
            partage.etat().en_cours.remove(&garde);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::time::Duration;

    /// Contre un blocage seulement : aucune attente ne compte sur le temps qui passe.
    const GARDE_FOU: Duration = Duration::from_secs(30);

    /// Un fil dont chaque travail s'inscrit au relevé, annonce son début, attend le feu vert du
    /// test, puis annonce sa fin.
    struct AuPas {
        travaux: Travaux<u32>,
        debuts: Receiver<u32>,
        fins: Receiver<u32>,
        feu: Sender<()>,
        releve: Arc<Mutex<Vec<u32>>>,
    }

    impl AuPas {
        fn new() -> Self {
            let (debut, debuts) = mpsc::channel();
            let (fin, fins) = mpsc::channel();
            let (feu, feux) = mpsc::channel::<()>();
            let feux = Mutex::new(feux);
            let releve = Arc::new(Mutex::new(Vec::new()));
            let inscrire = Arc::clone(&releve);
            let travaux = Travaux::lancer("recif-essai", 1, move |n| {
                inscrire.lock().unwrap().push(n);
                debut.send(n).unwrap();
                let _ = feux.lock().unwrap().recv();
                let _ = fin.send(n);
            });
            Self {
                travaux,
                debuts,
                fins,
                feu,
                releve,
            }
        }

        /// La demande que le fil vient de prendre.
        fn debut(&self) -> u32 {
            self.debuts
                .recv_timeout(GARDE_FOU)
                .expect("le fil prend une demande")
        }

        /// Lâche la demande en cours et attend sa fin : rend la demande finie.
        fn lacher(&self) -> u32 {
            self.feu.send(()).unwrap();
            self.fins.recv_timeout(GARDE_FOU).expect("la demande finit")
        }

        /// Lâche la demande en cours et rend sa réponse aux travaux.
        fn repondre(&self) -> u32 {
            let finie = self.lacher();
            self.travaux.recu(&finie);
            finie
        }

        /// Le relevé des demandes faites, lu au repos : plus rien n'attend en file ni sa
        /// réponse, aucune autre ne peut donc commencer.
        fn releve_au_repos(&self) -> Vec<u32> {
            assert!(self.travaux.au_repos(), "les travaux sont au repos");
            self.releve.lock().unwrap().clone()
        }
    }

    #[test]
    fn sert_la_derniere_demande_d_abord() {
        let pas = AuPas::new();
        pas.travaux.remplacer(vec![1]);
        assert_eq!(pas.debut(), 1);
        pas.travaux.remplacer(vec![2, 3, 4]);
        for attendu in [4, 3, 2] {
            pas.repondre();
            assert_eq!(pas.debut(), attendu);
        }
        pas.repondre();
        assert_eq!(pas.releve_au_repos(), [1, 4, 3, 2]);
    }

    #[test]
    fn remplacer_oublie_ce_qui_n_est_plus_voulu() {
        let pas = AuPas::new();
        pas.travaux.remplacer(vec![1]);
        assert_eq!(pas.debut(), 1);
        pas.travaux.remplacer(vec![2, 3]);
        pas.travaux.remplacer(vec![5]);
        pas.repondre();
        assert_eq!(pas.debut(), 5);
        pas.repondre();
        assert_eq!(pas.releve_au_repos(), [1, 5]);
    }

    #[test]
    fn une_demande_en_cours_n_est_pas_refaite_avant_sa_reponse() {
        let pas = AuPas::new();
        pas.travaux.remplacer(vec![1]);
        assert_eq!(pas.debut(), 1);
        // 1 en dernier : refaite, elle passerait avant 2.
        pas.travaux.remplacer(vec![2, 1]);
        assert_eq!(pas.lacher(), 1, "finie, sa réponse pas encore reçue");
        assert_eq!(pas.debut(), 2);
        pas.repondre();
        pas.travaux.recu(&1);
        assert_eq!(pas.releve_au_repos(), [1, 2]);
        // Sa réponse reçue, elle peut revenir.
        pas.travaux.remplacer(vec![1]);
        assert_eq!(pas.debut(), 1);
        pas.repondre();
        assert_eq!(pas.releve_au_repos(), [1, 2, 1]);
    }

    #[test]
    fn un_travail_qui_panique_ne_bloque_ni_le_fil_ni_sa_demande() {
        let (debut, debuts) = mpsc::channel();
        let travaux = Travaux::lancer("recif-essai", 1, move |n: u32| {
            debut.send(n).unwrap();
            assert!(n != 1, "panique voulue");
        });
        let suivant = || debuts.recv_timeout(GARDE_FOU).expect("le fil sert encore");
        travaux.remplacer(vec![1]);
        assert_eq!(suivant(), 1);
        travaux.remplacer(vec![2]);
        assert_eq!(suivant(), 2);
        // Sans réponse, la demande qui a paniqué peut être refaite.
        travaux.remplacer(vec![1]);
        assert_eq!(suivant(), 1);
    }

    #[test]
    fn au_repos_jusqu_a_la_reponse_recue() {
        let pas = AuPas::new();
        assert!(pas.travaux.au_repos());
        pas.travaux.remplacer(vec![1, 2]);
        assert!(!pas.travaux.au_repos(), "deux demandes en file");
        assert_eq!(pas.debut(), 2);
        assert_eq!(pas.travaux.attendues(), [1, 2], "en file, puis prise");
        assert_eq!(pas.lacher(), 2);
        assert_eq!(pas.debut(), 1);
        assert_eq!(pas.lacher(), 1);
        // Faites, mais leurs réponses pas encore reçues par le fil de l'interface.
        assert!(!pas.travaux.au_repos());
        pas.travaux.recu(&2);
        assert!(!pas.travaux.au_repos());
        pas.travaux.recu(&1);
        assert_eq!(pas.releve_au_repos(), [2, 1]);
        // Une file remplacée par rien n'attend plus : 3 ne sera jamais faite.
        pas.travaux.remplacer(vec![3, 4]);
        assert_eq!(pas.debut(), 4);
        pas.travaux.remplacer(Vec::new());
        pas.travaux.recu(&4);
        assert!(pas.travaux.au_repos());
        assert_eq!(pas.lacher(), 4);
        assert_eq!(pas.releve_au_repos(), [2, 1, 4]);
    }

    #[test]
    fn lacher_les_travaux_arrete_leurs_fils() {
        let AuPas {
            travaux,
            debuts,
            feu,
            releve,
            ..
        } = AuPas::new();
        travaux.remplacer(vec![1, 2]);
        assert_eq!(debuts.recv_timeout(GARDE_FOU), Ok(2));
        drop(travaux);
        feu.send(()).unwrap();
        // Le fil arrêté lâche son travail, et avec lui l'annonce des débuts : 1 n'a pas été
        // prise.
        assert_eq!(
            debuts.recv_timeout(GARDE_FOU),
            Err(RecvTimeoutError::Disconnected)
        );
        assert_eq!(*releve.lock().unwrap(), [2]);
    }
}
