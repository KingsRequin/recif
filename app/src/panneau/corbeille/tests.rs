//! La corbeille d'un onglet, sur de fausses racines d'un dossier temporaire.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use recif_core::corbeille::{Fiche, fiche_de};
use recif_core::historique::Lieu;
use recif_core::pages::IdPage;
use recif_core::requete::Portee;
use recif_core::session::OngletRetenu;

use super::*;
use crate::exterieur::Fictif;
use crate::navigation::decrit::RangeeDecrite;
use crate::panneau::affichage_d_une_page;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

struct Essai {
    _tmp: tempfile::TempDir,
    fictif: Rc<Fictif>,
    /// `C:\`, `D:\`, et un volume monté dans un dossier.
    racines: [Racine; 3],
    panneau: Panneau,
    recues: Receiver<Lecture>,
    date: Cell<i64>,
}

fn retour() -> (Retour<Lecture>, Receiver<Lecture>) {
    let (envoi, recues) = mpsc::channel();
    let retour = move |lecture| {
        let _ = envoi.send(lecture);
    };
    (Arc::new(retour), recues)
}

impl Essai {
    fn nouveau() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let fictif = Rc::new(Fictif::default());
        let racines =
            [(r"C:\", "c"), (r"D:\", "d"), (r"C:\Montages\Disque\", "m")].map(|(volume, ou)| {
                let ou = tmp.path().join(ou);
                let fausse = &fictif.fausse_corbeille;
                fausse.poser_un_disque(Path::new(volume), &ou).unwrap()
            });
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        let (retour, recues) = retour();
        Self {
            _tmp: tmp,
            fictif,
            racines,
            panneau: Panneau::new(retour),
            recues,
            date: Cell::new(1_700_000_000_000),
        }
    }

    /// Jette un fichier venu de `origine`, une minute après le précédent.
    fn jeter(&self, racine: usize, origine: &str) -> PathBuf {
        self.date.set(self.date.get() + 60_000);
        let fiche = Fiche {
            origine: origine.into(),
            supprime_ms: self.date.get(),
            taille: 10,
        };
        let fausse = &self.fictif.fausse_corbeille;
        (fausse.jeter(&self.racines[racine], &fiche, |ou| fs::write(ou, origine))).unwrap()
    }

    fn ouvrir(&mut self) {
        self.panneau.aller_a(Lieu::page(IdPage::corbeille()));
    }

    /// Applique les réponses jusqu'à ce que `fini` le dise.
    fn attendre(&mut self, fini: impl Fn(&Panneau) -> bool) {
        while !fini(&self.panneau) {
            let lecture = self.recues.recv_timeout(GARDE_FOU).expect("une réponse");
            self.panneau.recevoir(lecture);
        }
    }

    fn lire(&mut self) {
        self.ouvrir();
        self.attendre(|p| !p.lit_encore());
    }

    fn origines(&self) -> Vec<String> {
        origines(&self.panneau)
    }
}

fn origines(panneau: &Panneau) -> Vec<String> {
    let contenu = panneau.contenu();
    let origines = contenu.entrees().iter().map(|e| {
        let jete = e.jete.as_ref().expect("un élément jeté");
        jete.origine.display().to_string()
    });
    origines.collect()
}

fn choisir(panneau: &mut Panneau, nom: &Path) {
    let rang = (panneau.contenu().entrees().iter()).position(|e| Path::new(&e.nom) == nom);
    panneau.choisir(|selection, entrees| selection.choisir_ces(entrees, &[rang.unwrap()]));
}

#[test]
fn tous_les_disques_se_montrent_la_derniere_jetee_d_abord() {
    let mut essai = Essai::nouveau();
    let premier = essai.jeter(0, r"C:\un\a.txt");
    essai.jeter(1, r"D:\deux\b.txt");
    // Le même nom d'origine : deux éléments distincts.
    let second = essai.jeter(0, r"C:\un\a.txt");
    essai.jeter(2, r"C:\Montages\Disque\c.txt");
    essai.lire();
    let p = &essai.panneau;
    assert_eq!(
        essai.origines(),
        [
            r"C:\Montages\Disque\c.txt",
            r"C:\un\a.txt",
            r"D:\deux\b.txt",
            r"C:\un\a.txt",
        ]
    );
    let contenu = p.contenu();
    let entrees = contenu.entrees();
    assert_eq!(
        (Path::new(&entrees[1].nom), Path::new(&entrees[3].nom)),
        (second.as_path(), premier.as_path())
    );
    assert_eq!(entrees[1].nom_seul(), "a.txt");
    // Ni dossier, ni page.
    assert!(p.dossier_de_l_onglet().is_none() && p.dossier().is_none());
    assert!(p.page_de_l_onglet().is_none() && !p.montre_une_page() && p.montre_la_corbeille());
    assert_eq!(p.titre(), "Corbeille");
    assert_eq!(p.lieu(), Lieu::page(IdPage::corbeille()));
    let bilan = p.bilan_de_la_corbeille().unwrap();
    assert_eq!((bilan.nombre, bilan.taille), (4, 40));
}

#[test]
fn un_disque_muet_ne_retient_que_ses_lignes() {
    let mut essai = Essai::nouveau();
    essai.jeter(0, r"C:\a.txt");
    essai.jeter(1, r"D:\b.txt");
    let fausse = Arc::clone(&essai.fictif.fausse_corbeille);
    fausse.se_taire(Path::new(r"D:\"));
    essai.ouvrir();
    essai.attendre(|p| !p.contenu().entrees().is_empty());
    assert_eq!(essai.origines(), [r"C:\a.txt"]);
    assert!(essai.panneau.bilan_de_la_corbeille().unwrap().en_lecture);
    // Actualiser dix fois ne lance pas dix lectures derrière lui.
    for _ in 0..10 {
        essai.panneau.actualiser();
    }
    essai.jeter(0, r"C:\c.txt");
    essai.attendre(|p| p.contenu().entrees().len() == 2);
    fausse.repondre(Path::new(r"D:\"));
    essai.attendre(|p| !p.lit_encore() && p.contenu().entrees().len() == 3);
    assert_eq!(essai.origines(), [r"C:\c.txt", r"D:\b.txt", r"C:\a.txt"]);
}

#[test]
fn ce_qui_change_se_relit_choix_garde() {
    let mut essai = Essai::nouveau();
    let garde = essai.jeter(0, r"C:\garde.txt");
    let part = essai.jeter(0, r"C:\part.txt");
    essai.lire();
    choisir(&mut essai.panneau, &garde);
    // Un autre programme jette, puis restaure.
    let neuf = essai.jeter(0, r"C:\neuf.txt");
    fs::remove_file(&part).unwrap();
    fs::remove_file(fiche_de(&part).unwrap()).unwrap();
    essai.attendre(|p| origines(p) == [r"C:\neuf.txt", r"C:\garde.txt"]);
    assert_eq!(
        essai.panneau.choix_garde(),
        [garde.clone().into_os_string()]
    );
    // L'élément choisi part à son tour : rien d'autre ne prend sa place.
    fs::remove_file(&garde).unwrap();
    fs::remove_file(fiche_de(&garde).unwrap()).unwrap();
    essai.attendre(|p| origines(p) == [r"C:\neuf.txt"]);
    assert_eq!(essai.panneau.choix_garde(), Vec::<OsString>::new());
    assert!(neuf.exists());
}

#[test]
fn un_disque_parti_emporte_ses_lignes() {
    let mut essai = Essai::nouveau();
    essai.jeter(0, r"C:\a.txt");
    essai.jeter(1, r"D:\b.txt");
    essai.lire();
    (essai.fictif.fausse_corbeille).retirer_le_disque(Path::new(r"D:\"));
    essai.panneau.volumes_de_la_corbeille_changes();
    essai.attendre(|p| p.contenu().entrees().len() == 1);
    assert_eq!(essai.origines(), [r"C:\a.txt"]);
    assert_eq!(essai.panneau.racines_de_la_corbeille().len(), 2);
}

/// Rien n'a encore été jeté sur E: : sa corbeille se suit dès qu'elle naît.
#[test]
fn une_corbeille_se_suit_des_qu_elle_nait() {
    let mut essai = Essai::nouveau();
    essai.jeter(0, r"C:\a.txt");
    let fausse = Arc::clone(&essai.fictif.fausse_corbeille);
    let ou = essai._tmp.path().join("e");
    let racine = fausse.poser_un_disque_sans_corbeille(Path::new(r"E:\"), &ou);
    essai.lire();
    assert_eq!(essai.origines(), [r"C:\a.txt"]);
    let bilan = essai.panneau.bilan_de_la_corbeille().unwrap();
    assert_eq!(bilan.illisibles, Vec::<PathBuf>::new(), "ni une panne");
    assert_eq!(essai.panneau.racines_de_la_corbeille().len(), 3);
    essai.racines[0] = racine.unwrap();
    fs::create_dir(&essai.racines[0].dossier).unwrap();
    essai.jeter(0, r"E:\b.txt");
    essai.attendre(|p| p.contenu().entrees().len() == 2);
    // Sa surveillance suit ce qui s'y passe ensuite.
    essai.jeter(0, r"E:\c.txt");
    essai.attendre(|p| p.contenu().entrees().len() == 3);
}

/// Une surveillance arrêtée (le dossier est parti, puis revenu) se retente en actualisant.
#[test]
fn actualiser_reprend_une_surveillance_arretee() {
    let mut essai = Essai::nouveau();
    essai.jeter(0, r"C:\a.txt");
    essai.lire();
    fs::remove_dir_all(&essai.racines[0].dossier).unwrap();
    essai.attendre(|p| p.contenu().entrees().is_empty() && !p.lit_encore());
    fs::remove_dir(essai.racines[0].dossier.parent().unwrap()).unwrap();
    essai.panneau.actualiser();
    fs::create_dir_all(&essai.racines[0].dossier).unwrap();
    essai.jeter(0, r"C:\b.txt");
    essai.panneau.actualiser();
    essai.attendre(|p| p.contenu().entrees().len() == 1);
    essai.jeter(0, r"C:\c.txt");
    essai.attendre(|p| p.contenu().entrees().len() == 2);
}

#[test]
fn une_corbeille_qui_ne_se_lit_pas_le_dit() {
    let mut essai = Essai::nouveau();
    assert!(essai.panneau.bilan_de_la_corbeille().is_none());
    essai.lire();
    let message = essai.panneau.message_de_la_corbeille();
    assert!(message.starts_with("La corbeille est vide"), "{message}");
    // Un disque ne se lit plus : ce n'est pas une corbeille vide.
    essai.fictif.fausse_corbeille.debrancher(Path::new(r"D:\"));
    essai.panneau.actualiser();
    let illisibles = |p: &Panneau| p.bilan_de_la_corbeille().unwrap().illisibles;
    essai.attendre(|p| !illisibles(p).is_empty());
    assert_eq!(illisibles(&essai.panneau), [PathBuf::from(r"D:\")]);
    let message = essai.panneau.message_de_la_corbeille();
    assert!(
        message.starts_with("La corbeille ne se lit pas"),
        "{message}"
    );
    // Windows ne dit pas où elle est.
    essai.fictif.fausse_corbeille.cacher_les_racines(true);
    essai.panneau.actualiser();
    essai.attendre(|p| p.racines_de_la_corbeille().is_empty());
    let message = essai.panneau.message_de_la_corbeille();
    assert!(
        message.starts_with("La corbeille ne se lit pas"),
        "{message}"
    );
}

/// Un disque en panne dès la première lecture : sa corbeille n'est pas absente.
#[test]
fn un_disque_illisible_des_le_debut_se_dit() {
    let mut essai = Essai::nouveau();
    essai.jeter(0, r"C:\a.txt");
    essai.fictif.fausse_corbeille.debrancher(Path::new(r"D:\"));
    essai.lire();
    assert_eq!(essai.origines(), [r"C:\a.txt"]);
    let bilan = essai.panneau.bilan_de_la_corbeille().unwrap();
    assert_eq!(bilan.illisibles, [PathBuf::from(r"D:\")]);
}

#[test]
fn elle_se_filtre_et_se_trie() {
    let mut essai = Essai::nouveau();
    for origine in [r"C:\z\10.txt", r"C:\a\image.png", r"C:\z\2.txt"] {
        essai.jeter(0, origine);
    }
    essai.lire();
    essai.panneau.filtrer("txt");
    assert_eq!(essai.origines(), [r"C:\z\2.txt", r"C:\z\10.txt"]);
    // « Partout » n'y mène à rien, et la recherche reste.
    essai.panneau.porter_la_recherche(Portee::Partout);
    assert!(!essai.panneau.en_partout());
    assert_eq!(essai.origines().len(), 2);
    essai.panneau.fermer_recherche();
    essai.panneau.trier_par(Colonne::Origine);
    let par_origine = [r"C:\a\image.png", r"C:\z\2.txt", r"C:\z\10.txt"];
    assert_eq!(essai.origines(), par_origine);
    // Ni à plat, ni dans une autre vue.
    essai.panneau.mettre_a_plat(true);
    let mut affichage = essai.panneau.affichage();
    affichage.vue.genre = recif_core::vues::GenreVue::Miniatures;
    essai.panneau.poser_affichage(affichage);
    assert!(!essai.panneau.a_plat());
    assert_eq!(essai.panneau.vue(), Affichage::default().vue);
    // Quittée puis rouverte dans l'onglet, elle garde son tri, même refait ; les Récents ont le leur.
    let range = essai.panneau.affichage();
    essai
        .panneau
        .aller_a(Lieu::sur(essai._tmp.path().to_path_buf()));
    assert_ne!(essai.panneau.tri().colonne, Colonne::Origine);
    let decrit = essai.panneau.decrire();
    essai.panneau.aller_a(Lieu::page(IdPage::recents()));
    let recents = affichage_d_une_page(&IdPage::recents());
    assert_eq!(essai.panneau.affichage(), recents);
    essai.panneau.trier_par(Colonne::Nom);
    essai.lire();
    assert_eq!(essai.panneau.affichage(), range);
    assert_eq!(essai.origines(), par_origine);
    essai.panneau.aller_a(Lieu::page(IdPage::recents()));
    assert_eq!(essai.panneau.tri().colonne, Colonne::Nom);
    let (vers, _recues) = retour();
    let mut refait = Panneau::endormi(vers, &decrit);
    refait.aller_a(Lieu::page(IdPage::corbeille()));
    assert_eq!(refait.affichage(), range);
    // Un autre onglet l'ouvre comme au premier jour.
    let (vers, _recues) = retour();
    let mut autre = Panneau::new(vers);
    autre.aller_a(Lieu::page(IdPage::corbeille()));
    assert_eq!(autre.affichage(), affichage_de_la_corbeille());
}

#[test]
fn endormie_elle_ne_lit_plus_rien_et_revient_comme_avant() {
    let mut essai = Essai::nouveau();
    let choisi = essai.jeter(0, r"C:\a.txt");
    essai.jeter(1, r"D:\b.txt");
    essai.lire();
    choisir(&mut essai.panneau, &choisi);
    essai.panneau.endormir();
    assert!(essai.panneau.contenu().entrees().is_empty());
    assert!(essai.panneau.racines_de_la_corbeille().is_empty());
    essai.panneau.reveiller();
    essai.attendre(|p| !p.lit_encore());
    assert_eq!(essai.origines(), [r"D:\b.txt", r"C:\a.txt"]);
    assert_eq!(essai.panneau.choix_garde(), [choisi.into_os_string()]);
    // La session la retient par son identifiant, et la rouvre.
    let decrit = essai.panneau.decrire();
    let retenue = RangeeDecrite::seul(decrit).retenue();
    let page = IdPage::corbeille();
    assert_eq!(retenue.onglets, [OngletRetenu::Page { page }]);
    let decrite = RangeeDecrite::depuis(&retenue);
    let (retour, recues) = retour();
    essai.recues = recues;
    essai.panneau = Panneau::endormi(retour, &decrite.onglets[0]);
    assert!(essai.panneau.montre_la_corbeille());
    essai.panneau.reveiller();
    essai.attendre(|p| !p.lit_encore());
    assert_eq!(essai.origines(), [r"D:\b.txt", r"C:\a.txt"]);
}

/// 10 000 éléments : ce que chaque réponse et chaque tri coûtent au fil de l'interface. Les temps se lisent avec
/// `--nocapture`.
#[test]
#[ignore = "mesure, à lancer seule en release"]
fn mesure_dix_mille_elements() {
    const TOUS: usize = 10_000;
    const LOT: usize = 200;
    let mut essai = Essai::nouveau();
    essai.lire();
    let numero = essai.panneau.corbeille_montree().unwrap().numero;
    let racine = essai.racines[0].dossier.clone();
    // Ni l'ordre des noms, ni celui des dates.
    let toutes: Vec<Entree> = (0..TOUS)
        .map(|n| {
            let ailleurs = n * 7919 % TOUS;
            let origine =
                format!(r"D:\Un dossier assez long\Projet {ailleurs}\Été\document {n}.txt");
            Entree {
                nom: racine.join(format!("$R{n:06}.txt")).into(),
                taille: ailleurs as u64,
                jete: Some(Box::new(recif_core::entree::Provenance {
                    origine: origine.into(),
                    supprime_ms: 1_700_000_000_000 + ailleurs as i64 * 1000,
                    supprime: Default::default(),
                })),
                ..Entree::default()
            }
        })
        .collect();
    let dire = |quoi: &str, faire: &mut dyn FnMut()| {
        let debut = std::time::Instant::now();
        faire();
        println!("{quoi} : {:.1} ms", debut.elapsed().as_secs_f64() * 1000.0);
    };
    let panneau = &mut essai.panneau;
    for colonne in [Colonne::Supprime, Colonne::Origine, Colonne::Nom] {
        if panneau.tri().colonne != colonne {
            dire(&format!("{colonne:?}, trier la liste"), &mut || {
                panneau.trier_par(colonne);
            });
        }
        let vide = Issue::Lue(crate::ouvriers::corbeille::Lu {
            orphelins: Default::default(),
            toutes: Some(Vec::new()),
        });
        panneau.recevoir_une_racine(&racine, vide);
        let mut pire = 0.0_f64;
        for lot in toutes.chunks(LOT) {
            let (racine, entrees) = (racine.clone(), lot.to_vec());
            let debut = std::time::Instant::now();
            panneau.recevoir_de_la_corbeille(numero, DeLaCorbeille::Lot { racine, entrees });
            pire = pire.max(debut.elapsed().as_secs_f64() * 1000.0);
        }
        println!("{colonne:?}, le pire lot : {pire:.1} ms");
        for quoi in ["relecture à l'identique", "relecture, un de moins"] {
            let moins = usize::from(quoi.contains("moins"));
            let issue = Issue::Lue(crate::ouvriers::corbeille::Lu {
                orphelins: Default::default(),
                toutes: Some(toutes[moins..].to_vec()),
            });
            let mut lue = Some(DeLaCorbeille::Lue {
                racine: racine.clone(),
                issue,
            });
            dire(&format!("{colonne:?}, {quoi}"), &mut || {
                panneau.recevoir_de_la_corbeille(numero, lue.take().unwrap());
            });
        }
    }
    assert_eq!(panneau.contenu().entrees().len(), TOUS - 1);
}
