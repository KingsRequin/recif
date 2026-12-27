//! Des disques qui répondent, et un qui se tait : les essais disent eux-mêmes quand le délai est passé.

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use super::*;

/// Garde-fou : un essai bloqué échoue.
const GARDE_FOU: Duration = Duration::from_secs(30);
/// Toutes les réponses arrivent à temps.
const SANS_DELAI: usize = usize::MAX;

/// `Z:` se tait tant que l'essai ne le réveille pas ; ailleurs, rien n'existe.
struct Banc {
    volumes: Arc<Volumes>,
    lire: Lire<Relu>,
    /// Les chemins de `Z:` demandés à Windows.
    commences: Receiver<PathBuf>,
    reveil: Sender<()>,
}

fn banc() -> Banc {
    let (commence, commences) = mpsc::channel();
    let (reveil, attente) = mpsc::channel();
    let attente = Mutex::new(attente);
    Banc {
        volumes: Arc::default(),
        lire: Arc::new(move |chemin| {
            if chemin.starts_with(r"Z:\") {
                let _ = commence.send(chemin.to_path_buf());
                let _ = attente.lock().unwrap().recv();
            }
            Relu::Absent
        }),
        commences,
        reveil,
    }
}

impl Banc {
    fn relire(&self, chemins: &[&str]) -> Receiver<Vec<Relu>> {
        self.relire_en(chemins, SANS_DELAI).0
    }

    /// Relit ces chemins ; après `avant_le_delai` réponses, le délai passe quand l'essai le dit.
    fn relire_en(
        &self,
        chemins: &[&str],
        avant_le_delai: usize,
    ) -> (Receiver<Vec<Relu>>, Sender<()>) {
        let (passe, delai) = mpsc::channel();
        let (envoi, reception) = mpsc::channel();
        let retour = Arc::new(move |relus| envoi.send(relus).unwrap_or_default());
        let mut reste = avant_le_delai;
        let prochain = move |lus: &Receiver<Lu<Relu>>| {
            if reste == 0 {
                let _ = delai.recv();
                return None;
            }
            reste -= 1;
            lus.recv().ok()
        };
        let chemins = chemins.iter().map(PathBuf::from).collect();
        let illisible = Relu::Illisible;
        relire_en_fond(
            &self.volumes,
            chemins,
            &self.lire,
            illisible,
            prochain,
            retour,
        );
        (reception, passe)
    }

    fn commence(&self) {
        self.commences.recv_timeout(GARDE_FOU).expect("Z: se lit");
    }

    /// Attend que plus aucun fil ne lise `Z:`.
    fn attendre_la_fin(&self) {
        let limite = Instant::now() + GARDE_FOU;
        while self.volumes.lecteurs(Path::new(r"Z:\")) > 0 {
            assert!(Instant::now() < limite, "un fil de Z: ne finit pas");
            std::thread::yield_now();
        }
    }
}

#[test]
fn un_disque_muet_ne_retient_ni_les_autres_ni_la_suite() {
    let b = banc();
    let (relus, delai) = b.relire_en(&[r"Z:\a", r"C:\b", r"Z:\c", r"C:\d"], 2);
    b.commence();
    delai.send(()).unwrap();
    let attendu = [Relu::Illisible, Relu::Absent, Relu::Illisible, Relu::Absent];
    assert_eq!(
        relus.recv_timeout(GARDE_FOU).expect("le délai passé"),
        attendu
    );
    // Son fil est encore coincé : `Z:` ne se redemande pas, et n'attend plus de délai.
    for _ in 0..20 {
        let relus = b.relire(&[r"Z:\a", r"C:\b"]);
        let attendu = [Relu::Illisible, Relu::Absent];
        assert_eq!(relus.recv_timeout(GARDE_FOU).expect("aussitôt"), attendu);
    }
    assert!(b.commences.try_recv().is_err());
    assert_eq!(b.volumes.lecteurs(Path::new(r"Z:\")), 1);
    // Il se réveille : sa réponse tardive n'est pour personne, et il ne lit pas la suite.
    b.reveil.send(()).unwrap();
    b.attendre_la_fin();
    assert!(relus.try_recv().is_err(), "une seule réponse");
    assert!(
        b.commences.try_recv().is_err(),
        "« c » n'intéresse plus personne"
    );
    // Il se relit de nouveau, quelle que soit la casse de sa lettre.
    b.reveil.send(()).unwrap();
    let relus = b.relire(&[r"z:\a"]);
    assert_eq!(relus.recv_timeout(GARDE_FOU).unwrap(), [Relu::Absent]);
}

/// `C:` a tout dit avant le délai, mais son fil n'a pas encore rendu sa place : lui reste attendu, `Z:` non.
#[test]
fn un_disque_qui_a_repondu_n_est_pas_dit_muet() {
    let mut b = banc();
    let (laisse, retenu) = mpsc::channel::<()>();
    let retenu = Mutex::new(retenu);
    let lire = b.lire.clone();
    b.lire = Arc::new(move |chemin| {
        if chemin.starts_with(r"C:\") {
            let _ = retenu.lock().unwrap().recv();
        }
        lire(chemin)
    });
    let (relus, delai) = b.relire_en(&[r"Z:\a", r"C:\b"], 1);
    // Tant que l'essai tient les disques, aucun fil ne rend sa place.
    let ouverts = b.volumes.ouverts();
    laisse.send(()).unwrap();
    delai.send(()).unwrap();
    let attendu = [Relu::Illisible, Relu::Absent];
    assert_eq!(relus.recv_timeout(GARDE_FOU).unwrap(), attendu);
    let attendues = |chemin: &str| -> Vec<bool> {
        let disque = &ouverts[&volume_de(Path::new(chemin))];
        disque.en_cours.iter().map(|lue| lue.encore()).collect()
    };
    let vues = [r"C:\", r"Z:\"].map(attendues);
    // Lâchés avant de juger : un échec ne doit retenir aucun fil.
    drop(ouverts);
    b.reveil.send(()).unwrap();
    assert_eq!(vues, [[true], [false]]);
}

/// Un projet qui mène à un partage éteint : ses fiches se vérifient encore, et les opérations du même disque se
/// relisent.
#[test]
fn un_regard_bloque_laisse_passer_une_verification_du_meme_disque() {
    let t = tempfile::tempdir().unwrap();
    // Sous cette forme, ce disque n'est qu'à cet essai.
    let dossier = PathBuf::from(format!(r"\\?\{}", t.path().display()));
    let (commence, commences) = mpsc::channel();
    let (reveil, attente) = mpsc::channel::<()>();
    let attente = Mutex::new(attente);
    let lire: Lire<Option<Projet>> = Arc::new(move |_| {
        let _ = commence.send(());
        let _ = attente.lock().unwrap().recv();
        None
    });
    let (envoi, vus) = mpsc::channel();
    let rendre = Arc::new(move |vus| envoi.send(vus).unwrap_or_default());
    let delai_passe = move |_: &Receiver<Lu<Option<Projet>>>| {
        commences.recv_timeout(GARDE_FOU).expect("il se lit");
        None
    };
    let un = vec![dossier.clone()];
    relire_en_fond(
        &REGARDS,
        un.clone(),
        &lire,
        None,
        delai_passe,
        rendre.clone(),
    );
    assert_eq!(vus.recv_timeout(GARDE_FOU).unwrap(), [None]);
    // Les regards de ce disque attendent qu'il se réveille.
    Exterieur::Reel.regarder_les_projets(un.clone(), rendre);
    assert_eq!(vus.recv_timeout(GARDE_FOU).unwrap(), [None]);

    let (envoi, relus) = mpsc::channel();
    let rendre = Arc::new(move |relus| envoi.send(relus).unwrap_or_default());
    Exterieur::Reel.relire(un, rendre);
    let relus: Vec<Relu> = relus.recv_timeout(GARDE_FOU).unwrap();
    assert!(matches!(relus[..], [Relu::La(_)]), "{relus:?}");
    drop(reveil);
}

/// Avant même la fin du premier délai, les fils d'un disque ont une limite ; ce qui vient ensuite attend l'un
/// d'eux.
#[test]
fn les_fils_d_un_disque_ne_s_accumulent_pas() {
    let b = banc();
    let mut attentes: Vec<_> = (0..LECTEURS_AU_PLUS)
        .map(|_| b.relire(&[r"Z:\a"]))
        .collect();
    for _ in &attentes {
        b.commence();
    }
    attentes.extend((0..3).map(|_| b.relire(&[r"Z:\b"])));
    assert_eq!(b.volumes.lecteurs(Path::new(r"Z:\")), LECTEURS_AU_PLUS);
    for _ in &attentes {
        b.reveil.send(()).unwrap();
    }
    for attente in attentes {
        assert_eq!(attente.recv_timeout(GARDE_FOU).unwrap(), [Relu::Absent]);
    }
}

/// Ce qui réveillerait un disque ne se lit pas du tout ; le reste se lit.
#[test]
fn ce_qui_dort_n_est_pas_touche() {
    let touches = Arc::new(Mutex::new(Vec::new()));
    let lire = {
        let touches = Arc::clone(&touches);
        si_rien_ne_dort(
            |c| !c.starts_with(r"C:\dort"),
            move |c| {
                touches.lock().unwrap().push(c.to_path_buf());
                Relu::Absent
            },
        )
    };
    assert_eq!(lire(Path::new(r"C:\dort\a.txt")), Relu::Illisible);
    assert_eq!(lire(Path::new(r"C:\ici\a.txt")), Relu::Absent);
    assert_eq!(*touches.lock().unwrap(), [Path::new(r"C:\ici\a.txt")]);
}

/// Le vrai chemin, de bout en bout : un disque qui tourne répond, un partage n'est pas demandé.
#[test]
fn la_vraie_relecture_sans_reveil() {
    let tmp = tempfile::tempdir().unwrap();
    let present = tmp.path().join("présent.txt");
    std::fs::write(&present, "ici").unwrap();
    let relire = |chemins: Vec<PathBuf>| {
        let (envoi, reception) = mpsc::channel();
        let retour = Arc::new(move |relus| envoi.send(relus).unwrap_or_default());
        Exterieur::Reel.relire_sans_reveiller(chemins, retour);
        reception.recv_timeout(GARDE_FOU).unwrap()
    };
    let relus = relire(vec![present, tmp.path().join("absent.txt")]);
    assert!(
        matches!(&relus[..], [Relu::La(lu), Relu::Absent] if lu.taille == 3),
        "{relus:?}"
    );
    let partage = PathBuf::from(r"\\essai-recif\p\a.txt");
    assert_eq!(relire(vec![partage]), [Relu::Illisible]);
    // Présent, un dossier fait compter ce qu'il contient : une jonction ne l'est que si sa cible répond.
    let (ici, ailleurs) = (tmp.path().join("ici"), tmp.path().join("ailleurs"));
    std::fs::create_dir(tmp.path().join("cible")).unwrap();
    recif_sys::essais::jonction(&ici, &tmp.path().join("cible"));
    recif_sys::essais::jonction(&ailleurs, Path::new(r"Q:\essai-recif"));
    let relus = relire(vec![ici, ailleurs]);
    assert!(
        matches!(&relus[..], [Relu::La(lu), Relu::Illisible] if lu.est_dossier),
        "{relus:?}"
    );
}

/// Le délai passe avant qu'un lecteur se libère : illisible, et plus personne ne le lira.
#[test]
fn ce_qui_attend_un_lecteur_garde_son_delai() {
    let b = banc();
    let occupes: Vec<_> = (0..LECTEURS_AU_PLUS)
        .map(|_| b.relire(&[r"Z:\a"]))
        .collect();
    for _ in &occupes {
        b.commence();
    }
    let (relus, delai) = b.relire_en(&[r"Z:\b"], 0);
    assert!(relus.try_recv().is_err(), "il attend");
    delai.send(()).unwrap();
    assert_eq!(relus.recv_timeout(GARDE_FOU).unwrap(), [Relu::Illisible]);
    for _ in &occupes {
        b.reveil.send(()).unwrap();
    }
    for occupe in occupes {
        assert_eq!(occupe.recv_timeout(GARDE_FOU).unwrap(), [Relu::Absent]);
    }
    b.attendre_la_fin();
    assert!(b.commences.try_recv().is_err(), "lu pour personne");
}
