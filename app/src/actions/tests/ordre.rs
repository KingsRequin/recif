//! L'ordre des opérations liées quand les aperçus en retiennent une (R480).

use std::cell::Cell;

use super::*;

/// Donne à `banc` un chantier dont les aperçus tiennent les fichiers tant que ce qu'il rend est vrai.
fn retenir(banc: &mut Banc) -> Rc<Cell<bool>> {
    let (envoi, reception) = mpsc::channel();
    banc.reception = reception;
    let retour = Arc::new(move |nouvelle| {
        let _ = envoi.send(nouvelle);
    });
    let tenus = Rc::new(Cell::new(true));
    let lacher = {
        let tenus = Rc::clone(&tenus);
        Box::new(move |_, _: &[PathBuf]| tenus.get())
    };
    banc.chantier = Chantier::avec_apercus(retour, lacher);
    tenus
}

struct Retenu {
    t: SurDisque,
    tenus: Rc<Cell<bool>>,
}

fn retenu() -> Retenu {
    let mut t = sur_disque();
    let tenus = retenir(&mut t.banc);
    Retenu { t, tenus }
}

impl Retenu {
    /// Les aperçus lâchent ce qu'attend l'opération `id`, puis tout finit ; rend les avis.
    fn lacher(&mut self, id: u64) -> Vec<String> {
        self.tenus.set(false);
        self.t.chantier().partir(id);
        avis(&self.t.banc.au_repos())
    }
}

#[test]
fn le_nom_libere_se_reprend_apres_la_suppression() {
    let mut r = retenu();
    let ancien =
        r.t.fichier(r"ancien\vieux.txt", "vieux")
            .parent()
            .unwrap()
            .to_owned();
    let neuf =
        r.t.fichier(r"neuf\neuf.txt", "neuf")
            .parent()
            .unwrap()
            .to_owned();
    let _ =
        r.t.chantier()
            .supprimer(FENETRE, vec![ancien.clone()], true);
    r.tenus.set(false);
    let _ = r.t.chantier().renommer(FENETRE, neuf, "ANCIEN".into());
    let _ = r.t.banc.deja_la();
    assert!(ancien.join("vieux.txt").exists(), "rien n'est parti");
    // Une minuterie qui la croirait seule ne la fait pas partir.
    r.t.chantier().partir(2);
    r.lacher(1);
    assert_eq!(noms(&r.t.racine), ensemble(["ANCIEN"]));
    assert_eq!(noms(&ancien), ensemble(["neuf.txt"]));
}

#[test]
fn un_collage_attend_la_suppression_du_meme_nom() {
    let mut b = simule();
    let tenus = retenir(&mut b);
    let cibles = vec![PathBuf::from(r"C:\d\A.txt")];
    let _ = b.chantier.supprimer(FENETRE, cibles.clone(), false);
    tenus.set(false);
    let (sources, dossier) = (vec![PathBuf::from(r"C:\s\a.txt")], PathBuf::from(r"C:\d"));
    let copie = depot(sources.clone(), dossier.clone(), EffetsDepot::COPIE);
    let _ = b.chantier.deposer(copie);
    assert!(b.fictif.demandes.borrow().is_empty());
    b.chantier.partir(1);
    b.au_repos();
    assert_eq!(
        *b.fictif.demandes.borrow(),
        [
            Demande::Corbeille { cibles },
            Demande::Copier { sources, dossier }
        ]
    );
}

#[test]
fn une_creation_attend_le_renommage_qui_libere_son_nom() {
    let mut r = retenu();
    let ici = r.t.fichier("Nouveau.txt", "vieux");
    let _ =
        r.t.chantier()
            .renommer(FENETRE, ici.clone(), "b.txt".into());
    r.tenus.set(false);
    let racine = r.t.racine.clone();
    let _ =
        r.t.chantier()
            .creer(FENETRE, racine, Genre::FichierTexte, "Nouveau.txt".into());
    r.lacher(1);
    assert_eq!(noms(&r.t.racine), ensemble(["Nouveau.txt", "b.txt"]));
    assert_eq!(fs::read_to_string(ici).unwrap(), "");
}

#[test]
fn trois_operations_liees_se_suivent() {
    let mut r = retenu();
    let a = r.t.fichier(r"d\a.txt", "a");
    let d = r.t.chemin("d");
    let _ = r.t.chantier().renommer(FENETRE, a, "b.txt".into());
    r.tenus.set(false);
    let _ =
        r.t.chantier()
            .renommer(FENETRE, d.join("b.txt"), "c.txt".into());
    // Le dossier au-dessus attend les deux.
    let _ = r.t.chantier().renommer(FENETRE, d, "e".into());
    let _ = r.t.banc.deja_la();
    assert_eq!(noms(&r.t.racine), ensemble(["d"]));
    r.lacher(1);
    assert_eq!(noms(&r.t.racine), ensemble(["e"]));
    assert_eq!(noms(&r.t.chemin("e")), ensemble(["c.txt"]));
    assert!(!r.t.chantier().occupe());
}

#[test]
fn une_operation_sans_rapport_part_tout_de_suite() {
    let mut r = retenu();
    let a = r.t.fichier("a.txt", "a");
    let b = r.t.fichier("b.txt", "b");
    let _ = r.t.chantier().supprimer(FENETRE, vec![a.clone()], true);
    r.tenus.set(false);
    let _ = r.t.chantier().renommer(FENETRE, b, "c.txt".into());
    let limite = Instant::now() + GARDE_FOU;
    while !r.t.chemin("c.txt").exists() {
        assert!(Instant::now() < limite, "elle attend");
        let _ = r.t.banc.deja_la();
        std::thread::yield_now();
    }
    assert!(a.exists() && r.t.chantier().occupe());
    r.lacher(1);
    assert_eq!(noms(&r.t.racine), ensemble(["c.txt"]));
}

#[test]
fn la_suivante_part_aussi_apres_un_arret_ou_un_echec() {
    // Arrêtée.
    let mut r = retenu();
    let a = r.t.fichier("a.txt", "a");
    let _ = r.t.chantier().renommer(FENETRE, a.clone(), "b.txt".into());
    r.tenus.set(false);
    let _ = r.t.chantier().renommer(FENETRE, a.clone(), "c.txt".into());
    r.t.chantier().arreter(1);
    r.lacher(1);
    assert_eq!(noms(&r.t.racine), ensemble(["c.txt"]));

    // Ratée : son fichier est parti.
    let mut r = retenu();
    let a = r.t.chemin("a.txt");
    let _ = r.t.chantier().renommer(FENETRE, a, "b.txt".into());
    r.tenus.set(false);
    let racine = r.t.racine.clone();
    let _ =
        r.t.chantier()
            .creer(FENETRE, racine, Genre::FichierTexte, "b.txt".into());
    r.lacher(1);
    assert_eq!(noms(&r.t.racine), ensemble(["b.txt"]));
}

#[test]
fn arreter_celle_qui_attend_ne_fait_pas_attendre() {
    let mut r = retenu();
    let a = r.t.fichier("a.txt", "a");
    let _ = r.t.chantier().renommer(FENETRE, a.clone(), "b.txt".into());
    let _ = r.t.chantier().renommer(FENETRE, a, "c.txt".into());
    r.t.chantier().arreter(2);
    let limite = Instant::now() + GARDE_FOU;
    while r.t.chantier().libelles_en_cours().len() > 1 {
        assert!(Instant::now() < limite, "elle attend encore la première");
        let _ = r.t.banc.deja_la();
        std::thread::yield_now();
    }
    r.lacher(1);
    assert_eq!(noms(&r.t.racine), ensemble(["b.txt"]));
}
