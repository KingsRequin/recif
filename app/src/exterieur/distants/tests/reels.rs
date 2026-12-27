//! Changer un vrai hôte comme l'appli le fait (voir [`crate::ailleurs::essai_reel`]). Chaque déroulé passe d'abord chez un faux.
//!
//! Un par un, par son nom entier, en relisant ce qu'il dit avant le suivant :
//! `cargo test -p recif -j 1 --bin recif -- --ignored --exact --nocapture exterieur::distants::tests::reels::<nom>`

use std::io::{self, Read};
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

use recif_core::apercu::Jeton;
use recif_core::distant::{AEffacer, CheminDistant, EntreeDistante, Etat, Place, Voulu};
use recif_distant::{Appareil, Docker, Effaces, Envoyes, Juger, Lointain, Petit, Serveur};

use super::*;
use crate::ailleurs::essai_reel::{DossierDEssai, jeton};
use crate::ailleurs::recensement::{Partie, recenser_les};

/// Le gros fichier des essais chez un vrai hôte.
const GROS: u64 = 200_000_000;

/// Un vrai téléphone garde parfois ses dates à deux secondes près.
const JEU: i64 = 2;

struct Essai {
    la_bas: DossierDEssai,
    ici: tempfile::TempDir,
    annulation: Annulation,
}

impl Essai {
    fn nouveau(la_bas: DossierDEssai) -> Self {
        Self {
            la_bas,
            ici: tempfile::tempdir().unwrap(),
            annulation: Annulation::new(),
        }
    }

    /// Un fichier de ce PC, plein de zéros, d'une date ronde ; rend l'élément de premier niveau qui le porte.
    fn poser(&self, nom: &str, taille: u64) -> PathBuf {
        let la = self.ici.path().join(nom);
        fs::create_dir_all(la.parent().unwrap()).unwrap();
        let fichier = fs::File::create(&la).unwrap();
        fichier.set_len(taille).unwrap();
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(DATE as u64);
        fichier.set_modified(date).unwrap();
        self.ici
            .path()
            .join(Path::new(nom).components().next().unwrap())
    }

    fn ecrire(&self, nom: &str, contenu: &str) -> PathBuf {
        let la = self.ici.path().join(nom);
        fs::create_dir_all(la.parent().unwrap()).unwrap();
        fs::write(&la, contenu).unwrap();
        la
    }

    /// Mène `demande` chez `lieux` ; `rappel` suit son avancée sur son fil, « Arrêter » à la main.
    fn mener_chez(
        &self,
        lieux: Arc<dyn Annuaire>,
        demande: Demande,
        rappel: impl FnMut(u32, u32, &Annulation) + Send + 'static,
    ) -> Bilan {
        let options = Options {
            racine: Some(self.ici.path().to_owned()),
            sans_fenetre: true,
            ..Options::default()
        };
        let (envoi, fin) = mpsc::channel();
        let (rappel, arret) = (RefCell::new(rappel), self.annulation.clone());
        let suivre = Box::new(move |avancee| match avancee {
            Avancee::Progression { fait, total } => rappel.borrow_mut()(fait, total, &arret),
            Avancee::Fin(bilan) => envoi.send(*bilan).unwrap(),
        });
        let corbeille = Box::new(|_| panic!("la corbeille de ce PC n'y est pour rien"));
        let annulation = self.annulation.clone();
        operer_avec(lieux, demande, options, annulation, corbeille, suivre).unwrap();
        fin.recv().unwrap()
    }

    fn mener(&self, demande: DemandeDistante) -> Bilan {
        self.mener_en_suivant(demande, |_, _, _| {})
    }

    fn mener_en_suivant(
        &self,
        demande: DemandeDistante,
        rappel: impl FnMut(u32, u32, &Annulation) + Send + 'static,
    ) -> Bilan {
        let lieux = Arc::clone(&self.la_bas.lieux);
        self.mener_chez(lieux, Demande::Distante(demande), rappel)
    }

    fn envoi(&self, sources: Vec<PathBuf>, vers: &str, remplacer: &[&str]) -> DemandeDistante {
        DemandeDistante::Envoyer {
            sources,
            vers: self.la_bas.lieu(vers),
            si_pris: match remplacer {
                [] => SiPris::default(),
                _ => SiPris::Remplacer,
            },
            cites: la_bas::noms(remplacer),
            attendus: Vec::new(),
            recreer: false,
            nuage_accepte: false,
        }
    }

    fn supprimer(&self, nom: &str) -> DemandeDistante {
        let (de, noms) = (self.la_bas.lieu(""), la_bas::noms(&[nom]));
        let mut s = self.la_bas.session();
        let parties = recenser_les(&mut *s, &de.chemin, &noms, &jeton()).unwrap();
        let recenses = parties.iter().flat_map(Partie::elements).collect();
        DemandeDistante::Supprimer {
            de,
            noms,
            quoi: AEffacer::Recenses(recenses),
        }
    }
}

/// Un dossier aux noms accentués, avec un fichier vide, deux cents petits et un de `gros` octets.
fn envoyer_un_dossier(la_bas: DossierDEssai, gros: u64) {
    la_bas.exiger_la_place(gros);
    let e = Essai::nouveau(la_bas);
    e.poser("Été à la plage/vide", 0);
    e.poser("Été à la plage/déjà vu.txt", 12);
    for n in 0..200 {
        e.poser(&format!("Été à la plage/petits/{n}.txt"), n);
    }
    let source = e.poser("Été à la plage/gros.bin", gros);
    let debut = Instant::now();
    let bilan = e.mener(e.envoi(vec![source], "", &[]));
    let duree = debut.elapsed().as_secs_f64();
    println!("envoi : {:.1} Mo/s", gros as f64 / duree / 1e6);
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    // Le dossier, `petits` et leurs fichiers.
    assert_eq!(e.la_bas.combien("Été à la plage"), 205);
    let mut s = e.la_bas.session();
    let mut droits = std::collections::BTreeSet::new();
    let petits = (0..200).map(|n| (format!("petits/{n}.txt"), n));
    let autres = [("vide", 0), ("déjà vu.txt", 12), ("gros.bin", gros)];
    for (nom, taille) in petits.chain(autres.map(|(nom, taille)| (nom.to_owned(), taille))) {
        let chemin = e.la_bas.chemin(&format!("Été à la plage/{nom}"));
        let etat = s.etat(&chemin, &jeton()).unwrap();
        assert_eq!(etat.taille, taille, "{nom}");
        let ecart = etat.modifie.unwrap() - DATE;
        assert!(ecart.abs() <= JEU, "{nom} : {ecart} s");
        droits.insert(etat.droits.map(|droits| format!("{droits:o}")));
    }
    println!("droits reçus : {droits:?}");
}

/// Arrêté au milieu du gros fichier : rien sous son nom, aucun provisoire. Chez un faux, trop rapide pour dire où il en est,
/// `prevoir` arrête à sa place.
fn arreter_un_envoi(la_bas: DossierDEssai, gros: u64, prevoir: impl FnOnce(&Annulation)) {
    la_bas.exiger_la_place(gros);
    let e = Essai::nouveau(la_bas);
    prevoir(&e.annulation);
    let source = e.poser("gros.bin", gros);
    let bilan = e.mener_en_suivant(e.envoi(vec![source], "", &[]), |fait, total, annulation| {
        if fait > total / 4 {
            annulation.annuler();
        }
    });
    assert!(bilan.annulee, "l'envoi a fini avant l'arrêt : {bilan:?}");
    assert_eq!(e.la_bas.noms(""), [""; 0]);
}

/// Coupé au milieu : rien sous son nom ; ce qui reste est un provisoire, que l'envoi suivant efface.
fn couper_un_envoi(
    la_bas: DossierDEssai,
    gros: u64,
    couper: impl FnOnce() + Send + 'static,
    rendre: impl FnOnce(),
) {
    la_bas.exiger_la_place(gros);
    let e = Essai::nouveau(la_bas);
    let source = e.poser("gros.bin", gros);
    let mut couper = Some(couper);
    let bilan = e.mener_en_suivant(e.envoi(vec![source], "", &[]), move |fait, total, _| {
        if fait > total / 4
            && let Some(couper) = couper.take()
        {
            couper();
        }
    });
    rendre();
    println!("dit : {:?}", bilan.erreurs);
    assert!(
        !distant(&bilan).est_sans_defaut(),
        "la coupure n'a pas pris"
    );
    let restent = e.la_bas.noms("");
    println!("restent : {} éléments", restent.len());
    assert!(
        restent.iter().all(|nom| nom.ends_with(".partiel")),
        "{restent:?}"
    );
    let petit = e.poser("petit.txt", 5);
    let bilan = e.mener(e.envoi(vec![petit], "", &[]));
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(e.la_bas.noms(""), ["petit.txt"]);
}

fn attendre_entree(dit: &str) {
    println!("{dit}, puis Entrée.");
    let _ = io::stdin().read_line(&mut String::new());
}

/// Remplacer un fichier d'un autre, en `0640`, puis par un lien vers un autre dossier : droits, propriétaires et lien restent.
fn remplacer_chez_un_serveur(la_bas: DossierDEssai) {
    let e = Essai::nouveau(la_bas);
    e.la_bas.dossier("app");
    e.la_bas.dossier("conf");
    e.la_bas.fichier("app/a.toml", "ancien");
    e.la_bas.fichier("conf/vrai.toml", "ancien");
    let avant = e.la_bas.donner("app/a.toml");
    assert!(e.la_bas.lier("app/lien.toml", "conf/vrai.toml"));
    let sources = vec![
        e.ecrire("a.toml", "neuf"),
        e.ecrire("lien.toml", "neuf aussi"),
    ];
    let bilan = e.mener(e.envoi(sources, "app", &["a.toml", "lien.toml"]));
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(e.la_bas.contenu("app/a.toml"), "neuf");
    assert_eq!(e.la_bas.a_qui("app/a.toml"), avant);
    assert_eq!(e.la_bas.contenu("conf/vrai.toml"), "neuf aussi");
    let lien = e.la_bas.etat("app/lien.toml").unwrap();
    assert_eq!(lien.genre, recif_core::distant::Genre::Lien);
    assert_eq!(e.la_bas.noms("app"), ["a.toml", "lien.toml"]);
    assert_eq!(e.la_bas.noms("conf"), ["vrai.toml"]);
}

/// Remplacer une photo.
fn remplacer_chez_un_telephone(la_bas: DossierDEssai) {
    let e = Essai::nouveau(la_bas);
    e.la_bas.fichier("photo.jpg", "ancienne");
    let photo = e.ecrire("photo.jpg", "nouvelle");
    let bilan = e.mener(e.envoi(vec![photo.clone()], "", &["photo.jpg"]));
    println!("remplacer : {:?}", bilan.erreurs);
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(e.la_bas.contenu("photo.jpg"), "nouvelle");
}

/// Renvoyer un fichier ouvert d'ici : il remplace celui qu'on a lu, puis, l'original changé là-bas aussi, se pose à côté.
fn renvoyer(la_bas: DossierDEssai) {
    let e = Essai::nouveau(la_bas);
    e.la_bas.fichier("notes.md", "avant");
    let bilan = e.mener(DemandeDistante::Rapporter {
        de: e.la_bas.lieu(""),
        noms: la_bas::noms(&["notes.md"]),
        dossier: e.ici.path().to_owned(),
        si_pris: SiPris::default(),
        cites: Vec::new(),
        liste_incomplete: false,
        pour_deplacer: false,
    });
    let renvoi = |attendus: Vec<_>, contenu: &str| {
        let DemandeDistante::Envoyer { vers, .. } = e.envoi(Vec::new(), "", &[]) else {
            unreachable!();
        };
        e.mener(DemandeDistante::Envoyer {
            sources: vec![e.ecrire("notes.md", contenu)],
            vers,
            si_pris: SiPris::Remplacer,
            cites: la_bas::noms(&["notes.md"]),
            attendus,
            recreer: false,
            nuage_accepte: false,
        })
    };
    let lu = distant(&bilan).vus.clone();
    assert_eq!(lu.len(), 1, "{bilan:?}");
    let bilan = renvoi(lu, "une fois");
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(e.la_bas.contenu("notes.md"), "une fois");
    let la_bas_vu = distant(&bilan).vus.clone();
    let bilan = renvoi(la_bas_vu.clone(), "deux fois");
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(e.la_bas.noms(""), ["notes.md"]);
    // L'état d'avant ce renvoi : pour lui, l'hôte a changé.
    let bilan = renvoi(la_bas_vu, "de ce PC");
    println!("changé des deux côtés : {:?}", distant(&bilan).manquants);
    assert_eq!(distant(&bilan).non_remplaces, 1, "{bilan:?}");
    assert_eq!(e.la_bas.contenu("notes.md"), "deux fois");
    assert_eq!(e.la_bas.contenu("notes (2).md"), "de ce PC");
}

/// Rien ne sort d'`Android/media`, où le vrai `mv` peut laisser un fichier vide (I4) : refusé, et rien n'a bougé.
fn garder_android_media(la_bas: DossierDEssai) {
    let e = Essai::nouveau(la_bas);
    let media = e.la_bas.voisin("/sdcard/Android/media");
    media.dossier("album");
    let bilan = e.mener(DemandeDistante::Deplacer {
        de: media.lieu(""),
        noms: la_bas::noms(&["album"]),
        vers: e.la_bas.chemin(""),
    });
    println!("sortir d'Android/media : {:?}", bilan.erreurs);
    assert!(!distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(media.noms(""), ["album"]);
    assert_eq!(e.la_bas.noms(""), [""; 0]);
}

/// Un annuaire dont les sessions comptent leurs renommages : après le premier, `apres` se fait.
struct Espion {
    lieux: Arc<dyn Annuaire>,
    renommages: Arc<AtomicUsize>,
    annulation: Annulation,
}

impl Annuaire for Espion {
    fn serveurs(&self) -> Vec<Serveur> {
        self.lieux.serveurs()
    }

    fn sait_joindre_un_telephone(&self) -> bool {
        self.lieux.sait_joindre_un_telephone()
    }

    fn telephones(&self, sur_un_geste: bool, jeton: &Jeton) -> Result<Vec<Appareil>, Panne> {
        self.lieux.telephones(sur_un_geste, jeton)
    }

    fn ouvrir(&self, hote: &Hote, jeton: &Jeton) -> Result<Box<dyn Lointain>, Panne> {
        Ok(Box::new(Epiee {
            session: self.lieux.ouvrir(hote, jeton)?,
            renommages: Arc::clone(&self.renommages),
            annulation: self.annulation.clone(),
        }))
    }

    fn docker(&self) -> &dyn Docker {
        self.lieux.docker()
    }
}

struct Epiee {
    session: Box<dyn Lointain>,
    renommages: Arc<AtomicUsize>,
    annulation: Annulation,
}

impl Lointain for Epiee {
    fn renommer(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        j: &Jeton,
    ) -> Result<(), Panne> {
        let fait = self.session.renommer(de, vers, j);
        if self.renommages.fetch_add(1, Ordering::SeqCst) == 0 {
            self.annulation.annuler();
        }
        fait
    }

    fn envoyer_ensemble(&mut self, petits: &[Petit], j: &Jeton) -> Envoyes {
        self.session.envoyer_ensemble(petits, j)
    }

    fn suppressions_a_la_fois(&self) -> usize {
        self.session.suppressions_a_la_fois()
    }

    fn supprimer_fichiers(
        &mut self,
        chemins: &[&CheminDistant],
        juger: Option<&mut Juger>,
        j: &Jeton,
    ) -> Effaces {
        self.session.supprimer_fichiers(chemins, juger, j)
    }

    fn depart(&mut self, j: &Jeton) -> Result<CheminDistant, Panne> {
        self.session.depart(j)
    }

    fn lister(
        &mut self,
        dossier: &CheminDistant,
        j: &Jeton,
        lot: &mut dyn FnMut(Vec<EntreeDistante>) -> ControlFlow<()>,
    ) -> Result<(), Panne> {
        self.session.lister(dossier, j, lot)
    }

    fn etat(&mut self, chemin: &CheminDistant, j: &Jeton) -> Result<Etat, Panne> {
        self.session.etat(chemin, j)
    }

    fn etat_suivi(&mut self, chemin: &CheminDistant, j: &Jeton) -> Result<Etat, Panne> {
        self.session.etat_suivi(chemin, j)
    }

    fn chemin_reel(&mut self, chemin: &CheminDistant, j: &Jeton) -> Result<CheminDistant, Panne> {
        self.session.chemin_reel(chemin, j)
    }

    fn cible(&mut self, chemin: &CheminDistant, j: &Jeton) -> Result<Vec<u8>, Panne> {
        self.session.cible(chemin, j)
    }

    fn lire(
        &mut self,
        chemin: &CheminDistant,
        au_plus: Option<u64>,
        j: &Jeton,
        bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<u64, Panne> {
        self.session.lire(chemin, au_plus, j, bloc)
    }

    fn ecrire_provisoire(
        &mut self,
        provisoire: &CheminDistant,
        source: &mut dyn Read,
        taille: u64,
        voulu: &Voulu,
        j: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<Etat, Panne> {
        (self.session).ecrire_provisoire(provisoire, source, taille, voulu, j, avance)
    }

    fn mettre_en_place(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        j: &Jeton,
    ) -> Result<(), Panne> {
        self.session.mettre_en_place(provisoire, arrivee, j)
    }

    fn remplacer(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        j: &Jeton,
    ) -> Result<(), Panne> {
        self.session.remplacer(provisoire, arrivee, j)
    }

    fn creer_dossier(&mut self, chemin: &CheminDistant, j: &Jeton) -> Result<(), Panne> {
        self.session.creer_dossier(chemin, j)
    }

    fn supprimer_fichier(&mut self, chemin: &CheminDistant, j: &Jeton) -> Result<(), Panne> {
        self.session.supprimer_fichier(chemin, j)
    }

    fn supprimer_dossier_vide(&mut self, chemin: &CheminDistant, j: &Jeton) -> Result<(), Panne> {
        self.session.supprimer_dossier_vide(chemin, j)
    }

    fn place(&mut self, dossier: &CheminDistant, j: &Jeton) -> Result<Option<Place>, Panne> {
        self.session.place(dossier, j)
    }

    fn volume(&mut self, dossier: &CheminDistant, j: &Jeton) -> Result<Option<u64>, Panne> {
        self.session.volume(dossier, j)
    }

    fn est_protege(&mut self, dossier: &CheminDistant, j: &Jeton) -> Result<bool, Panne> {
        self.session.est_protege(dossier, j)
    }
}

/// La seule casse d'un nom, là où elle ne se distingue pas ; Ctrl+Z ; puis « Arrêter » entre les deux pas.
fn changer_la_casse(la_bas: DossierDEssai) {
    let e = Essai::nouveau(la_bas);
    e.la_bas.fichier("Été.jpg", "photo");
    e.la_bas.dossier("Vacances");
    let renommer = |de: &str, vers: &str| DemandeDistante::Renommer {
        dans: e.la_bas.lieu(""),
        nom: la_bas::noms(&[de]).remove(0),
        nouveau: la_bas::noms(&[vers]).remove(0),
    };
    let bilan = e.mener(renommer("Été.jpg", "été.jpg"));
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    let faite = bilan.faite.expect("de quoi l'annuler");
    let bilan = e.mener(renommer("Vacances", "vacances"));
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(e.la_bas.noms(""), ["vacances", "été.jpg"]);
    let inverse = Demande::Inverse(recif_core::annulation::inverse(&faite));
    let bilan = e.mener_chez(Arc::clone(&e.la_bas.lieux), inverse, |_, _, _| {});
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    assert_eq!(e.la_bas.noms(""), ["vacances", "Été.jpg"]);

    let espion = Arc::new(Espion {
        lieux: Arc::clone(&e.la_bas.lieux),
        renommages: Arc::default(),
        annulation: e.annulation.clone(),
    });
    let renommages = Arc::clone(&espion.renommages);
    let demande = Demande::Distante(renommer("Été.jpg", "été.jpg"));
    let bilan = e.mener_chez(espion, demande, |_, _, _| {});
    println!("arrêté entre deux pas : {:?}", bilan.erreurs);
    // Sous l'un de ses deux noms, jamais sous le provisoire.
    assert!(
        renommages.load(Ordering::SeqCst) >= 2,
        "il n'y a pas eu deux pas"
    );
    let restent = e.la_bas.noms("");
    assert!(
        restent.len() == 2 && restent[1].to_lowercase() == "été.jpg",
        "{restent:?}"
    );
}

/// Vers un autre volume : refusé, et rien n'a bougé.
fn changer_de_volume(la_bas: DossierDEssai, autre: &str) {
    let e = Essai::nouveau(la_bas);
    e.la_bas.fichier("a.txt", "abc");
    let voisin = e.la_bas.voisin(autre);
    let bilan = e.mener(DemandeDistante::Deplacer {
        de: e.la_bas.lieu(""),
        noms: la_bas::noms(&["a.txt"]),
        vers: voisin.chemin(""),
    });
    println!("dit : {:?}", bilan.erreurs);
    assert!(
        !distant(&bilan).est_sans_defaut(),
        "même volume : {bilan:?}"
    );
    assert_eq!(e.la_bas.contenu("a.txt"), "abc");
    assert_eq!(voisin.noms(""), [""; 0]);
}

/// Un lien vers un dossier voisin, un fichier caché, un sous-dossier vide : tout part, et le voisin reste entier.
fn supprimer_sans_suivre(la_bas: DossierDEssai) {
    let e = Essai::nouveau(la_bas);
    e.la_bas.dossier("témoin");
    e.la_bas.fichier("témoin/x", "x");
    e.la_bas.dossier("d");
    e.la_bas.dossier("d/vide");
    e.la_bas.fichier("d/.caché", "x");
    let lies = usize::from(e.la_bas.lier("d/lien", "témoin"));
    let bilan = e.mener(e.supprimer("d"));
    assert_eq!(distant(&bilan).supprimes, 3 + lies, "{bilan:?}");
    assert_eq!(e.la_bas.noms(""), ["témoin"]);
    assert_eq!(e.la_bas.contenu("témoin/x"), "x");
}

/// Arrêtée au milieu, une grosse suppression dit exactement ce qui est parti.
fn arreter_une_suppression(
    la_bas: DossierDEssai,
    combien: usize,
    prevoir: impl FnOnce(&Annulation),
) {
    let e = Essai::nouveau(la_bas);
    for n in 0..combien {
        e.poser(&format!("d/{n}"), 0);
    }
    let debut = Instant::now();
    let bilan = e.mener(e.envoi(vec![e.ici.path().join("d")], "", &[]));
    assert!(distant(&bilan).est_sans_defaut(), "{bilan:?}");
    println!("envoi de {combien} fichiers : {:.1?}", debut.elapsed());
    let debut = Instant::now();
    let demande = e.supprimer("d");
    prevoir(&e.annulation);
    println!("recensement : {:.1?}", debut.elapsed());
    let debut = Instant::now();
    let bilan = e.mener_en_suivant(demande, |fait, total, annulation| {
        if fait >= total / 2 {
            annulation.annuler();
        }
    });
    println!("suppression arrêtée : {:.1?}", debut.elapsed());
    let fait = distant(&bilan);
    assert!(bilan.annulee, "elle a fini avant l'arrêt");
    assert_eq!(fait.supprimes + e.la_bas.combien("d"), combien + 1);
    assert_eq!(fait.incertains, 0);
}

/// F8 vers ce PC ; un original change pendant que la question attend : lui seul reste.
fn effacer_les_originaux(la_bas: DossierDEssai) {
    let e = Essai::nouveau(la_bas);
    e.la_bas.dossier("d");
    e.la_bas.fichier("d/a", "a");
    e.la_bas.fichier("d/b", "b");
    e.la_bas.fichier("c", "c");
    let bilan = e.mener(DemandeDistante::Rapporter {
        de: e.la_bas.lieu(""),
        noms: la_bas::noms(&["d", "c"]),
        dossier: e.ici.path().to_owned(),
        si_pris: SiPris::default(),
        cites: Vec::new(),
        liste_incomplete: false,
        pour_deplacer: true,
    });
    let fait = distant(&bilan);
    assert_eq!(
        (fait.originaux.len(), fait.dossiers.len()),
        (3, 1),
        "{bilan:?}"
    );
    let quoi = AEffacer::Originaux {
        fichiers: fait.originaux.clone(),
        dossiers: fait.dossiers.clone(),
    };
    // De la même taille, à une autre date.
    let b = e.la_bas.chemin("d/b");
    e.la_bas.session().supprimer_fichier(&b, &jeton()).unwrap();
    let source = e.ici.path().join("autre/b");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, "B").unwrap();
    // Les hôtes datent à la seconde, et un téléphone rapide fait tout dans la même.
    let hier = SystemTime::now() - Duration::from_secs(86_400);
    let fichier = fs::File::options().write(true).open(&source).unwrap();
    fichier.set_modified(hier).unwrap();
    drop(fichier);
    let envoye = e.mener(e.envoi(vec![source], "d", &[]));
    assert!(distant(&envoye).est_sans_defaut(), "{envoye:?}");
    let bilan = e.mener(DemandeDistante::Supprimer {
        de: e.la_bas.lieu(""),
        noms: la_bas::noms(&["d", "c"]),
        quoi,
    });
    assert_eq!(e.la_bas.noms(""), ["d"], "{bilan:?}");
    assert_eq!(e.la_bas.noms("d"), ["b"]);
    assert_eq!(e.la_bas.contenu("d/b"), "B");
    assert_eq!((distant(&bilan).supprimes, distant(&bilan).rates), (2, 1));
}

#[test]
fn les_deroules_passent_chez_un_faux_serveur() {
    let neuf = || DossierDEssai::faux_serveur().0;
    envoyer_un_dossier(neuf(), 100_000);
    let (essai, faux) = DossierDEssai::faux_serveur();
    let hote = essai.hote.clone();
    arreter_un_envoi(essai, 100_000, |annulation| {
        let annulation = annulation.clone();
        faux.pendant(&hote, Geste::EcrireProvisoire, move |_| {
            annulation.annuler()
        });
    });
    remplacer_chez_un_serveur(neuf());
    renvoyer(neuf());
    supprimer_sans_suivre(neuf());
    let (essai, faux) = DossierDEssai::faux_serveur();
    let hote = essai.hote.clone();
    arreter_une_suppression(essai, 40, |annulation| {
        let annulation = annulation.clone();
        faux.pendant(&hote, Geste::SupprimerFichier, move |_| {
            annulation.annuler()
        });
    });
    effacer_les_originaux(neuf());
    let (essai, faux) = DossierDEssai::faux_serveur();
    faux.monter(&essai.hote, "/dev/shm");
    changer_de_volume(essai, "/dev/shm");
    let (essai, faux) = DossierDEssai::faux_serveur();
    let hote = essai.hote.clone();
    faux.par_blocs_de(1000);
    faux.couper_apres(&hote, 50_000);
    couper_un_envoi(essai, 100_000, || {}, || {});
}

#[test]
fn les_deroules_passent_chez_un_faux_telephone() {
    let neuf = || DossierDEssai::faux_telephone().0;
    envoyer_un_dossier(neuf(), 100_000);
    remplacer_chez_un_telephone(neuf());
    renvoyer(neuf());
    garder_android_media(neuf());
    changer_la_casse(neuf());
    supprimer_sans_suivre(neuf());
    effacer_les_originaux(neuf());
}

macro_rules! chez_un_vrai {
    ($hote:ident : $($(#[$doc:meta])* $nom:ident => $deroule:expr;)*) => {$(
        $(#[$doc])*
        #[test]
        #[ignore = "ÉCRIT chez un vrai hôte : à lancer à la main, avec l'accord de l'utilisateur"]
        fn $nom() {
            if let Some(essai) = DossierDEssai::$hote() {
                $deroule(essai);
            }
        }
    )*};
}

chez_un_vrai! { vrai_serveur_et_autre_volume:
    un_vrai_serveur_refuse_un_autre_volume => |e| changer_de_volume(e, "/dev/shm");
}

chez_un_vrai! { vrai_telephone_et_autre_volume:
    un_vrai_telephone_garde_android_media => garder_android_media;
}

chez_un_vrai! { vrai_serveur:
    un_vrai_serveur_recoit_un_dossier => |e| envoyer_un_dossier(e, GROS);
    un_envoi_s_arrete_chez_un_vrai_serveur => |e| arreter_un_envoi(e, GROS, |_| {});
    un_envoi_se_coupe_chez_un_vrai_serveur => |e: DossierDEssai| {
        let hote = e.vrai_hote().expect("un vrai hôte");
        let couper = move || println!("ssh arrêtés : {}", hote.couper());
        couper_un_envoi(e, GROS, couper, || {});
    };
    un_vrai_serveur_remplace => remplacer_chez_un_serveur;
    un_vrai_serveur_recoit_un_renvoi => renvoyer;
    un_vrai_serveur_ne_suit_pas_les_liens => supprimer_sans_suivre;
    une_suppression_s_arrete_chez_un_vrai_serveur => |e| arreter_une_suppression(e, 2000, |_| {});
    un_vrai_serveur_garde_un_original_change => effacer_les_originaux;
}

chez_un_vrai! { vrai_telephone:
    un_vrai_telephone_recoit_un_dossier => |e| envoyer_un_dossier(e, GROS);
    un_envoi_s_arrete_chez_un_vrai_telephone => |e| arreter_un_envoi(e, GROS, |_| {});
    /// Le seul qui attend quelqu'un.
    un_envoi_se_coupe_chez_un_vrai_telephone => |e| couper_un_envoi(
        e,
        GROS,
        || attendre_entree("Éteins le Wi-Fi du téléphone, ou débranche-le"),
        || attendre_entree("Rends-lui sa liaison, et attends qu'`adb devices` le montre"),
    );
    un_vrai_telephone_remplace => remplacer_chez_un_telephone;
    un_vrai_telephone_recoit_un_renvoi => renvoyer;
    un_vrai_telephone_change_la_casse => changer_la_casse;
    un_vrai_telephone_supprime_tout_un_dossier => supprimer_sans_suivre;
    une_suppression_s_arrete_chez_un_vrai_telephone => |e| arreter_une_suppression(e, 2000, |_| {});
    un_vrai_telephone_garde_un_original_change => effacer_les_originaux;
}
