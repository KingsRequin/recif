//! Les groupes d'un onglet, et ce qui reste en place à l'écran quand la liste se range ou se relit.

use recif_core::entree::DateLocale;
use recif_core::grille::{Forme, Grille};
use recif_core::groupes::{Groupement, Jour, groupes};

use super::*;
use crate::contenu::Defilement;

const MERCREDI: Jour = Jour {
    annee: 2026,
    mois: 12,
    jour: 23,
};
const HAUTEUR: f32 = 200.0;

/// Une image et un document en alternance : `f00.png`, `f01.txt`… en Détails, défilés de `haut`.
fn trente(haut: f32) -> (tempfile::TempDir, Panneau, Receiver<Lecture>) {
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..30 {
        let extension = if i % 2 == 0 { "png" } else { "txt" };
        fs::write(tmp.path().join(format!("f{i:02}.{extension}")), b"x").unwrap();
    }
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    defiler(&p, haut);
    (tmp, p, rx)
}

fn defiler(p: &Panneau, haut: f32) {
    p.partage().borrow_mut().defilement = Defilement {
        haut,
        forme: Some(Forme::details(784.0)),
        hauteur: HAUTEUR,
    };
}

fn grouper(p: &mut Panneau, groupe: Groupement) {
    let mut affichage = p.affichage();
    affichage.tri.groupe = groupe;
    p.poser_affichage(affichage);
}

/// La hauteur de l'élément `nom` dans la vue.
fn a_l_ecran(p: &Panneau, nom: &str) -> f32 {
    let contenu = p.contenu();
    let entrees = contenu.entrees();
    let groupes = groupes(entrees, &p.tri());
    let grille = Grille::nouvelle(Forme::details(784.0), entrees.len(), &groupes);
    let rang = entrees.iter().position(|e| e.nom == nom).expect("montré");
    grille.place(rang).y - contenu.defilement.haut
}

/// Les groupes montrés, et leurs éléments.
fn montres(p: &Panneau) -> Vec<(String, Vec<String>)> {
    let noms = noms(p);
    groupes(p.contenu().entrees(), &p.tri())
        .iter()
        .map(|g| {
            let elements = noms[g.debut..g.debut + g.nombre].to_vec();
            (g.titre(p.tri().groupe).into_owned(), elements)
        })
        .collect()
}

#[test]
fn grouper_garde_le_repere() {
    // Le premier visible, coupé de 10 px.
    let (_tmp, mut p, _rx) = trente(310.0);
    assert_eq!(a_l_ecran(&p, "f10.png"), -10.0);
    grouper(&mut p, Groupement::Type);
    assert_eq!(p.contenu().entrees()[15].nom, "f01.txt");
    assert_eq!(a_l_ecran(&p, "f10.png"), -10.0);
    grouper(&mut p, Groupement::Aucun);
    assert_eq!(a_l_ecran(&p, "f10.png"), -10.0);

    // Le curseur, s'il se voit.
    p.choisir(|s, entrees| s.cliquer(entrees, 13, Modificateurs::default()));
    grouper(&mut p, Groupement::Type);
    assert_eq!(a_l_ecran(&p, "f13.txt"), 80.0);

    // « Dossiers en premier » aussi garde ce qu'on regarde ; un tri par colonne, non.
    let mut affichage = p.affichage();
    affichage.tri.dossiers_d_abord = false;
    p.poser_affichage(affichage);
    assert_eq!(a_l_ecran(&p, "f13.txt"), 80.0);
    let haut = p.contenu().defilement.haut;
    p.trier_par(Colonne::Nom);
    assert_eq!(p.contenu().defilement.haut, haut);
}

#[test]
fn grouper_en_haut_y_reste() {
    let (_tmp, mut p, _rx) = trente(0.0);
    grouper(&mut p, Groupement::Type);
    assert_eq!(p.contenu().defilement.haut, 0.0);
    // Même pour un curseur qui se voit encore : le premier en-tête ne se cache pas.
    grouper(&mut p, Groupement::Aucun);
    p.choisir(|s, entrees| s.cliquer(entrees, 0, Modificateurs::default()));
    grouper(&mut p, Groupement::Type);
    assert_eq!(p.contenu().defilement.haut, 0.0);
    // Sinon, il garde sa hauteur : `f03.txt`, loin sous les images.
    grouper(&mut p, Groupement::Aucun);
    p.choisir(|s, entrees| s.cliquer(entrees, 3, Modificateurs::default()));
    grouper(&mut p, Groupement::Type);
    assert_eq!(a_l_ecran(&p, "f03.txt"), 90.0);
}

#[test]
fn relire_garde_en_place_ce_qu_on_regardait() {
    let (tmp, mut p, rx) = trente(310.0);
    // Deux partent au-dessus, dont le premier visible ; deux arrivent avant lui.
    for parti in ["f00.png", "f10.png"] {
        fs::remove_file(tmp.path().join(parti)).unwrap();
    }
    for i in 0..4 {
        fs::write(tmp.path().join(format!("a{i}.txt")), b"x").unwrap();
    }
    p.actualiser();
    attendre(&mut p, &rx);
    // Le suivant prend la hauteur du premier.
    assert_eq!(a_l_ecran(&p, "f11.txt"), -10.0);

    defiler(&p, 0.0);
    fs::write(tmp.path().join("a9.txt"), b"x").unwrap();
    p.actualiser();
    attendre(&mut p, &rx);
    assert_eq!(p.contenu().defilement.haut, 0.0, "en haut, on y reste");
}

fn du(nom: &str, jour: u8) -> (OsString, Entree) {
    let entree = Entree {
        nom: nom.into(),
        modifie: DateLocale {
            annee: 2026,
            mois: 12,
            jour,
            ..DateLocale::default()
        },
        ..Entree::default()
    };
    (nom.into(), entree)
}

/// Une salve : chaque élément est du jour dit.
fn salve_du(p: &Panneau, changements: Vec<Changement>, lus: &[(&str, u8)]) -> Lecture {
    Lecture::Changements {
        generation: p.suivi.generation(),
        changements,
        lus: lus.iter().map(|&(nom, jour)| du(nom, jour)).collect(),
    }
}

/// Un dossier de deux fichiers, l'un du 22 et l'autre du 1er décembre, par date, un mercredi 23.
fn par_date() -> (tempfile::TempDir, Panneau, Receiver<Lecture>) {
    jour::fixer(MERCREDI);
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["m.txt", "v.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    grouper(&mut p, Groupement::Date(Jour::default()));
    let modifies = ["m.txt", "v.txt"].map(|nom| Changement::Modifie(nom.into()));
    let salve = salve_du(&p, modifies.into(), &[("m.txt", 22), ("v.txt", 1)]);
    assert!(p.recevoir(salve));
    assert_eq!(
        montres(&p),
        [
            ("Hier".to_owned(), vec!["m.txt".to_owned()]),
            ("Ce mois-ci".to_owned(), vec!["v.txt".to_owned()])
        ]
    );
    (tmp, p, rx)
}

#[test]
fn un_fichier_arrive_dans_son_groupe() {
    let (_tmp, mut p, _rx) = par_date();
    let arrive = Changement::Ajoute("a.txt".into());
    let salve = salve_du(&p, vec![arrive], &[("a.txt", 2)]);
    p.partage().borrow_mut().prendre_ecarts();
    assert!(p.recevoir(salve));
    assert_eq!(
        p.partage().borrow_mut().prendre_ecarts(),
        [Ecart::Ajoute(1)]
    );
    // Modifié aujourd'hui, un fichier ouvre le premier groupe.
    let modifie = Changement::Modifie("v.txt".into());
    let salve = salve_du(&p, vec![modifie], &[("v.txt", 23)]);
    assert!(p.recevoir(salve));
    assert_eq!(
        montres(&p),
        [
            ("Aujourd'hui".to_owned(), vec!["v.txt".to_owned()]),
            ("Hier".to_owned(), vec!["m.txt".to_owned()]),
            ("Ce mois-ci".to_owned(), vec!["a.txt".to_owned()])
        ]
    );
}

#[test]
fn le_jour_change_a_la_relecture() {
    let (_tmp, mut p, _rx) = par_date();
    let jeudi = Jour {
        jour: 24,
        ..MERCREDI
    };
    assert!(p.poser_le_jour(jeudi));
    assert!(!p.poser_le_jour(jeudi));
    let montres = montres(&p);
    let titres: Vec<&str> = montres.iter().map(|(titre, _)| titre.as_str()).collect();
    assert_eq!(titres, ["Cette semaine", "Ce mois-ci"]);
    // Le dossier retient ses groupes, pas leur jour.
    let retenu = vues::avec_retenues(|vues| vues.de(&p.emplacement()));
    assert_eq!(retenu.tri.groupe, Groupement::Date(Jour::default()));

    let vendredi = Jour {
        jour: 25,
        ..MERCREDI
    };
    jour::fixer(vendredi);
    p.actualiser();
    assert_eq!(p.tri().groupe, Groupement::Date(vendredi));
}
