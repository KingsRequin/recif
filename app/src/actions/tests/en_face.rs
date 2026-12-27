//! Ce que F7 et F8 demandent au chantier : un envoi qui attend un renommage le suit (R636), deux
//! envois des mêmes fichiers se font l'un après l'autre (R668), et rien ne se perd quand le dossier
//! d'en face n'est plus là.

use super::*;

/// Lance le renommage retenu de `C:\a\n.txt` en `nouveau.txt`, puis `depots` qui l'attendent.
fn renommage_puis(b: &mut Banc, depots: Vec<Depot>) {
    b.fictif.retenir.set(true);
    let n = PathBuf::from(r"C:\a\n.txt");
    let _ = b.chantier.renommer(FENETRE, n, "nouveau.txt".into());
    for depot in depots {
        let _ = b.chantier.deposer(depot);
    }
    b.deja_la();
    assert_eq!(b.fictif.demandes.borrow().len(), 1, "le renommage d'abord");
}

/// Finit ce qui est retenu, et ce qui part ensuite ; rend les demandes venues après le renommage.
fn finir(b: &mut Banc) -> Vec<Demande> {
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos();
    b.fictif.demandes.borrow()[1..].to_vec()
}

#[test]
fn un_depot_en_attente_suit_le_renommage() {
    let mut b = simule();
    let a = PathBuf::from(r"C:\a");
    let d = PathBuf::from(r"C:\d");
    // Le nom en cours de renommage, écrit autrement, puis un voisin.
    let sources = vec![a.join("N.TXT"), a.join("x.txt")];
    let envoi = depot(sources, d.clone(), EffetsDepot::DEPLACEMENT);
    renommage_puis(&mut b, vec![envoi]);
    assert_eq!(
        finir(&mut b),
        [Demande::Deplacer {
            sources: vec![a.join("nouveau.txt"), a.join("x.txt")],
            dossier: d,
        }]
    );
}

#[test]
fn renommage_echoue_les_sources_restent() {
    let mut b = simule();
    // Windows n'a rien renommé.
    b.fictif.bilans.borrow_mut().push_back(Bilan::default());
    let (n, d) = (PathBuf::from(r"C:\a\n.txt"), PathBuf::from(r"C:\d"));
    let envoi = depot(vec![n.clone()], d.clone(), EffetsDepot::COPIE);
    renommage_puis(&mut b, vec![envoi]);
    assert_eq!(
        finir(&mut b),
        [Demande::Copier {
            sources: vec![n],
            dossier: d,
        }]
    );
}

#[test]
fn le_dossier_qui_recoit_suit_aussi_son_renommage() {
    // Le dossier `D` se renomme pendant que l'envoi vers lui attend.
    let mut b = simule();
    b.fictif.retenir.set(true);
    let ancien = PathBuf::from(r"C:\d");
    let _ = b.chantier.renommer(FENETRE, ancien.clone(), "e".into());
    let x = PathBuf::from(r"C:\a\x.txt");
    let envoi = depot(
        vec![x.clone()],
        ancien.join("sous"),
        EffetsDepot::DEPLACEMENT,
    );
    let _ = b.chantier.deposer(envoi);
    b.deja_la();
    assert_eq!(
        finir(&mut b),
        [Demande::Deplacer {
            sources: vec![x],
            dossier: PathBuf::from(r"C:\e\sous"),
        }]
    );
}

#[test]
fn deux_envois_des_memes_fichiers_se_suivent() {
    // Rien n'est montré par l'aperçu : le premier est déjà parti quand le second est demandé.
    let mut b = simule();
    b.fictif.retenir.set(true);
    let (x, d) = (PathBuf::from(r"C:\a\x.txt"), PathBuf::from(r"C:\d"));
    for effet in [EffetsDepot::COPIE, EffetsDepot::DEPLACEMENT] {
        let _ = b.chantier.deposer(depot(vec![x.clone()], d.clone(), effet));
    }
    b.deja_la();
    assert_eq!(b.fictif.demandes.borrow().len(), 1, "la copie seule");
    // Ctrl+Z ne passe pas entre les deux.
    let refus = b.chantier.annuler(FENETRE);
    assert_eq!(avis(&refus).len(), 1, "{refus:?}");
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos();
    let demandes = b.fictif.demandes.borrow();
    assert_eq!(demandes.len(), 2);
    assert!(matches!(demandes[1], Demande::Deplacer { .. }));
}

#[test]
fn deux_f8_de_suite_deplacent_une_fois_et_se_defont() {
    let mut t = sur_disque();
    let x = t.fichier(r"a\x.txt", "x");
    let d = t.dossier("d");
    for _ in 0..2 {
        let envoi = depot(vec![x.clone()], d.clone(), EffetsDepot::DEPLACEMENT);
        let _ = t.chantier().deposer(envoi);
    }
    let dits = avis(&t.banc.au_repos());
    // Le second n'a plus rien à faire : son fichier vient d'arriver là où il l'envoyait.
    assert_eq!(dits, ["1 élément déplacé ici."]);
    assert_eq!(fs::read_to_string(d.join("x.txt")).unwrap(), "x");
    // Ctrl+Z défait le premier, le seul qui a déplacé quelque chose.
    let _ = t.chantier().annuler(FENETRE);
    t.banc.au_repos();
    assert_eq!(fs::read_to_string(&x).unwrap(), "x");
    assert!(noms(&d).is_empty());
}

#[test]
fn le_dossier_d_en_face_disparu_rien_ne_se_perd() {
    for effet in [EffetsDepot::COPIE, EffetsDepot::DEPLACEMENT] {
        let mut t = sur_disque();
        let x = t.fichier(r"a\x.txt", "x");
        let d = t.dossier("d");
        fs::remove_dir(&d).unwrap();
        let _ = t.chantier().deposer(depot(vec![x.clone()], d, effet));
        let dits = avis(&t.banc.au_repos());
        assert_eq!(dits.len(), 1, "l'échec se dit : {dits:?}");
        assert_eq!(fs::read_to_string(&x).unwrap(), "x");
        assert_eq!(noms(&t.racine), ensemble(["a"]), "ni dossier ni fichier né");
        assert_eq!(t.chantier().annulable(), None);
    }
}

#[test]
fn rien_a_envoyer_en_face() {
    // Il faut un choix, et en face un autre dossier, visible et lu (R617).
    let envoyer = |choisis, en_face| {
        let c = Contexte {
            choisis,
            en_face,
            ..Contexte::default()
        };
        [Action::CopierEnFace, Action::DeplacerEnFace].map(|a| disponible(a, &c))
    };
    assert_eq!(envoyer(0, true), [false; 2]);
    assert_eq!(envoyer(1, false), [false; 2]);
    assert_eq!(envoyer(1, true), [true; 2]);
    assert_eq!(envoyer(3, true), [true; 2]);
}

#[test]
fn ouvrir_en_face_ne_vaut_que_pour_un_dossier_seul() {
    // En simple aussi : le second panneau s'ouvre (R621).
    let ouvrir = |choisis, dossiers_choisis| {
        let c = Contexte {
            choisis,
            dossiers_choisis,
            ..Contexte::default()
        };
        disponible(Action::OuvrirEnFace, &c)
    };
    assert!(ouvrir(1, 1));
    assert!(!ouvrir(0, 0) && !ouvrir(1, 0) && !ouvrir(2, 2));
}
