//! La vie du processus de la vidéo, avec un faux : un fil derrière de vrais tubes, sans mpv.

use std::io::{self, BufReader, PipeWriter, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::super::echange::{Nouvelle, Ordre, lire_ordre};
use super::super::poste::{Poste, Postes, Pouls};
use super::*;
use crate::processus::{Controle, Processus};

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);
const WID: isize = 77;
const NUMERO: u32 = 4242;

/// Le faux processus : tué, sa sortie se ferme.
struct Faux {
    sortie: Mutex<Option<PipeWriter>>,
    tue: AtomicBool,
}

impl Faux {
    fn dire(&self, octets: &[u8]) {
        if let Some(sortie) = &mut *self.sortie.lock().unwrap() {
            sortie.write_all(octets).unwrap();
        }
    }
}

impl Controle for Faux {
    fn numero(&self) -> u32 {
        NUMERO
    }
    fn tuer(&self) {
        self.tue.store(true, Ordering::SeqCst);
        self.sortie.lock().unwrap().take();
    }
    fn fini(&self) -> bool {
        self.sortie.lock().unwrap().is_none()
    }
    fn code_de_fin(&self) -> Option<u32> {
        Some(0xC000_0005)
    }
    fn memoire(&self) -> Option<u64> {
        None
    }
}

struct Banc {
    postes: Postes,
    /// Les processus nés.
    nes: Receiver<Arc<Faux>>,
    /// Les ordres qu'ils ont lus.
    ordres: Receiver<Ordre>,
    notes: Receiver<String>,
    recues: Receiver<Nouvelle>,
    envoi: Sender<Nouvelle>,
    figee: Arc<AtomicBool>,
}

fn banc() -> Banc {
    let (ne, nes) = mpsc::channel();
    let (lu, ordres) = mpsc::channel();
    let lancer = move || {
        let (demandes, entree) = io::pipe()?;
        let (sortie, reponses) = io::pipe()?;
        let faux = Arc::new(Faux {
            sortie: Mutex::new(Some(reponses)),
            tue: AtomicBool::new(false),
        });
        let lu = lu.clone();
        std::thread::spawn(move || {
            let mut demandes = BufReader::new(demandes);
            while let Ok(ordre) = lire_ordre(&mut demandes) {
                let _ = lu.send(ordre);
            }
        });
        let _ = ne.send(Arc::clone(&faux));
        Ok(Processus {
            entree: Box::new(entree),
            sortie: Box::new(sortie),
            controle: faux,
        })
    };
    avec(Box::new(lancer), nes, ordres)
}

fn avec(
    lancer: crate::processus::Lancer,
    nes: Receiver<Arc<Faux>>,
    ordres: Receiver<Ordre>,
) -> Banc {
    let (note, notes) = mpsc::channel();
    let (envoi, recues) = mpsc::channel();
    let figee = Arc::new(AtomicBool::new(false));
    let pouls = Pouls {
        pas: Duration::from_millis(1),
        repond: Box::new({
            let figee = Arc::clone(&figee);
            move |wid, processus| {
                assert_eq!((wid, processus), (WID, NUMERO));
                !figee.load(Ordering::SeqCst)
            }
        }),
    };
    let noter = Box::new(move |texte: &str| {
        let _ = note.send(texte.to_owned());
    });
    Banc {
        postes: Postes::avec_pouls(lancer, noter, pouls),
        nes,
        ordres,
        notes,
        recues,
        envoi,
        figee,
    }
}

impl Banc {
    fn ouvrir(&self) -> Poste {
        let envoi = self.envoi.clone();
        self.postes.ouvrir("#101113".into(), move |nouvelle| {
            let _ = envoi.send(nouvelle);
        })
    }

    fn ne(&self) -> Arc<Faux> {
        self.nes.recv_timeout(GARDE_FOU).expect("il naît")
    }

    #[track_caller]
    fn recue(&self) -> Nouvelle {
        self.recues.recv_timeout(GARDE_FOU).expect("une nouvelle")
    }

    fn notes(&self) -> Vec<String> {
        self.notes.try_iter().collect()
    }
}

fn charger(wid: Option<isize>) -> Ordre {
    Ordre::Charger {
        chargement: 1,
        chemin: r"C:\a.mp4".into(),
        wid,
    }
}

fn pret() -> Nouvelle {
    Nouvelle::Dit {
        chargement: 1,
        evenement: EvenementLecteur::Pret,
    }
}

#[test]
fn les_ordres_partent_et_les_nouvelles_reviennent() {
    let banc = banc();
    let poste = banc.ouvrir();
    // Avant même qu'il soit né.
    poste.ordonner(charger(Some(WID)));
    poste.ordonner(Ordre::Son(true));
    let faux = banc.ne();
    for attendu in [
        Ordre::Fond("#101113".into()),
        charger(Some(WID)),
        Ordre::Son(true),
    ] {
        assert_eq!(banc.ordres.recv_timeout(GARDE_FOU).unwrap(), attendu);
    }
    faux.dire(&Nouvelle::Note("un détail".into()).en_octets());
    faux.dire(&pret().en_octets());
    assert_eq!(banc.recue(), pret(), "la note va au journal seul");
    assert_eq!(banc.notes(), ["Lecteur vidéo : un détail"]);
}

#[test]
fn lache_il_est_tue_puis_dit_sa_fin() {
    let banc = banc();
    let poste = banc.ouvrir();
    let faux = banc.ne();
    drop(poste);
    assert_eq!(banc.recue(), Nouvelle::Fini);
    assert!(faux.tue.load(Ordering::SeqCst));
    assert!(banc.notes().is_empty(), "voulu : rien à dire");
}

#[test]
fn lache_avant_de_naitre_il_ne_se_lance_pas_ou_finit() {
    let banc = banc();
    for _ in 0..50 {
        drop(banc.ouvrir());
        assert_eq!(banc.recue(), Nouvelle::Fini);
    }
    assert!(banc.nes.try_iter().all(|f| f.tue.load(Ordering::SeqCst)));
}

#[test]
fn tombe_il_le_dit_avec_sa_cause() {
    let banc = banc();
    let _poste = banc.ouvrir();
    banc.ne().sortie.lock().unwrap().take();
    assert_eq!(banc.recue(), Nouvelle::Fini);
    let cause = "tombé pendant une demande (sortie fermée, code de fin 0xC0000005)";
    assert_eq!(banc.notes(), [format!("Lecteur vidéo : {cause}")]);
}

#[test]
fn des_octets_faux_le_font_tuer() {
    let banc = banc();
    let _poste = banc.ouvrir();
    let faux = banc.ne();
    faux.dire(&[99]);
    assert_eq!(banc.recue(), Nouvelle::Fini);
    assert!(faux.tue.load(Ordering::SeqCst));
    let cause = "tombé pendant une demande (réponse fausse, sans code de fin)";
    assert_eq!(banc.notes(), [format!("Lecteur vidéo : {cause}")]);
}

#[test]
fn un_affichage_fige_se_tue() {
    let banc = banc();
    banc.figee.store(true, Ordering::SeqCst);
    let poste = banc.ouvrir();
    let faux = banc.ne();
    // Un son n'a pas de fenêtre à tâter.
    poste.ordonner(charger(None));
    faux.dire(&pret().en_octets());
    assert_eq!(banc.recue(), pret());
    assert!(!faux.tue.load(Ordering::SeqCst));
    poste.ordonner(charger(Some(WID)));
    assert_eq!(banc.recue(), Nouvelle::Fini);
    assert!(faux.tue.load(Ordering::SeqCst));
    // Écrite après l'avoir tué, elle peut suivre sa fin.
    let note = banc.notes.recv_timeout(GARDE_FOU).unwrap();
    assert_eq!(note, "Lecteur vidéo : affichage figé, tué");
}

#[test]
fn un_lancement_rate_se_dit_une_fois() {
    let essais = Arc::new(AtomicUsize::new(0));
    let lancer = {
        let essais = Arc::clone(&essais);
        Box::new(move || {
            essais.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("accès refusé"))
        })
    };
    let banc = avec(lancer, mpsc::channel().1, mpsc::channel().1);
    for _ in 0..3 {
        let _poste = banc.ouvrir();
        assert_eq!(banc.recue(), Nouvelle::Fini);
    }
    assert_eq!(essais.load(Ordering::SeqCst), 3);
    assert_eq!(
        banc.notes(),
        ["Lecteur vidéo : lancement raté (accès refusé)"]
    );
}

/// L'autre bout, le vrai : sans DLL, il le dit, dit pourquoi, et sert encore.
#[test]
fn sans_dll_le_processus_repond_absent() {
    let dossier = tempfile::tempdir().unwrap();
    let absente = dossier.path().join(NOM_DE_LA_DLL);
    let demandes: Vec<u8> = [
        Ordre::Fond("#101113".into()),
        charger(None),
        Ordre::Son(true),
        charger(Some(WID)),
    ]
    .iter()
    .flat_map(Ordre::en_octets)
    .collect();
    let (mut sortie, reponses) = io::pipe().unwrap();
    servir(&absente, None, false, demandes.as_slice(), reponses);
    for _ in 0..2 {
        let note = super::super::echange::lire_nouvelle(&mut sortie).unwrap();
        assert!(
            matches!(&note, Nouvelle::Note(n) if n.contains("126")),
            "{note:?}"
        );
        assert_eq!(
            super::super::echange::lire_nouvelle(&mut sortie).unwrap(),
            Nouvelle::Dit {
                chargement: 1,
                evenement: EvenementLecteur::Absent
            }
        );
    }
}

#[test]
fn le_dossier_des_nuanceurs_se_cree() {
    use super::super::service::preparer;
    let dossier = tempfile::tempdir().unwrap();
    let cache = dossier.path().join(r"Recif\nuanceurs");
    for _ in 0..2 {
        assert_eq!(preparer(&cache), Ok(cache.as_path()));
        assert!(cache.is_dir());
    }
    // Un fichier tient sa place : mpv s'en passera, et le journal le dit sans chemin.
    let fichier = dossier.path().join("obstacle");
    std::fs::write(&fichier, b"").unwrap();
    let cause = preparer(&fichier.join("nuanceurs")).unwrap_err();
    assert!(!cause.contains("obstacle"), "{cause}");
}

/// Un fichier de `mio` Mio dans `dossier`, sans rien écrire.
fn lourd(dossier: &Path, nom: &str, mio: u64) -> std::path::PathBuf {
    let chemin = dossier.join(nom);
    let fichier = std::fs::File::create(&chemin).unwrap();
    fichier.set_len(mio << 20).unwrap();
    chemin
}

#[test]
fn les_nuanceurs_trop_lourds_se_vident() {
    use super::super::service::preparer;
    let dossier = tempfile::tempdir().unwrap();
    let cache = dossier.path();
    // Sous la limite, tout reste.
    let gardes = [lourd(cache, "a", 1), lourd(cache, "b", 1)];
    assert_eq!(preparer(cache), Ok(cache));
    assert!(gardes.iter().all(|f| f.exists()));
    // Au-delà, tout part, sauf un fichier tenu par un autre mpv, qui ne gêne pas la vidéo.
    let tenu = lourd(cache, "c", 7);
    let prise = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&tenu)
        .unwrap();
    assert_eq!(preparer(cache), Ok(cache));
    assert!(gardes.iter().all(|f| !f.exists()) && tenu.exists());
    drop(prise);
}

#[test]
fn vider_les_nuanceurs_ne_suit_pas_un_lien() {
    use super::super::service::preparer;
    let dossier = tempfile::tempdir().unwrap();
    let ailleurs = dossier.path().join("ailleurs");
    std::fs::create_dir(&ailleurs).unwrap();
    let lourd = lourd(&ailleurs, "a", 20);
    let lien = dossier.path().join("nuanceurs");
    recif_sys::essais::jonction(&lien, &ailleurs);
    assert_eq!(preparer(&lien), Ok(lien.as_path()));
    assert!(lourd.exists());
}
