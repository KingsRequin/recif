//! La vie du processus des PDF, avec un faux : un fil derrière de vrais tubes.

use std::io::{self, PipeWriter, Read, Write};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use super::super::atelier::{Atelier, Besoin, Delais, MEMOIRE_AU_PLUS};
use super::super::echange::servir;
use super::super::ouvert::{CHUTES_AU_PLUS, PdfOuvert};
use super::*;
use crate::processus::{Controle, Processus};

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);
const PATIENTS: Delais = Delais {
    pas: Duration::from_millis(1),
    grace: Duration::ZERO,
    reponse: GARDE_FOU,
    repos: GARDE_FOU,
};
const TAILLE: (u32, u32) = (60, 85);
/// Le code de fin d'un faux tombé : une violation d'accès.
const CODE: u32 = 0xC000_0005;

mod incidents;

/// Ce que fait un faux processus de ses demandes.
#[derive(Clone, Copy)]
enum Conduite {
    Vraie,
    /// Il ouvre, puis tombe à la première page.
    TombeAUnePage,
    /// Il ne répond à rien, et sa sortie reste ouverte même tué : comme un vrai que Windows ne
    /// finit pas, tenu par un partage absent.
    Coince,
    /// Il répond ces octets, et reste.
    Repond(&'static [u8]),
}

struct Faux {
    tue: AtomicBool,
    fini: AtomicBool,
    memoire: AtomicU64,
    /// Gardée ouverte par un processus coincé.
    sortie: Mutex<Option<PipeWriter>>,
}

impl Controle for Faux {
    fn numero(&self) -> u32 {
        0
    }
    fn tuer(&self) {
        // Fini plus tard, comme un vrai : quand son fil s'arrête.
        self.tue.store(true, Ordering::SeqCst);
    }

    fn fini(&self) -> bool {
        self.fini.load(Ordering::SeqCst)
    }

    fn code_de_fin(&self) -> Option<u32> {
        Some(CODE)
    }

    fn memoire(&self) -> Option<u64> {
        Some(self.memoire.load(Ordering::SeqCst))
    }
}

struct Essai {
    atelier: Arc<Atelier>,
    nes: Arc<Mutex<Vec<Arc<Faux>>>>,
    /// Un faux qui reçoit une demande qu'il ne servira pas.
    pris: Receiver<()>,
    /// Un faux qui finit : son entrée s'est fermée.
    finis: Receiver<()>,
    /// Ce qui se note au journal.
    notes: Receiver<String>,
}

/// Un atelier dont le énième processus se conduit comme la énième conduite ; la dernière reste.
fn atelier(conduites: &'static [Conduite], delais: Delais) -> Essai {
    let nes = Arc::new(Mutex::new(Vec::new()));
    let (prise, pris) = mpsc::channel();
    let (fin, finis) = mpsc::channel();
    let lancer = {
        let nes = Arc::clone(&nes);
        move || {
            let mut nes = nes.lock().unwrap();
            let conduite = conduites[nes.len().min(conduites.len() - 1)];
            let (demandes, entree) = io::pipe()?;
            let (sortie, reponses) = io::pipe()?;
            // Dès le lancement : l'essai peut la reprendre avant que le fil ait commencé.
            let coince = matches!(conduite, Conduite::Coince);
            let gardee = coince.then(|| reponses.try_clone()).transpose()?;
            let faux = Arc::new(Faux {
                tue: AtomicBool::new(false),
                fini: AtomicBool::new(false),
                memoire: AtomicU64::new(0),
                sortie: Mutex::new(gardee),
            });
            nes.push(Arc::clone(&faux));
            let (controle, prise, fin) = (Arc::clone(&faux), prise.clone(), fin.clone());
            thread::spawn(move || jouer(conduite, demandes, reponses, &faux, &prise, &fin));
            Ok(Processus {
                entree: Box::new(entree),
                sortie: Box::new(sortie),
                controle,
            })
        }
    };
    let (note, notes) = mpsc::channel();
    let noter = Box::new(move |texte: &str| {
        let _ = note.send(texte.to_owned());
    });
    Essai {
        atelier: Arc::new(Atelier::avec_delais(Box::new(lancer), noter, delais)),
        nes,
        pris,
        finis,
        notes,
    }
}

fn jouer(
    conduite: Conduite,
    mut demandes: impl Read,
    mut reponses: PipeWriter,
    faux: &Faux,
    prise: &Sender<()>,
    fin: &Sender<()>,
) {
    let mut premier = [0; 1];
    match conduite {
        Conduite::Vraie => servir(&mut demandes, reponses),
        Conduite::TombeAUnePage => {
            // Une demande d'ouverture commence par 1, celle d'une page par 2.
            servir(SansPage(&mut demandes), reponses);
        }
        Conduite::Coince => {
            let _ = demandes.read_exact(&mut premier);
            let _ = prise.send(());
        }
        Conduite::Repond(octets) => {
            let _ = demandes.read_exact(&mut premier);
            let _ = reponses.write_all(octets);
            let _ = io::copy(&mut demandes, &mut io::sink());
        }
    }
    faux.fini.store(true, Ordering::SeqCst);
    let _ = fin.send(());
}

/// Une entrée qui se ferme à la première demande de page.
struct SansPage<R>(R);

impl<R: Read> Read for SansPage<R> {
    fn read(&mut self, tampon: &mut [u8]) -> io::Result<usize> {
        let lus = self.0.read(tampon)?;
        // Récif écrit chaque demande d'un coup : son genre est en tête.
        Ok(if tampon[0] == 2 { 0 } else { lus })
    }
}

impl Essai {
    fn nes(&self) -> usize {
        self.nes.lock().unwrap().len()
    }

    fn tue(&self, rang: usize) -> bool {
        self.nes.lock().unwrap()[rang].tue.load(Ordering::SeqCst)
    }

    fn ouvrir(&self, chemin: &Path) -> Result<PdfOuvert, Echec> {
        self.atelier.ouvrir(chemin, &jeton())
    }

    fn page(&self, document: &PdfOuvert, numero: u32) -> Result<ImageRgba, Echec> {
        self.atelier.page(document, numero, TAILLE, &jeton())
    }
}

#[test]
fn un_seul_processus_sert_tous_les_pdf() {
    let essai = atelier(&[Conduite::Vraie], PATIENTS);
    assert_eq!(essai.nes(), 0, "rien avant le premier PDF");
    let (_com, _dossier, chemin) = ecrit(&pdf(&[PORTRAIT; 3], b"/Author (A)"));
    let premier = essai.ouvrir(&bilan()).unwrap();
    assert_eq!(
        (premier.tailles().len(), premier.titre()),
        (2, Some("Bilan 2026"))
    );
    let second = essai.ouvrir(&chemin).unwrap();
    assert_eq!((second.tailles().len(), second.auteur()), (3, Some("A")));
    // Une page de l'un puis de l'autre : il rouvre ce qu'il faut.
    for document in [&premier, &second, &premier] {
        let image = essai.page(document, 1).unwrap();
        assert_eq!((image.largeur, image.hauteur), TAILLE);
        assert_eq!(pixel(&image, 0, 0), BLANC);
    }
    let protege = essai.ouvrir(&donnee("protege.pdf"));
    assert_eq!(protege.unwrap_err(), Echec::Protege);
    assert_eq!(essai.nes(), 1);
}

#[test]
fn il_finit_quand_l_apercu_se_cache_et_renait_au_besoin() {
    let essai = atelier(&[Conduite::Vraie], PATIENTS);
    let document = essai.ouvrir(&bilan()).unwrap();
    essai.atelier.besoin(Besoin::Aucun);
    assert!(essai.tue(0));
    essai.finis.recv_timeout(GARDE_FOU).expect("il finit");
    // Une demande partie avant le cache n'en laisse pas un derrière elle.
    assert_eq!(essai.page(&document, 0).unwrap_err(), Echec::Annule);
    assert!(essai.tue(1));
    essai.finis.recv_timeout(GARDE_FOU).expect("lui aussi");
    essai.atelier.besoin(Besoin::Montre);
    assert!(essai.page(&document, 0).is_ok());
    assert_eq!(essai.nes(), 3);
    drop(essai.atelier);
    essai.finis.recv_timeout(GARDE_FOU).expect("avec l'aperçu");
}

#[test]
fn il_finit_un_moment_apres_le_dernier_pdf() {
    let presse = Delais {
        repos: Duration::from_millis(1),
        ..PATIENTS
    };
    let essai = atelier(&[Conduite::Vraie], presse);
    let document = essai.ouvrir(&bilan()).unwrap();
    // Un PDF montré le garde : rien ne compte son temps.
    assert_eq!(Besoin::Montre.sursis(presse.repos), None);
    essai.atelier.besoin(Besoin::Repos);
    essai.finis.recv_timeout(GARDE_FOU).expect("il finit seul");
    essai.atelier.besoin(Besoin::Montre);
    assert!(essai.page(&document, 0).is_ok(), "le suivant naît");
}

#[test]
fn il_reste_pour_le_pdf_suivant() {
    let essai = atelier(&[Conduite::Vraie], PATIENTS);
    essai.ouvrir(&bilan()).unwrap();
    essai.atelier.besoin(Besoin::Repos);
    essai.atelier.besoin(Besoin::Montre);
    essai.ouvrir(&bilan()).unwrap();
    assert_eq!(essai.nes(), 1);
}

#[test]
fn trop_gros_il_est_remplace_au_pdf_suivant() {
    let essai = atelier(&[Conduite::Vraie], PATIENTS);
    let pese = |rang: usize, octets| {
        essai.nes.lock().unwrap()[rang]
            .memoire
            .store(octets, Ordering::SeqCst);
    };
    let montre = essai.ouvrir(&bilan()).unwrap();
    pese(0, MEMOIRE_AU_PLUS);
    essai.ouvrir(&bilan()).unwrap();
    assert_eq!(essai.nes(), 1);
    pese(0, MEMOIRE_AU_PLUS + 1);
    essai.page(&montre, 0).unwrap();
    assert_eq!(essai.nes(), 1, "le document montré ne l'attend pas");
    essai.ouvrir(&bilan()).unwrap();
    assert_eq!(essai.nes(), 2);
    assert!(essai.tue(0));
    essai.finis.recv_timeout(GARDE_FOU).expect("il finit");
    essai.page(&montre, 1).unwrap();
    assert_eq!(essai.nes(), 2, "le nouveau sert aussi l'ancien document");
}

#[test]
fn une_chute_ne_coute_que_sa_page_et_ne_se_refait_pas() {
    let essai = atelier(&[Conduite::TombeAUnePage, Conduite::Vraie], PATIENTS);
    let document = essai.ouvrir(&bilan()).unwrap();
    assert_eq!(essai.page(&document, 0).unwrap_err(), Echec::Illisible);
    assert!(essai.page(&document, 1).is_ok(), "un autre sert la suite");
    assert_eq!(essai.nes(), 2);
    assert_eq!(essai.page(&document, 0).unwrap_err(), Echec::Illisible);
    assert_eq!(essai.nes(), 2, "la page fautive ne se redemande pas");
}

#[test]
fn un_document_qui_fait_tout_tomber_n_en_relance_plus() {
    let essai = atelier(&[Conduite::TombeAUnePage], PATIENTS);
    let (_com, _dossier, chemin) = ecrit(&pdf(&[PORTRAIT; 9], b""));
    let document = essai.ouvrir(&chemin).unwrap();
    for numero in 0..9 {
        let page = essai.page(&document, numero);
        assert_eq!(page.unwrap_err(), Echec::Illisible);
    }
    assert_eq!(essai.nes(), 3);
}

#[test]
fn un_processus_tombe_au_repos_ne_coute_rien() {
    let essai = atelier(&[Conduite::Vraie], PATIENTS);
    let document = essai.ouvrir(&bilan()).unwrap();
    essai.nes.lock().unwrap()[0]
        .fini
        .store(true, Ordering::SeqCst);
    assert!(essai.page(&document, 0).is_ok());
    assert_eq!(essai.nes(), 2);
}

#[test]
fn une_reponse_fausse_ou_tronquee_le_remplace() {
    let essai = atelier(
        &[
            Conduite::Repond(&[200]),
            Conduite::Repond(&[0; 21]),
            Conduite::Vraie,
        ],
        PATIENTS,
    );
    for rang in 0..2 {
        assert_eq!(essai.ouvrir(&bilan()).unwrap_err(), Echec::Illisible);
        assert!(essai.tue(rang));
    }
    assert!(essai.ouvrir(&bilan()).is_ok());
}

#[test]
fn le_sujet_change_pendant_qu_il_est_coince() {
    let essai = atelier(&[Conduite::Coince, Conduite::Vraie], PATIENTS);
    let courante = Arc::new(AtomicU64::new(1));
    let sujet = |n| Jeton::new(Arc::clone(&courante), n);
    let (atelier, premier) = (Arc::clone(&essai.atelier), sujet(1));
    let coincee = thread::spawn(move || atelier.ouvrir(&bilan(), &premier).unwrap_err());
    essai.pris.recv_timeout(GARDE_FOU).expect("il la prend");
    assert!(!essai.tue(0));
    courante.store(2, Ordering::Release);
    assert_eq!(coincee.join().unwrap(), Echec::Annule);
    assert!(essai.tue(0));
    assert!(essai.atelier.ouvrir(&bilan(), &sujet(2)).is_ok());
    assert_eq!(essai.nes(), 2);
}

#[test]
fn un_processus_qui_ne_repond_plus_est_remplace() {
    let presse = Delais {
        reponse: Duration::from_millis(1),
        ..PATIENTS
    };
    let essai = atelier(&[Conduite::Coince], presse);
    for rang in 0..2 {
        assert_eq!(essai.ouvrir(&bilan()).unwrap_err(), Echec::Illisible);
        assert!(essai.tue(rang));
    }
}

#[test]
fn une_page_sans_reponse_se_redemande() {
    // Ouvert par un autre atelier, patient : un PDF ouvert ne tient à aucun processus.
    let patient = atelier(&[Conduite::Vraie], PATIENTS);
    let document = patient.ouvrir(&bilan()).unwrap();
    let presse = Delais {
        reponse: Duration::from_millis(1),
        ..PATIENTS
    };
    let coince = atelier(&[Conduite::Coince], presse);
    // Plus de fois qu'il n'en faut de chutes pour condamner le document, sur la même page.
    let fois = CHUTES_AU_PLUS + 1;
    for _ in 0..fois {
        assert_eq!(coince.page(&document, 0).unwrap_err(), Echec::Illisible);
    }
    assert_eq!(coince.nes(), fois, "chaque demande a eu le sien");
    assert!(patient.page(&document, 0).is_ok(), "le partage est revenu");
}

#[test]
fn sans_processus_le_pdf_est_illisible() {
    let atelier = Atelier::nouveau(
        Box::new(|| Err(io::ErrorKind::NotFound.into())),
        Box::new(|_| ()),
    );
    let ouvert = atelier.ouvrir(&bilan(), &jeton());
    assert_eq!(ouvert.unwrap_err(), Echec::Illisible);
    assert_eq!(
        atelier.ouvrir(&bilan(), &perime()).unwrap_err(),
        Echec::Annule
    );
}
