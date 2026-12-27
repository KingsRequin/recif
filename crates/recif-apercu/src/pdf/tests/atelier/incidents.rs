//! Ce qui se note au journal : la cause d'une panne, jamais le fichier, et sans rafale (R435).

use super::*;

impl Essai {
    /// Tout ce qui s'est noté. L'atelier s'en va et les coincés lâchent leur tube : le canal se
    /// ferme quand le dernier fil qui pouvait noter a fini, aucune note tardive ne manque.
    fn notes(self) -> Vec<String> {
        let Self {
            atelier,
            nes,
            notes,
            ..
        } = self;
        drop(atelier);
        for faux in nes.lock().unwrap().iter() {
            faux.sortie.lock().unwrap().take();
        }
        let debut = Instant::now();
        let mut toutes = Vec::new();
        loop {
            match notes.recv_timeout(GARDE_FOU.saturating_sub(debut.elapsed())) {
                Ok(note) => toutes.push(note),
                Err(RecvTimeoutError::Disconnected) => return toutes,
                Err(RecvTimeoutError::Timeout) => panic!("un fil tient encore le journal"),
            }
        }
    }

    /// Le processus `rang` finit sans qu'on lui demande rien.
    fn tombe_au_repos(&self, rang: usize) {
        self.nes.lock().unwrap()[rang]
            .fini
            .store(true, Ordering::SeqCst);
    }
}

#[test]
fn un_lancement_rate_se_note_une_fois_avec_sa_cause() {
    let (note, notes) = mpsc::channel();
    let atelier = Atelier::nouveau(
        Box::new(|| Err(io::Error::other("accès refusé"))),
        Box::new(move |texte| note.send(texte.to_owned()).unwrap()),
    );
    for _ in 0..3 {
        atelier.ouvrir(&bilan(), &jeton()).unwrap_err();
    }
    drop(atelier);
    let notes: Vec<String> = notes.iter().collect();
    assert_eq!(notes, ["Processus des PDF : lancement raté (accès refusé)"]);
}

#[test]
fn une_chute_se_note_avec_son_code_et_sans_rafale() {
    const CONDUITES: &[Conduite] = &[
        Conduite::TombeAUnePage,
        Conduite::TombeAUnePage,
        Conduite::Vraie,
        Conduite::Vraie,
        Conduite::Vraie,
    ];
    let essai = atelier(CONDUITES, PATIENTS);
    let (_com, _dossier, chemin) = ecrit(&pdf(&[PORTRAIT; 5], b""));
    let document = essai.ouvrir(&chemin).unwrap();
    // Deux chutes de suite, sans une réponse entre elles : une ligne.
    for numero in 0..2 {
        essai.page(&document, numero).unwrap_err();
    }
    // Il répond, puis tombe au repos, deux fois : deux nouvelles.
    for rang in 2..4 {
        essai.page(&document, 2).unwrap();
        essai.tombe_au_repos(rang);
    }
    essai.page(&document, 2).unwrap();
    let au_repos = "Processus des PDF : tombé au repos (code de fin 0xC0000005)";
    assert_eq!(
        essai.notes(),
        [
            "Processus des PDF : tombé pendant une demande (sortie fermée, code de fin 0xC0000005)",
            au_repos,
            au_repos,
        ]
    );
}

#[test]
fn une_reponse_fausse_se_note_sans_code() {
    let essai = atelier(&[Conduite::Repond(&[200])], PATIENTS);
    essai.ouvrir(&bilan()).unwrap_err();
    let notes = essai.notes();
    assert_eq!(
        notes,
        ["Processus des PDF : tombé pendant une demande (réponse fausse, sans code de fin)"]
    );
}

#[test]
fn un_processus_sans_reponse_se_note() {
    let presse = Delais {
        reponse: Duration::from_millis(1),
        ..PATIENTS
    };
    let essai = atelier(&[Conduite::Coince], presse);
    for _ in 0..3 {
        essai.ouvrir(&bilan()).unwrap_err();
    }
    assert_eq!(
        essai.notes(),
        ["Processus des PDF : sans réponse en 0.001 s, tué"]
    );
}

#[test]
fn ce_que_recif_arrete_ne_se_note_pas() {
    // Trop gros, puis abandonné par son sujet, puis arrêté avec l'aperçu.
    let essai = atelier(
        &[Conduite::Vraie, Conduite::Coince, Conduite::Vraie],
        PATIENTS,
    );
    essai.ouvrir(&bilan()).unwrap();
    essai.nes.lock().unwrap()[0]
        .memoire
        .store(MEMOIRE_AU_PLUS + 1, Ordering::SeqCst);
    let courante = Arc::new(AtomicU64::new(1));
    let (atelier, jeton) = (
        Arc::clone(&essai.atelier),
        Jeton::new(Arc::clone(&courante), 1),
    );
    let coincee = thread::spawn(move || atelier.ouvrir(&bilan(), &jeton).unwrap_err());
    essai.pris.recv_timeout(GARDE_FOU).expect("il la prend");
    courante.store(2, Ordering::Release);
    assert_eq!(coincee.join().unwrap(), Echec::Annule);
    essai.ouvrir(&bilan()).unwrap();
    assert_eq!(essai.nes(), 3);
    essai.atelier.besoin(Besoin::Aucun);
    assert_eq!(essai.notes(), [""; 0]);
}
