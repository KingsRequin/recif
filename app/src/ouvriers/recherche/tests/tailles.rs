//! La taille des sous-dossiers : ce qui se demande, ce qui se rend, et la recherche qui passe d'abord.

use super::*;
use crate::ouvriers::recherche::tailles::{DemandeTailles, Tailles};

struct Mesures {
    banc: Banc,
    envoi: Sender<Tailles>,
    recues: Receiver<Tailles>,
}

impl Mesures {
    fn nouvelles(banc: Banc) -> Self {
        let (envoi, recues) = mpsc::channel();
        Self {
            banc,
            envoi,
            recues,
        }
    }

    fn mesurer(&self, demande: &DemandeTailles) {
        let envoi = self.envoi.clone();
        let retour = move |tailles| {
            let _ = envoi.send(tailles);
        };
        self.banc.ouvrier.mesurer(demande.clone(), Arc::new(retour));
    }

    #[track_caller]
    fn recues(&self, de: &DemandeTailles) -> Vec<(String, u64)> {
        let recues = self.recues.recv_timeout(GARDE_FOU).expect("une réponse");
        assert_eq!(recues.generation, de.generation);
        let mut tailles: Vec<_> = (recues.tailles.into_iter())
            .map(|(nom, taille)| (nom.into_string().unwrap(), taille))
            .collect();
        tailles.sort();
        tailles
    }

    /// L'ouvrier arrêté, rien n'est resté sans être lu.
    #[track_caller]
    fn rien_d_autre(self) {
        self.banc.rien_d_autre();
        assert!(self.recues.try_recv().is_err(), "des tailles de trop");
    }
}

fn tel_quel(chemin: &Path) -> io::Result<PathBuf> {
    Ok(chemin.to_path_buf())
}

fn banc(repondre: impl FnMut(&Demande) -> Suite + Send + 'static) -> Mesures {
    Mesures::nouvelles(Banc::avec(Some((true, "C")), tel_quel, repondre))
}

fn mesure(numero: u64, dossier: &str) -> DemandeTailles {
    let generation = nouvelle_generation();
    DemandeTailles {
        numero: 100 + numero,
        generation,
        courante: Arc::new(AtomicU64::new(generation)),
        dossier: dossier.into(),
        insister: false,
    }
}

fn dossier(chemin: &str, taille: i64) -> Resultat {
    Resultat {
        drapeaux: 1,
        taille,
        attributs: 0x10,
        ..fichier(chemin)
    }
}

fn est_des_tailles(demande: &Demande) -> bool {
    demande.texte.starts_with("folder: ")
}

#[test]
fn les_sous_dossiers_directs_par_leur_nom() {
    let chemin_reel = |chemin: &Path| {
        assert_eq!(chemin, Path::new(r"C:\lien"));
        Ok(PathBuf::from(r"\\?\C:\Vrai"))
    };
    let resultats = [
        dossier(r"C:\VRAI\Été", 5000),
        dossier(r"C:\Vrai\vide", 0),
        dossier(r"C:\Vrai", 9000),
        dossier(r"C:\Vrai\a\b", 70),
        fichier(r"C:\Vrai\fichier"),
    ];
    let repondre = move |demande: &Demande| reponse(demande, 5, &resultats);
    let m = Mesures::nouvelles(Banc::avec(Some((true, "C")), chemin_reel, repondre));
    let demande = mesure(1, r"C:\lien");
    m.mesurer(&demande);
    assert_eq!(
        m.recues(&demande),
        [("vide".into(), 0), ("Été".into(), 5000)]
    );
    let requete = m.banc.requete().texte;
    assert_eq!(
        requete,
        r#"folder: diacritics:"C:\Vrai\*" !diacritics:"C:\Vrai\*\*""#
    );
    m.rien_d_autre();
}

/// Aucune taille, et rien ne se demande : la réponse vient quand même, vide.
#[test]
fn sans_everything_ou_hors_de_son_index_aucune_taille() {
    for (everything, dossier) in [
        (None, r"C:\a"),
        (Some((false, "C")), r"C:\a"),
        (Some((true, "C")), r"D:\a"),
        (Some((true, "C")), r"\\serveur\partage"),
        (Some((true, "C")), r"C:\$Recycle.Bin\S-1-5"),
    ] {
        let m = Mesures::nouvelles(Banc::avec(everything, tel_quel, vide));
        let demande = mesure(1, dossier);
        m.mesurer(&demande);
        assert_eq!(m.recues(&demande), [], "{dossier}");
        m.rien_d_autre();
    }
    let illisible = |_: &Path| Err(io::Error::other("illisible"));
    let m = Mesures::nouvelles(Banc::avec(Some((true, "C")), illisible, vide));
    let demande = mesure(1, r"C:\a");
    m.mesurer(&demande);
    assert_eq!(m.recues(&demande), []);
    m.rien_d_autre();
}

/// Une frappe pendant une demande de tailles : la recherche est servie, les tailles reprennent ensuite.
#[test]
fn une_frappe_passe_devant_et_les_tailles_reprennent() {
    let mut coupee = true;
    let m = banc(move |demande| {
        if est_des_tailles(demande) {
            if std::mem::take(&mut coupee) {
                return Suite::default();
            }
            return reponse(demande, 1, &[dossier(r"C:\a\b", 12)]);
        }
        vide(demande)
    });
    let demande_des_tailles = mesure(1, r"C:\a");
    m.mesurer(&demande_des_tailles);
    assert!(est_des_tailles(&m.banc.requete()));
    let frappe = demande(1, "photos");
    m.banc.chercher_aussitot(&frappe);
    m.banc.servie(&frappe);
    for _ in 0..2 {
        assert!(m.banc.requete().texte.starts_with(r#""photos""#));
    }
    assert_eq!(m.recues(&demande_des_tailles), [("b".into(), 12)]);
    assert!(est_des_tailles(&m.banc.requete()));
    m.rien_d_autre();
}

/// Tant qu'une frappe se repose, les tailles attendent avec elle : elle n'aura rien à couper.
#[test]
fn les_tailles_attendent_la_frappe_qui_se_repose() {
    let m = banc(vide);
    let frappe = demande(1, "photos");
    m.banc.chercher(&frappe);
    let demande_des_tailles = mesure(1, r"C:\a");
    m.mesurer(&demande_des_tailles);
    m.banc.avancer(49);
    assert!(m.banc.apres_un_regard(), "la frappe se repose encore");
    m.banc.avancer(1);
    m.banc.servie(&frappe);
    assert_eq!(m.recues(&demande_des_tailles), []);
    for debut in [r#""photos""#, r#""photos""#, "folder: "] {
        let texte = m.banc.requete().texte;
        assert!(texte.starts_with(debut), "{texte}");
    }
    m.rien_d_autre();
}

/// Une par panneau, la dernière ; fermé, il ne reçoit rien, et son dossier ne se demande pas.
#[test]
fn seule_la_derniere_demande_d_un_panneau_compte() {
    let mut premiere = true;
    let m = banc(move |demande| {
        if std::mem::take(&mut premiere) {
            return Suite::default();
        }
        vide(demande)
    });
    let avant = mesure(1, r"C:\avant");
    m.mesurer(&avant);
    assert!(m.banc.requete().texte.contains("avant"));
    let ferme = mesure(2, r"C:\ferme");
    ferme.courante.store(0, Ordering::Relaxed);
    m.mesurer(&ferme);
    let apres = DemandeTailles {
        numero: avant.numero,
        ..mesure(1, r"C:\apres")
    };
    m.mesurer(&apres);
    assert_eq!(m.recues(&apres), []);
    assert!(m.banc.requete().texte.contains("apres"));
    m.rien_d_autre();
}

/// Sans client pour lui parler, il n'est pas rouvert à chaque dossier : chaque échec s'écrit au journal.
#[test]
fn un_client_impossible_se_retient_comme_le_silence() {
    let m = Mesures::nouvelles(Banc::avec_ce_client(
        |_| Err(io::Error::other("panne voulue")),
        None,
        tel_quel,
        vide,
    ));
    let mesurer = |demande: DemandeTailles| {
        m.mesurer(&demande);
        assert_eq!(m.recues(&demande), []);
        m.banc.clients.load(Ordering::SeqCst)
    };
    assert_eq!(mesurer(mesure(1, r"C:\a")), 1);
    assert_eq!(mesurer(mesure(1, r"C:\b")), 1);
    let insistante = DemandeTailles {
        insister: true,
        ..mesure(1, r"C:\b")
    };
    assert_eq!(mesurer(insistante), 2);
    m.banc.avancer(10_000);
    assert_eq!(mesurer(mesure(1, r"C:\a")), 3);
    m.rien_d_autre();
}

/// Un Everything muet n'est pas redemandé avant 10 s ; ce silence ne coûte rien à la recherche.
#[test]
fn le_silence_se_retient_sans_faire_taire_la_recherche() {
    let m = Mesures::nouvelles(Banc::avec_ce_client(
        fausse::client_presse,
        Some((true, "C")),
        tel_quel,
        |demande| match est_des_tailles(demande) {
            true => Suite::default(),
            false => Suite {
                pendant: vide(demande).apres,
                ..Suite::default()
            },
        },
    ));
    let demander = || {
        let demande = mesure(1, r"C:\a");
        m.mesurer(&demande);
        assert_eq!(m.recues(&demande), []);
    };
    demander();
    assert!(est_des_tailles(&m.banc.requete()));
    demander();
    let frappe = demande(1, "photos");
    m.banc.chercher_aussitot(&frappe);
    m.banc.servie(&frappe);
    for _ in 0..2 {
        assert!(m.banc.requete().texte.starts_with(r#""photos""#));
    }
    m.banc.avancer(10_000);
    demander();
    assert!(est_des_tailles(&m.banc.requete()));
    m.rien_d_autre();
}
