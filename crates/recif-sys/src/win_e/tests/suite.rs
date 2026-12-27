use std::io;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use super::super::boucle::{Minuterie, Signal};
use super::super::rappel::Etat;
use super::super::suite::{Demandes, FILET_MS, Suite};
use super::super::{Numero, Ordre};
use super::{Fait, Faux};
use crate::incidents::signales;

/// Un garde-fou contre un blocage, jamais une mesure.
const ATTENTE: Duration = Duration::from_secs(10);
const FILET: Signal = Signal::Sonnerie(Minuterie::Filet);
const FILET_ENTIER: Fait = Fait::Arme(Minuterie::Filet, FILET_MS);

/// Les demandes reçues, et les ouvertures de l'Explorateur.
struct Recu {
    demandes: Arc<Mutex<Vec<Numero>>>,
    explorateur: mpsc::Receiver<()>,
}

impl Recu {
    fn demandes(&self) -> Vec<Numero> {
        std::mem::take(&mut self.demandes.lock().unwrap())
    }
}

fn demandes(ordre: Ordre) -> (Demandes, Recu) {
    let recues = Arc::new(Mutex::new(Vec::new()));
    let (ouvrir, explorateur) = mpsc::channel();
    let demandes = Demandes {
        ordre,
        demander: Box::new({
            let recues = Arc::clone(&recues);
            move |n| recues.lock().unwrap().push(n)
        }),
        explorateur: Arc::new(move || ouvrir.send(()).unwrap()),
    };
    let recu = Recu {
        demandes: recues,
        explorateur,
    };
    (demandes, recu)
}

/// Des demandes et des Explorateurs notés dans le journal du clavier, à leur rang.
fn notees(ordre: Ordre, faux: &Faux) -> Demandes {
    let (a, b) = (Arc::clone(&faux.faits), Arc::clone(&faux.faits));
    Demandes {
        ordre,
        demander: Box::new(move |n| a.lock().unwrap().push(Fait::Demande(n))),
        explorateur: Arc::new(move || b.lock().unwrap().push(Fait::Explorateur)),
    }
}

fn poser<'a>(etat: &'a Etat, faux: &'a Faux, d: Demandes) -> io::Result<Suite<'a, Faux>> {
    Suite::poser(etat, faux, d, mpsc::channel().0)
}

fn avancer(faux: &Faux, ms: u32) {
    faux.heure.set(faux.heure.get().wrapping_add(ms));
}

#[test]
fn un_win_e_envoie_la_touche_neutre_et_la_demande() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (d, recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    suite.traiter(Signal::WinE);
    assert_eq!(faux.faits(), [Fait::Pose, FILET_ENTIER, Fait::Neutre]);
    let premiere = recu.demandes();
    assert_eq!(premiere.len(), 1);
    suite.traiter(Signal::WinE);
    assert_ne!(recu.demandes(), premiere, "chaque demande a son numéro");
}

#[test]
fn l_ordre_de_la_touche_neutre_et_de_la_demande_se_choisit() {
    for ordre in [Ordre::NeutrePuisDemande, Ordre::DemandePuisNeutre] {
        let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
        let mut suite = poser(&etat, &faux, notees(ordre, &faux)).unwrap();
        faux.faits();
        suite.traiter(Signal::WinE);
        let mut attendus = [FILET_ENTIER, Fait::Neutre, Fait::Demande(Numero(1))];
        if ordre == Ordre::DemandePuisNeutre {
            attendus.swap(1, 2);
        }
        assert_eq!(faux.faits(), attendus, "{ordre:?}");
    }
}

#[test]
fn la_fin_ouvre_l_explorateur_pour_une_demande_sans_fenetre() {
    for panique in [false, true] {
        let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
        let d = notees(Ordre::NeutrePuisDemande, &faux);
        let issue = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut suite = poser(&etat, &faux, d).unwrap();
            // Deux demandes, un seul Explorateur : c'est la fin de l'écoute, pas le filet.
            suite.traiter(Signal::WinE);
            suite.traiter(Signal::WinE);
            faux.faits();
            assert!(!panique, "bogue 8a61");
        }));
        assert_eq!(issue.is_err(), panique);
        // Le clavier est rendu d'abord : ouvrir peut durer.
        assert_eq!(faux.faits(), [Fait::Retrait, Fait::Explorateur]);
    }
}

#[test]
fn la_fin_apres_la_fenetre_n_ouvre_rien() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let d = notees(Ordre::NeutrePuisDemande, &faux);
    let mut suite = poser(&etat, &faux, d).unwrap();
    suite.traiter(Signal::WinE);
    suite.traiter(Signal::Montree(Numero(1)));
    faux.faits();
    drop(suite);
    assert_eq!(faux.faits(), [Fait::Retrait]);
}

/// Le crochet voit encore des touches jusqu'à son retrait, après la demande de fin.
#[test]
fn la_fin_sert_ce_qui_est_arrive_avant_le_retrait() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let suite = poser(&etat, &faux, notees(Ordre::NeutrePuisDemande, &faux)).unwrap();
    faux.restants.borrow_mut().push_back(Signal::WinE);
    faux.faits();
    drop(suite);
    let attendus = [Fait::Retrait, Fait::Neutre, Fait::Explorateur];
    assert_eq!(faux.faits(), attendus);

    let mut suite = poser(&etat, &faux, notees(Ordre::NeutrePuisDemande, &faux)).unwrap();
    suite.traiter(Signal::WinE);
    let montree = Signal::Montree(Numero(1));
    faux.restants.borrow_mut().push_back(montree);
    faux.faits();
    drop(suite);
    assert_eq!(faux.faits(), [Fait::Retrait]);
}

#[test]
fn sans_minuterie_l_explorateur_s_ouvre_tout_de_suite() {
    signales();
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (d, recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    faux.faits();
    faux.armer_echoue.set(true);
    suite.traiter(Signal::WinE);
    recu.explorateur.recv_timeout(ATTENTE).unwrap();
    assert_eq!(recu.demandes(), [], "pas de fenêtre en plus");
    assert_eq!(faux.faits(), [Fait::Neutre], "Démarrer reste fermé");
    assert!(signales().iter().any(|t| t.contains("minuterie")));
    // Le Win+E suivant repart de zéro.
    faux.armer_echoue.set(false);
    suite.traiter(Signal::WinE);
    assert_eq!(recu.demandes().len(), 1);
    assert_eq!(faux.faits(), [FILET_ENTIER, Fait::Neutre]);
    // Le filet sonne trop tôt et ne peut pas être armé de nouveau.
    faux.armer_echoue.set(true);
    suite.traiter(FILET);
    recu.explorateur.recv_timeout(ATTENTE).unwrap();
    drop(suite);
    assert!(recu.explorateur.recv_timeout(ATTENTE).is_err());
}

#[test]
fn sans_fenetre_l_explorateur_s_ouvre_une_fois() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    // L'horloge repart de zéro pendant l'attente.
    faux.heure.set(u32::MAX - 300);
    let (d, recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    suite.traiter(Signal::WinE);
    faux.faits();
    // Une minuterie peut sonner un rien trop tôt.
    avancer(&faux, FILET_MS - 3);
    suite.traiter(FILET);
    assert_eq!(faux.faits(), [Fait::Arme(Minuterie::Filet, 3)]);
    avancer(&faux, 3);
    suite.traiter(FILET);
    recu.explorateur.recv_timeout(ATTENTE).unwrap();
    assert_eq!(faux.faits(), [], "plus rien à attendre");
    // La fenêtre arrive trop tard : elle ne change plus rien.
    suite.traiter(Signal::Montree(recu.demandes()[0]));
    suite.traiter(FILET);
    drop(suite);
    // L'autre bout du canal est lâché avec la suite : rien d'autre n'est venu.
    assert!(recu.explorateur.recv_timeout(ATTENTE).is_err());
}

#[test]
fn une_fenetre_montree_retient_l_explorateur() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (d, recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    suite.traiter(Signal::WinE);
    faux.faits();
    suite.traiter(Signal::Montree(recu.demandes()[0]));
    assert_eq!(faux.faits(), [Fait::Desarme(Minuterie::Filet)]);
    avancer(&faux, 2 * FILET_MS);
    suite.traiter(FILET);
    drop(suite);
    assert!(recu.explorateur.recv_timeout(ATTENTE).is_err());
}

/// Trois Win+E rapprochés, dont le deuxième seul a sa fenêtre : deux Explorateurs, chacun à son heure.
#[test]
fn chaque_win_e_a_son_filet() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (d, recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    for _ in 0..3 {
        suite.traiter(Signal::WinE);
        avancer(&faux, 100);
    }
    let armees = faux.faits().iter().filter(|f| **f == FILET_ENTIER).count();
    assert_eq!(armees, 1, "la première demande sonne la première");
    suite.traiter(Signal::Montree(recu.demandes()[1]));
    assert_eq!(faux.faits(), []);
    avancer(&faux, FILET_MS - 300);
    suite.traiter(FILET);
    recu.explorateur.recv_timeout(ATTENTE).unwrap();
    assert_eq!(faux.faits(), [Fait::Arme(Minuterie::Filet, 200)]);
    avancer(&faux, 200);
    suite.traiter(FILET);
    recu.explorateur.recv_timeout(ATTENTE).unwrap();
    drop(suite);
    assert!(recu.explorateur.recv_timeout(ATTENTE).is_err());
}

#[test]
fn une_demande_qui_panique_laisse_agir_le_filet() {
    signales();
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (mut d, recu) = demandes(Ordre::DemandePuisNeutre);
    d.demander = Box::new(|_| panic!("bogue 8a52"));
    let mut suite = poser(&etat, &faux, d).unwrap();
    suite.traiter(Signal::WinE);
    assert!(faux.faits().contains(&Fait::Neutre));
    assert!(signales().iter().any(|t| t.contains("bogue 8a52")));
    avancer(&faux, FILET_MS);
    suite.traiter(FILET);
    recu.explorateur.recv_timeout(ATTENTE).unwrap();
}

#[test]
fn la_releve_retire_puis_pose() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (d, _recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    etat.releve.set(true);
    faux.faits();
    suite.traiter(Signal::Relever);
    assert_eq!(faux.faits(), [Fait::Retrait, Fait::Pose]);
    assert!(!etat.releve.get(), "un autre retard pourra en demander une");
}

/// Entre le retrait et la pose, un relâchement passerait sans être vu : la relève attend celui du E avalé.
#[test]
fn la_releve_attend_le_relachement_d_un_e_avale() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (d, _recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    etat.avale.set(true);
    faux.faits();
    suite.traiter(Signal::Relever);
    assert_eq!(faux.faits(), []);
    assert!(etat.releve.get());
    // Si ce relâchement ne vient jamais, crochet retiré par Windows, l'oubli la fait repartir.
    suite.traiter(Signal::Sonnerie(Minuterie::Oubli));
    assert!(!etat.avale.get());
    let faits = faux.faits();
    assert!(faits.contains(&Fait::Poste(Signal::Relever)), "{faits:?}");
    suite.traiter(Signal::Relever);
    assert_eq!(faux.faits(), [Fait::Retrait, Fait::Pose]);
}

#[test]
fn une_releve_refusee_se_dit_et_se_retente() {
    signales();
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (d, _recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    faux.faits();
    faux.pose_echoue.set(true);
    suite.traiter(Signal::Relever);
    assert_eq!(faux.faits(), [Fait::Retrait]);
    assert!(signales().iter().any(|t| t.contains("crochet refusé")));
    faux.pose_echoue.set(false);
    suite.traiter(Signal::Relever);
    assert_eq!(faux.faits(), [Fait::Pose]);
}

#[test]
fn un_rappel_en_panne_perd_son_crochet_jusqu_a_la_releve() {
    signales();
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let (d, _recu) = demandes(Ordre::NeutrePuisDemande);
    let mut suite = poser(&etat, &faux, d).unwrap();
    faux.faits();
    etat.en_panne.set(true);
    suite.traiter(Signal::Panne);
    assert_eq!(faux.faits(), [Fait::Retrait]);
    assert!(signales().iter().any(|t| t.contains("Win+E")));
    suite.traiter(Signal::Relever);
    assert_eq!(faux.faits(), [Fait::Pose]);
    assert!(!etat.en_panne.get());
}

#[test]
fn la_fin_retire_le_crochet_meme_sur_une_panique() {
    for panique in [false, true] {
        let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
        let (d, _recu) = demandes(Ordre::NeutrePuisDemande);
        let issue = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _suite = poser(&etat, &faux, d).unwrap();
            assert!(!panique, "bogue 8a99");
        }));
        assert_eq!(issue.is_err(), panique);
        assert_eq!(faux.faits(), [Fait::Pose, Fait::Retrait]);
    }
}
