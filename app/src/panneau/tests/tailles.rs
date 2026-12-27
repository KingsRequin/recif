//! La taille des sous-dossiers : quand elle se demande, comment elle se pose, et tout ce qu'elle ne dérange
//! pas.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use recif_core::grille::Forme;
use recif_core::requete::{Portee, Recherche};
use recif_core::vues::Affichage;

use super::*;
use crate::actions::{Action, Contexte, ligne};
use crate::apercu::horloge;
use crate::contenu::Defilement;
use crate::exterieur::{Relu, TaillesRetenues};
use crate::ouvriers::recherche::Trouvailles;

mod demandes;

struct Banc {
    _tmp: tempfile::TempDir,
    p: Panneau,
    rx: Receiver<Lecture>,
    fictif: Rc<Fictif>,
    heure: Rc<Cell<Duration>>,
}

/// Un dossier lu, avec ces sous-dossiers et ces fichiers ; ses tailles attendent l'essai.
fn banc(dossiers: &[&str], fichiers: &[&str]) -> Banc {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), dossiers, fichiers);
    let fictif = Rc::new(Fictif::default());
    fictif.retenir_les_tailles.set(true);
    fictif.retenir_les_recherches.set(true);
    exterieur::poser(Exterieur::Fictif(fictif.clone()));
    let heure = Rc::new(Cell::new(Duration::from_secs(100)));
    let lue = heure.clone();
    horloge::poser(Rc::new(move || lue.get()));
    let (p, rx) = panneau();
    let mut b = Banc {
        p,
        rx,
        fictif,
        heure,
        _tmp: tmp,
    };
    let dossier = texte(b._tmp.path());
    b.p.aller(&dossier);
    b.lire();
    b
}

impl Banc {
    fn lire(&mut self) {
        attendre(&mut self.p, &self.rx);
    }

    fn demandes(&self) -> Vec<TaillesRetenues> {
        self.fictif.tailles_demandees.take()
    }

    #[track_caller]
    fn demande(&self) -> TaillesRetenues {
        let mut demandes = self.demandes();
        assert_eq!(demandes.len(), 1, "une demande : {demandes:?}");
        demandes.remove(0)
    }

    /// Ces tailles arrivent ; vrai si la liste a changé.
    fn rendre(&mut self, a: &TaillesRetenues, tailles: &[(&str, u64)]) -> bool {
        let tailles = tailles.iter().map(|&(nom, taille)| (nom.into(), taille));
        a.rendre(tailles.collect());
        let mut change = false;
        while let Ok(lecture) = self.rx.try_recv() {
            let tailles = matches!(lecture, Lecture::Tailles(_));
            change |= self.p.recevoir(lecture) && tailles;
        }
        change
    }

    fn tailles(&self) -> Vec<(String, u64)> {
        let contenu = self.p.contenu();
        let nommee = |e: &Entree| (e.nom.to_str().unwrap().to_owned(), e.taille);
        contenu.entrees().iter().map(nommee).collect()
    }

    #[track_caller]
    fn montre(&self, attendues: &[(&str, u64)]) {
        let attendues: Vec<_> = (attendues.iter())
            .map(|&(nom, taille)| (nom.to_owned(), taille))
            .collect();
        assert_eq!(self.tailles(), attendues);
    }

    fn ecarts(&self) -> Vec<Ecart> {
        self.p.partage().borrow_mut().prendre_ecarts()
    }

    fn trier_par_taille(&mut self) {
        self.p.poser_affichage(Affichage {
            tri: Tri {
                colonne: Colonne::Taille,
                croissant: false,
                ..Tri::default()
            },
            ..Affichage::default()
        });
    }

    fn salve(&mut self, changements: Vec<Changement>, lus: &[(&str, bool)]) {
        let lus = lus.iter().map(|&(nom, est_dossier)| {
            let entree = Entree {
                nom: nom.into(),
                est_dossier,
                ..Entree::default()
            };
            (nom.into(), entree)
        });
        self.p.recevoir(Lecture::Changements {
            generation: self.p.generation_de_la_surveillance(),
            changements,
            lus: lus.collect(),
        });
    }

    fn avancer(&self, ms: u64) {
        self.heure.set(self.heure.get() + Duration::from_millis(ms));
    }

    /// Une opération de Récif finit.
    fn operer(&mut self) {
        noter_une_operation();
        self.p.mesurer_apres_une_operation();
    }

    fn sonner(&mut self) {
        let panneau = self.p.numero_des_tailles();
        self.p.recevoir(Lecture::MesurerLesDossiers { panneau });
    }
}

fn renomme(ancien: &str, nouveau: &str) -> Changement {
    Changement::Renomme {
        ancien: ancien.into(),
        nouveau: nouveau.into(),
    }
}

#[test]
fn les_tailles_arrivent_d_un_bloc_sans_rien_deranger() {
    let mut b = banc(&["a", "b", "c"], &["f.txt"]);
    let a = b.demande();
    assert_eq!(a.demande.dossier, b.p.emplacement());
    choisir_seul(&mut b.p, "b".as_ref());
    b.ecarts();
    let (revision, du_dossier, cliche) = (
        b.p.contenu().selection.revision(),
        b.p.version_du_dossier,
        b.p.cliche(),
    );
    // « c » est connu d'Everything, sa taille non ; « f.txt » n'est pas un dossier.
    assert!(b.rendre(&a, &[("a", 10), ("b", 20), ("c", 0), ("f.txt", 9)]));
    b.montre(&[("a", 10), ("b", 20), ("c", 0), ("f.txt", 1)]);
    // Seules leurs lignes changent.
    assert_eq!(b.ecarts(), [Ecart::Change(0), Ecart::Change(1)]);
    assert_eq!(b.p.contenu().selection.bilan(), (1, Some(20)));
    assert_eq!(b.p.contenu().selection.revision(), revision);
    assert_eq!(b.p.contenu().selection.dossiers_choisis(), 1);
    assert!(b.p.tient(&cliche));
    // La comparaison des deux panneaux n'a rien à refaire.
    assert_eq!(b.p.version_du_dossier, du_dossier);
    // Les mêmes : rien ne bouge.
    b.p.actualiser();
    b.lire();
    b.ecarts();
    let version = b.p.contenu().version();
    let encore = b.demande();
    assert!(!b.rendre(&encore, &[("a", 10), ("b", 20), ("c", 0)]));
    assert_eq!(b.p.contenu().version(), version);
    assert_eq!(b.ecarts(), []);
}

#[test]
fn triee_par_taille_la_liste_se_retrie_une_fois_le_curseur_en_place() {
    let dossiers: Vec<String> = (0..40).map(|i| format!("d{i:02}")).collect();
    let dossiers: Vec<&str> = dossiers.iter().map(String::as_str).collect();
    let mut b = banc(&dossiers, &["f.txt"]);
    b.trier_par_taille();
    choisir_seul(&mut b.p, "d30".as_ref());
    b.p.partage().borrow_mut().defilement = Defilement {
        haut: 850.0,
        forme: Some(Forme::details(784.0)),
        hauteur: 300.0,
    };
    let hauteur = |b: &Banc| {
        let contenu = b.p.contenu();
        let rang = contenu.curseur().unwrap();
        let pas = Forme::details(784.0);
        let grille = recif_core::grille::Grille::nouvelle(
            pas,
            contenu.entrees().len(),
            &recif_core::groupes::groupes(contenu.entrees(), &b.p.tri_montre()),
        );
        grille.place(rang).y - contenu.defilement.haut
    };
    let avant = hauteur(&b);
    b.ecarts();
    let version = b.p.contenu().version();
    let a = b.demande();
    // Les vingt derniers passent devant, du plus gros au plus petit.
    let tailles: Vec<_> = (20..40).map(|i| (dossiers[i], i as u64)).collect();
    assert!(b.rendre(&a, &tailles));
    assert_eq!(b.ecarts(), [Ecart::Tout]);
    assert_eq!(b.p.contenu().version(), version + 1);
    let noms = noms(&b.p);
    assert_eq!(noms[..2], ["d39", "d38"]);
    assert_eq!(noms[19..22], ["d20", "d00", "d01"]);
    assert_eq!(noms[40], "f.txt");
    assert_eq!(b.p.contenu().curseur(), Some(9));
    let contenu_haut = b.p.contenu().defilement.haut;
    assert!((hauteur(&b) - avant).abs() < 0.5, "{contenu_haut}");
}

/// Ni une relecture ni une salve ne la font redevenir un compte.
#[test]
fn une_taille_connue_reste_pendant_une_relecture_et_une_salve() {
    let mut b = banc(&["a", "b"], &[]);
    b.trier_par_taille();
    let a = b.demande();
    b.rendre(&a, &[("a", 10), ("b", 20)]);
    b.montre(&[("b", 20), ("a", 10)]);
    b.p.relire();
    b.montre(&[("b", 20), ("a", 10)]);
    b.lire();
    b.montre(&[("b", 20), ("a", 10)]);
    b.salve(vec![Changement::Modifie("a".into())], &[("a", true)]);
    b.montre(&[("b", 20), ("a", 10)]);
    // Sous un nouveau nom, elle le suit ; l'ancien, recréé, n'en a pas.
    b.salve(vec![renomme("b", "z")], &[("z", true)]);
    b.montre(&[("z", 20), ("a", 10)]);
    b.salve(vec![Changement::Ajoute("b".into())], &[("b", true)]);
    b.montre(&[("z", 20), ("a", 10), ("b", 0)]);
    // Parti puis revenu, c'est un autre dossier ; un fichier de ce nom garde la sienne.
    b.salve(vec![Changement::Supprime("a".into())], &[]);
    b.salve(vec![Changement::Ajoute("a".into())], &[("a", true)]);
    b.montre(&[("z", 20), ("a", 0), ("b", 0)]);
    b.salve(vec![Changement::Supprime("z".into())], &[]);
    b.salve(vec![Changement::Ajoute("z".into())], &[("z", false)]);
    b.montre(&[("a", 0), ("b", 0), ("z", 0)]);
}

/// Une réponse qui ne sait rien d'un dossier (Everything arrêté) ne l'efface pas ; un zéro, si.
#[test]
fn une_reponse_vide_n_efface_rien() {
    let mut b = banc(&["a", "b"], &[]);
    let a = b.demande();
    b.rendre(&a, &[("a", 10), ("b", 20)]);
    b.p.actualiser();
    b.lire();
    let a = b.demande();
    assert!(!b.rendre(&a, &[]));
    b.montre(&[("a", 10), ("b", 20)]);
    b.p.actualiser();
    b.lire();
    let a = b.demande();
    assert!(b.rendre(&a, &[("a", 0)]));
    b.montre(&[("a", 0), ("b", 20)]);
}

#[test]
fn un_dossier_renomme_pendant_la_demande_prend_sa_taille() {
    let mut b = banc(&["a", "b", "c"], &[]);
    let a = b.demande();
    b.salve(vec![renomme("a", "a2")], &[("a2", true)]);
    b.salve(vec![renomme("b", "b2")], &[("b2", true)]);
    b.salve(vec![Changement::Supprime("c".into())], &[]);
    b.salve(vec![Changement::Ajoute("c".into())], &[("c", true)]);
    // Everything avait déjà vu le second.
    b.rendre(&a, &[("a", 10), ("b2", 20), ("c", 30)]);
    b.montre(&[("a2", 10), ("b2", 20), ("c", 0)]);
}

/// Un autre dossier, une demande plus récente, un onglet fermé.
#[test]
fn une_reponse_perimee_est_ignoree() {
    let mut b = banc(&["a"], &[]);
    let avant = b.demande();
    let racine = b.p.emplacement().clone();
    b.p.aller(&racine.join("a"));
    let courante = |a: &TaillesRetenues| a.demande.courante.load(Ordering::Relaxed);
    assert_ne!(courante(&avant), avant.demande.generation);
    b.lire();
    b.p.aller(&racine);
    b.lire();
    assert!(!b.rendre(&avant, &[("a", 10)]));
    b.montre(&[("a", 0)]);
    let derniere = b.demandes().pop().unwrap();
    assert!(b.rendre(&derniere, &[("a", 11)]));
    assert!(!b.rendre(&derniere, &[("a", 12)]), "elle a déjà répondu");
    b.montre(&[("a", 11)]);
    b.p.actualiser();
    b.lire();
    let ouverte = b.demande();
    drop(b);
    assert_eq!(courante(&ouverte), 0);
}

/// La recherche filtre le dossier : ses dossiers montrés prennent leur taille, les autres la gardent
/// pour son retour.
#[test]
fn les_tailles_suivent_la_recherche() {
    let mut b = banc(&["note a", "b"], &[]);
    b.p.filtrer("note");
    let sous = Entree {
        nom: r"b\note".into(),
        est_dossier: true,
        taille: 5,
        ..Entree::default()
    };
    let recherche = b.fictif.recherches.take().pop().unwrap();
    recherche.rendre(
        recif_core::requete::Endroit::SousDossiers,
        1,
        vec![sous],
        true,
    );
    while let Ok(lecture) = b.rx.try_recv() {
        assert!(matches!(
            lecture,
            Lecture::Trouvailles(Trouvailles::Etage { .. })
        ));
        b.p.recevoir(lecture);
    }
    let a = b.demande();
    assert!(b.rendre(&a, &[("note a", 10), ("b", 20)]));
    b.montre(&[("note a", 10), (r"b\note", 5)]);
    // Relu sur le disque, qui ne la dit pas, un résultat garde la sienne.
    let relu = Entree {
        nom: "note".into(),
        est_dossier: true,
        modifie_ms: 9,
        ..Entree::default()
    };
    let lecture = Lecture::Relus {
        recherche: b.p.resultats().unwrap().numero(),
        partout: false,
        relus: vec![(r"b\note".into(), Relu::La(relu))],
    };
    assert!(b.p.recevoir(lecture));
    b.montre(&[("note a", 10), (r"b\note", 5)]);
    // « Partout » n'est pas du dossier.
    b.p.chercher(Recherche {
        texte: "note".into(),
        portee: Portee::Partout,
        ..Recherche::default()
    });
    b.p.actualiser();
    b.lire();
    let a = b.demande();
    assert!(!b.rendre(&a, &[("note a", 11), ("b", 21)]));
    b.p.fermer_recherche();
    b.montre(&[("b", 21), ("note a", 11)]);
}

#[test]
fn le_renommage_en_cours_reste_ouvert() {
    let mut b = banc(&["a", "b"], &[]);
    b.trier_par_taille();
    choisir_seul(&mut b.p, "a".as_ref());
    b.p.commencer_renommage();
    assert_eq!(b.p.renommage(), Some("a".as_ref()));
    let a = b.demande();
    b.rendre(&a, &[("a", 10), ("b", 20)]);
    b.montre(&[("b", 20), ("a", 10)]);
    assert_eq!(b.p.renommage(), Some("a".as_ref()));
}

/// Le menu d'un dossier choisi reste celui d'un dossier.
#[test]
fn le_menu_d_un_dossier_ne_change_pas_a_l_arrivee_de_sa_taille() {
    let mut b = banc(&["a", "b"], &["f.txt"]);
    let menu = |b: &Banc| {
        let contenu = b.p.contenu();
        let contexte = Contexte {
            choisis: contenu.selection.bilan().0,
            dossiers_choisis: contenu.selection.dossiers_choisis(),
            ..Contexte::default()
        };
        [
            Action::Ouvrir,
            Action::OuvrirNouvelOnglet,
            Action::OuvrirAvec,
        ]
        .map(|action| ligne(action, &contexte).active)
    };
    let a = b.demande();
    choisir_seul(&mut b.p, "a".as_ref());
    assert_eq!(menu(&b), [true, true, false]);
    b.rendre(&a, &[("a", 10), ("b", 20)]);
    assert_eq!(menu(&b), [true, true, false], "le choix d'avant");
    choisir_seul(&mut b.p, "b".as_ref());
    assert_eq!(menu(&b), [true, true, false], "un choix d'après");
}

/// Des fichiers seulement : rien à mesurer.
#[test]
fn a_plat_rien_ne_se_demande() {
    let mut b = banc(&["a"], &[]);
    let a = b.demande();
    b.p.mettre_a_plat(true);
    assert!(!b.rendre(&a, &[("a", 10)]));
    b.lire();
    assert!(b.demandes().is_empty());
    b.p.mettre_a_plat(false);
    b.lire();
    b.demande();
}

/// Dix mille éléments, dont cinq mille dossiers : un seul parcours, et la liste entière se refait.
#[test]
fn un_gros_dossier_se_pose_en_un_parcours() {
    let mut b = banc(&["a"], &[]);
    let a = b.demande();
    let nom = |i: usize| format!("d{i:04}");
    b.p.composer(Apport::Dossier(
        (0..10_000)
            .map(|i| Entree {
                nom: nom(i).into(),
                est_dossier: i < 5_000,
                ..Entree::default()
            })
            .collect(),
    ));
    b.ecarts();
    let version = b.p.contenu().version();
    a.rendre(
        (0..5_000)
            .map(|i| (nom(i).into(), 1))
            .collect::<HashMap<_, _>>(),
    );
    let lecture = b.rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(b.p.recevoir(lecture));
    assert_eq!(b.ecarts(), [Ecart::Tout]);
    assert_eq!(b.p.contenu().version(), version + 1);
    let mesures = |e: &&Entree| e.taille == 1;
    assert_eq!(
        b.p.contenu().entrees().iter().filter(mesures).count(),
        5_000
    );
}
