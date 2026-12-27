//! La conduite, avec des processus qui notent ce qu'on leur demande : ni mpv, ni fil, ni fenêtre.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use recif_apercu::video::EvenementLecteur::{
    self, Absent, Erreur, Libere, PremiereImage, Pret, RienALire,
};
use recif_apercu::video::ModeLecture::{self, Son, Video};

use super::conduite::{Commandes, POUR_COMMENCER, POUR_DEMARRER};
use super::*;

/// Ce qui est arrivé aux processus, dans l'ordre : « 1 : pause true », « 1 : tué ».
type Releve = Rc<RefCell<Vec<String>>>;

struct Faux {
    numero: u64,
    releve: Releve,
}

impl Faux {
    fn noter(&self, quoi: impl std::fmt::Display) {
        self.releve
            .borrow_mut()
            .push(format!("{} : {quoi}", self.numero));
    }
}

impl Drop for Faux {
    fn drop(&mut self) {
        self.noter("tué");
    }
}

impl Commandes for Faux {
    fn charger(&self, chargement: u64, chemin: PathBuf, wid: Option<isize>) {
        let ou = wid.map_or("sans fenêtre".into(), |w| format!("dans {w}"));
        self.noter(format_args!(
            "charger {} ({chargement}) {ou}",
            chemin.display()
        ));
    }
    fn pause(&self, oui: bool) {
        self.noter(format_args!("pause {oui}"));
    }
    fn chercher(&self, secondes: f64) {
        self.noter(format_args!("chercher {secondes}"));
    }
    fn son(&self, oui: bool) {
        self.noter(format_args!("son {oui}"));
    }
    fn arreter(&self) {
        self.noter("arrêter");
    }
}

struct Banc {
    conduite: Conduite<Faux>,
    releve: Releve,
    /// Le fond de chaque processus né.
    fonds: Rc<RefCell<Vec<u32>>>,
}

const SOMBRE: u32 = 0x10_1113;

fn banc() -> Banc {
    let releve = Releve::default();
    let fonds: Rc<RefCell<Vec<u32>>> = Rc::default();
    let conduite = Conduite::nouvelle({
        let releve = Rc::clone(&releve);
        let fonds = Rc::clone(&fonds);
        move |numero, fond| {
            fonds.borrow_mut().push(fond);
            let ne = Faux {
                numero,
                releve: Rc::clone(&releve),
            };
            ne.noter("né");
            ne
        }
    });
    Banc {
        conduite,
        releve,
        fonds,
    }
}

fn charger_dans(nom: &str, mode: ModeLecture, hwnd: Option<isize>) -> OrdreLecteur {
    OrdreLecteur::Charger {
        chemin: nom.into(),
        mode,
        hwnd,
        fond: SOMBRE,
    }
}

impl Banc {
    /// Ce qui est arrivé depuis le dernier relevé.
    fn releve(&self) -> Vec<String> {
        self.releve.take()
    }

    /// Charge `nom`, une vidéo dans la fenêtre 77 ou un son ; rend son numéro et le délai surveillé.
    #[track_caller]
    fn charger(&mut self, nom: &str, mode: ModeLecture) -> (u64, Duration) {
        let hwnd = (mode == Video).then_some(77);
        let suites = self.conduite.ordonner(charger_dans(nom, mode, hwnd));
        surveille(&suites)
    }

    fn dit(&mut self, processus: u64, chargement: u64, evenement: EvenementLecteur) -> Vec<Suite> {
        let nouvelle = Nouvelle::Dit {
            chargement,
            evenement,
        };
        self.conduite.recevoir(processus, nouvelle)
    }

    fn commence(&mut self, processus: u64, mode: ModeLecture, chargement: u64) -> Vec<Suite> {
        let nouvelle = Nouvelle::Commence { mode, chargement };
        self.conduite.recevoir(processus, nouvelle)
    }
}

/// Le chargement que `suites`, rien d'autre, demande de surveiller, et le délai.
#[track_caller]
fn surveille(suites: &[Suite]) -> (u64, Duration) {
    match suites {
        [Suite::Surveiller { chargement, delai }] => (*chargement, *delai),
        autre => panic!("un fichier donné attendu : {autre:?}"),
    }
}

/// Une vidéo « a.mp4 » donnée au processus 1, et commencée.
fn avec_une_video() -> (Banc, u64) {
    let mut banc = banc();
    let (n, delai) = banc.charger("a.mp4", Video);
    assert_eq!(delai, POUR_DEMARRER);
    assert_eq!(banc.commence(1, Video, n), []);
    assert_eq!(
        banc.releve(),
        ["1 : né".into(), format!("1 : charger a.mp4 ({n}) dans 77")]
    );
    (banc, n)
}

#[test]
fn une_rafale_ne_fait_naitre_qu_un_processus() {
    let mut banc = banc();
    for i in 0..50 {
        banc.charger(&format!("{i}.mp4"), Video);
        assert_eq!(banc.conduite.ordonner(OrdreLecteur::Arreter), []);
    }
    let nes = banc.releve().iter().filter(|r| r.ends_with("né")).count();
    assert_eq!(nes, 1);
}

#[test]
fn video_et_son_partagent_le_processus() {
    let (mut banc, _) = avec_une_video();
    let (n, delai) = banc.charger("a.mp3", Son);
    assert_eq!(delai, POUR_DEMARRER, "son instance de mpv reste à naître");
    banc.conduite.ordonner(OrdreLecteur::Pause(true));
    banc.conduite.ordonner(OrdreLecteur::Son(true));
    assert_eq!(
        banc.releve(),
        [
            format!("1 : charger a.mp3 ({n}) sans fenêtre"),
            "1 : pause true".into(),
            "1 : son true".into()
        ]
    );
    // La vidéo suivante trouve la sienne démarrée.
    assert_eq!(banc.charger("b.mp4", Video).1, POUR_COMMENCER);
    // Arrêté, plus rien ne lui parvient.
    banc.conduite.ordonner(OrdreLecteur::Arreter);
    banc.releve();
    banc.conduite.ordonner(OrdreLecteur::Pause(true));
    banc.conduite.ordonner(OrdreLecteur::Son(true));
    banc.conduite.ordonner(OrdreLecteur::Chercher(1.0));
    banc.conduite.ordonner(OrdreLecteur::Arreter);
    assert_eq!(banc.releve(), [""; 0]);
}

#[test]
fn un_evenement_tardif_ne_passe_pas() {
    let (mut banc, premier) = avec_une_video();
    let position = EvenementLecteur::Position {
        secondes: 1.0,
        duree: 2.0,
    };
    let passe = [Suite::Dire(position)];
    assert_eq!(banc.dit(1, premier, position), passe);
    // Un autre fichier : ce que le premier a dit attendait son tour.
    let (second, _) = banc.charger("b.mp4", Video);
    assert_eq!(banc.dit(1, premier, position), []);
    assert_eq!(banc.dit(1, second, position), passe);
    banc.conduite.ordonner(OrdreLecteur::Arreter);
    assert_eq!(banc.dit(1, second, position), []);
    // Un autre processus : l'ancien, qui finit, n'a plus voix.
    assert_eq!(banc.conduite.ordonner(OrdreLecteur::Liberer), []);
    let (troisieme, _) = banc.charger("c.mp4", Video);
    assert_eq!(banc.dit(1, troisieme, position), []);
    assert_eq!(banc.dit(2, troisieme, position), passe);
}

#[test]
fn un_deplacement_attend_que_le_fichier_soit_ouvert() {
    let (mut banc, n) = avec_une_video();
    banc.conduite.ordonner(OrdreLecteur::Chercher(3.0));
    banc.conduite.ordonner(OrdreLecteur::Chercher(4.5));
    assert_eq!(banc.releve(), [""; 0], "mpv le refuserait");
    assert_eq!(banc.dit(1, n, Pret), [Suite::Dire(Pret)]);
    assert_eq!(banc.releve(), ["1 : chercher 4.5"]);
    banc.conduite.ordonner(OrdreLecteur::Chercher(1.0));
    assert_eq!(banc.releve(), ["1 : chercher 1"]);
}

#[test]
fn libere_vient_quand_le_processus_est_fini() {
    // Sans processus : tout de suite, pour chaque mode.
    let mut sans = banc();
    let libres = [Suite::Dire(Libere(Video)), Suite::Dire(Libere(Son))];
    assert_eq!(sans.conduite.ordonner(OrdreLecteur::Liberer), libres);
    assert!(sans.conduite.vide());

    let (mut banc, _) = avec_une_video();
    assert_eq!(banc.conduite.ordonner(OrdreLecteur::Liberer), []);
    assert_eq!(banc.releve(), ["1 : tué"], "sans attendre");
    assert!(!banc.conduite.vide());
    assert_eq!(banc.conduite.recevoir(1, Nouvelle::Fini), libres);
    assert!(banc.conduite.vide());
}

#[test]
fn un_chargement_apres_liberer_n_attend_pas_l_ancien() {
    let (mut banc, _) = avec_une_video();
    banc.conduite.ordonner(OrdreLecteur::Liberer);
    let (n, _) = banc.charger("b.mp4", Video);
    assert_eq!(
        banc.releve(),
        [
            "1 : tué".into(),
            "2 : né".into(),
            format!("2 : charger b.mp4 ({n}) dans 77")
        ]
    );
    // L'ancien finit : la fenêtre enfant porte le nouveau, `Libere(Video)` mentirait.
    assert_eq!(
        banc.conduite.recevoir(1, Nouvelle::Fini),
        [Suite::Dire(Libere(Son))]
    );
}

/// Un fichier que mpv ne commence pas, retenu par celui d'avant : le processus se remplace.
#[test]
fn un_lecteur_coince_est_tue_et_un_autre_reprend_le_fichier() {
    let (mut banc, premier) = avec_une_video();
    assert_eq!(banc.conduite.en_retard(premier), [], "commencé à temps");
    let (second, delai) = banc.charger("b.mp4", Video);
    assert_eq!(delai, POUR_COMMENCER);
    banc.conduite.ordonner(OrdreLecteur::Son(true));
    banc.conduite.ordonner(OrdreLecteur::Pause(true));
    assert_eq!(banc.conduite.en_retard(premier), [], "plus voulu");
    banc.releve();
    let suites = banc.conduite.en_retard(second);
    let [Suite::Noter(_), reste @ ..] = &suites[..] else {
        panic!("au journal : {suites:?}");
    };
    let (repris, delai) = surveille(reste);
    assert_eq!(delai, POUR_DEMARRER);
    assert_eq!(
        banc.releve(),
        [
            "1 : tué".into(),
            "2 : né".into(),
            format!("2 : charger b.mp4 ({repris}) dans 77"),
            "2 : son true".into(),
            "2 : pause true".into()
        ]
    );
    // La fin de l'ancien n'est pas celle du fichier ; le retard d'avant ne vaut plus.
    assert_eq!(banc.conduite.recevoir(1, Nouvelle::Fini), []);
    assert_eq!(banc.conduite.en_retard(second), []);
    assert_eq!(
        banc.dit(2, repris, PremiereImage),
        [Suite::Dire(PremiereImage)]
    );
}

#[test]
fn un_fichier_ne_fait_pas_naitre_plus_de_deux_processus() {
    let mut banc = banc();
    let (n, _) = banc.charger("a.mp4", Video);
    let suites = banc.conduite.en_retard(n);
    let (repris, _) = surveille(&suites[1..]);
    banc.releve();
    let suites = banc.conduite.en_retard(repris);
    assert!(
        matches!(suites[..], [Suite::Noter(_), Suite::Dire(Erreur)]),
        "{suites:?}"
    );
    assert_eq!(banc.releve(), ["2 : tué"]);
    // Le suivant a sa chance.
    banc.charger("b.mp4", Video);
    assert_eq!(banc.releve()[0], "3 : né");
}

/// Le premier vient de finir de démarrer quand le second attend déjà : passé là, c'est qu'il le
/// retient.
#[test]
fn le_delai_du_demarrage_finit_au_premier_fichier_commence() {
    let mut banc = banc();
    let (premier, _) = banc.charger("a.mp4", Video);
    let (second, delai) = banc.charger("b.mp4", Video);
    assert_eq!(delai, POUR_DEMARRER);
    assert_eq!(
        surveille(&banc.commence(1, Video, premier)),
        (second, POUR_COMMENCER)
    );
    assert_eq!(banc.commence(1, Video, second), []);
    assert_eq!(banc.conduite.en_retard(second), []);
}

#[test]
fn un_processus_tombe_se_dit_et_se_remplace_a_la_demande() {
    let (mut banc, _) = avec_une_video();
    assert_eq!(
        banc.conduite.recevoir(1, Nouvelle::Fini),
        [Suite::Dire(Erreur)],
        "le même fichier le referait tomber"
    );
    assert!(banc.conduite.vide());
    banc.releve();
    let (_, delai) = banc.charger("b.mp4", Video);
    assert_eq!(delai, POUR_DEMARRER);
    assert_eq!(banc.releve()[0], "2 : né");
    // Rien de chargé : sa fin ne regarde personne.
    banc.conduite.ordonner(OrdreLecteur::Arreter);
    assert_eq!(banc.conduite.recevoir(2, Nouvelle::Fini), []);
    assert!(banc.conduite.vide());
}

#[test]
fn un_fichier_refuse_ne_passe_pas_pour_un_retard() {
    for echec in [Erreur, Absent, RienALire] {
        let mut banc = banc();
        let (n, _) = banc.charger("a.mp4", Video);
        // mpv ne l'a jamais commencé, et ne le commencera pas.
        assert_eq!(banc.dit(1, n, echec), [Suite::Dire(echec)]);
        assert_eq!(banc.conduite.en_retard(n), []);
        // Le même processus cherchera de nouveau la DLL.
        banc.releve();
        let (n, _) = banc.charger("b.mp4", Video);
        assert_eq!(banc.releve(), [format!("1 : charger b.mp4 ({n}) dans 77")]);
    }
}

#[test]
fn une_autre_fenetre_enfant_demande_un_autre_processus() {
    let (mut banc, _) = avec_une_video();
    let ailleurs = charger_dans("b.mp4", Video, Some(78));
    let (n, _) = surveille(&banc.conduite.ordonner(ailleurs));
    assert_eq!(
        banc.releve(),
        [
            "1 : tué".into(),
            "2 : né".into(),
            format!("2 : charger b.mp4 ({n}) dans 78")
        ]
    );
}

/// Il est tombé avant d'ouvrir le fichier, qui n'y est donc pour rien : un autre le reprend, une fois.
#[test]
fn un_processus_tombe_avant_de_commencer_se_remplace_une_fois() {
    let mut banc = banc();
    let (premier, _) = banc.charger("a.mp4", Video);
    banc.conduite.ordonner(OrdreLecteur::Son(true));
    banc.releve();
    let suites = banc.conduite.recevoir(1, Nouvelle::Fini);
    let [Suite::Noter(_), reste @ ..] = &suites[..] else {
        panic!("au journal, puis repris : {suites:?}");
    };
    let (repris, delai) = surveille(reste);
    assert_eq!(delai, POUR_DEMARRER);
    assert_eq!(
        banc.releve(),
        [
            "1 : tué".into(),
            "2 : né".into(),
            format!("2 : charger a.mp4 ({repris}) dans 77"),
            "2 : son true".into()
        ]
    );
    assert_eq!(banc.conduite.en_retard(premier), [], "le délai du premier");
    // Le second tombe aussi : ce n'est plus un hasard.
    assert_eq!(
        banc.conduite.recevoir(2, Nouvelle::Fini),
        [Suite::Dire(Erreur)]
    );
    assert!(banc.conduite.vide());
}

#[test]
fn la_fenetre_d_essai_lance_un_processus_sans_son() {
    assert_eq!(arguments(false), ["--processus-de-la-video"]);
    assert_eq!(arguments(true), ["--processus-de-la-video", "--sans-son"]);
}

/// Le thème a changé : mpv prend son fond à la naissance de son instance, pour toute sa vie.
#[test]
fn un_autre_fond_demande_un_autre_processus() {
    let (mut banc, _) = avec_une_video();
    let en_clair = |mode, hwnd| OrdreLecteur::Charger {
        chemin: "b".into(),
        mode,
        hwnd,
        fond: 0xFA_FAFB,
    };
    // Un son n'a pas de fond.
    banc.conduite.ordonner(en_clair(Son, None));
    assert_eq!(*banc.fonds.borrow(), [SOMBRE]);
    banc.conduite.ordonner(en_clair(Video, Some(77)));
    assert_eq!(*banc.fonds.borrow(), [SOMBRE, 0xFA_FAFB]);
}
