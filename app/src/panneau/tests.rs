//! Les tests du panneau, sur de vrais dossiers temporaires : lecture, navigation, recherche,
//! surveillance et tri.

use super::*;

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use recif_core::noms::ErreurNom;
use recif_core::selection::Modificateurs;
use recif_core::tri::{Colonne, Tri};

use crate::actions::chantier::{Chantier, Suite};
use crate::contenu::Ecart;
use crate::exterieur::{self, Exterieur, Fictif};
use recif_sys::essais::jonction;
use recif_sys::liste::{ErreurListe, vraie_casse};
use recif_sys::operations::Genre;
use recif_sys::surveillance::Changement;

use crate::vues;

thread_local! {
    /// Combien de fois un dossier lu a été parcouru (`Panneau::dans_le_dossier`).
    pub(super) static PARCOURS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn panneau() -> (Panneau, Receiver<Lecture>) {
    let (envoi, reception) = mpsc::channel();
    let retour: Retour<Lecture> = Arc::new(move |l| {
        let _ = envoi.send(l);
    });
    (Panneau::new(retour), reception)
}

/// Applique les réponses des ouvriers jusqu'à la fin de la lecture en cours.
fn attendre(p: &mut Panneau, reception: &Receiver<Lecture>) {
    loop {
        let lecture = reception
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse de l'ouvrier");
        let fin = matches!(lecture, Lecture::Fin { generation, .. } if generation == p.generation);
        p.recevoir(lecture);
        if fin {
            return;
        }
    }
}

fn noms(p: &Panneau) -> Vec<String> {
    p.contenu()
        .entrees()
        .iter()
        .map(|e| e.nom.to_str().expect("nom en UTF-8").to_owned())
        .collect()
}

fn texte_cherche(p: &Panneau) -> Option<&str> {
    p.recherche().map(|recherche| recherche.texte.as_str())
}

/// Le chemin du pas actuel de l'historique.
fn chemin_du_pas(p: &Panneau) -> Option<&PathBuf> {
    p.historique.actuel().map(|lieu| &lieu.chemin)
}

/// Le chemin tel que le disque l'écrit (`%TEMP%` s'écrit souvent en noms courts 8.3, que la
/// lecture remplace par les noms longs).
fn texte(chemin: &Path) -> PathBuf {
    vraie_casse(chemin).expect("chemin existant")
}

fn remplir(dossier: &Path, dossiers: &[&str], fichiers: &[&str]) {
    for d in dossiers {
        fs::create_dir(dossier.join(d)).unwrap();
    }
    for f in fichiers {
        fs::write(dossier.join(f), b"x").unwrap();
    }
}

#[test]
fn aller_remplit_les_entrees_triees() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["z", "c"], &["b.txt", "a 10.txt", "a 2.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    assert_eq!(p.emplacement(), texte(tmp.path()));
    assert_eq!(noms(&p), ["c", "z", "a 2.txt", "a 10.txt", "b.txt"]);
    assert_eq!(p.erreur, None);
}

#[test]
fn precedent_puis_suivant_reviennent_aux_bons_dossiers() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["A", "B"], &[]);
    remplir(&tmp.path().join("A"), &[], &["dans-a.txt"]);
    remplir(&tmp.path().join("B"), &[], &["dans-b.txt"]);
    let (a, b) = (texte(&tmp.path().join("A")), texte(&tmp.path().join("B")));
    let (mut p, rx) = panneau();
    assert!(!p.precedent(), "rien avant le premier dossier");
    p.aller(&a);
    attendre(&mut p, &rx);
    p.aller(&b);
    attendre(&mut p, &rx);

    assert!(p.precedent());
    attendre(&mut p, &rx);
    assert_eq!(p.emplacement(), a);
    assert_eq!(noms(&p), ["dans-a.txt"]);
    assert!(!p.precedent());

    assert!(p.suivant());
    attendre(&mut p, &rx);
    assert_eq!(p.emplacement(), b);
    assert_eq!(noms(&p), ["dans-b.txt"]);
    assert!(!p.suivant());
}

#[test]
fn parent_remonte_et_choisit_le_dossier_quitte() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["x", "y", "z"], &["f.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(&tmp.path().join("y")));
    attendre(&mut p, &rx);

    assert!(p.parent());
    attendre(&mut p, &rx);
    assert_eq!(p.emplacement(), texte(tmp.path()));
    assert_eq!(noms(&p), ["x", "y", "z", "f.txt"]);
    assert!(p.contenu().selection.est_choisi(OsStr::new("y")));
    assert_eq!(p.contenu().selection.bilan().0, 1);
    assert_eq!(p.contenu().curseur(), Some(1));
    // Et l'historique garde le chemin parcouru.
    assert!(p.precedent());
    attendre(&mut p, &rx);
    assert_eq!(p.emplacement(), texte(&tmp.path().join("y")));
}

#[test]
fn parent_de_la_racine_ne_va_nulle_part() {
    let (mut p, rx) = panneau();
    p.aller(Path::new(r"C:\"));
    attendre(&mut p, &rx);
    let generation = p.generation;
    assert!(!p.parent());
    assert_eq!(p.emplacement(), Path::new(r"C:\"));
    assert_eq!(p.generation, generation);
}

#[test]
fn dossier_absent_message_clair_et_precedent_possible() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["la.txt"]);
    let absent = texte(tmp.path()).join("parti");
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);

    p.aller(&absent);
    attendre(&mut p, &rx);
    assert_eq!(p.erreur, Some(ErreurListe::Introuvable));
    assert_eq!(
        p.emplacement(),
        absent,
        "l'emplacement demandé reste affiché"
    );
    assert!(p.contenu().entrees().is_empty());
    assert!(p.historique.peut_reculer());

    assert!(p.precedent());
    attendre(&mut p, &rx);
    assert_eq!(p.erreur, None);
    assert_eq!(noms(&p), ["la.txt"]);
}

#[test]
fn chaque_aller_augmente_la_generation() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["A", "B"], &[]);
    let (a, b) = (texte(&tmp.path().join("A")), texte(&tmp.path().join("B")));
    let (mut p, rx) = panneau();
    let mut avant = p.generation;
    // Deux dossiers en alternance : chaque `aller` est un vrai pas, pas une relecture.
    for (i, chemin) in [&a, &b, &a].into_iter().enumerate() {
        p.aller(chemin);
        assert!(p.generation > avant);
        avant = p.generation;
        attendre(&mut p, &rx);
        assert_eq!(&p.emplacement(), chemin);
        assert_eq!(p.historique.peut_reculer(), i > 0);
    }
}

#[test]
fn chemin_tape_prend_la_vraie_casse_sans_pas_de_plus() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["Dossier"], &[]);
    remplir(&tmp.path().join("Dossier"), &[], &["dedans.txt"]);
    let vrai = texte(&tmp.path().join("Dossier"));
    let (mut p, rx) = panneau();
    p.aller(Path::new(&vrai.to_string_lossy().to_lowercase()));
    attendre(&mut p, &rx);
    assert_eq!(p.emplacement(), vrai);
    assert_eq!(chemin_du_pas(&p), Some(&vrai));
    assert_eq!(noms(&p), ["dedans.txt"]);

    // Le même dossier, autrement écrit : une relecture, pas un pas de plus.
    let generation = p.generation;
    p.aller(Path::new(&vrai.to_string_lossy().to_uppercase()));
    assert!(p.generation > generation);
    attendre(&mut p, &rx);
    assert!(!p.historique.peut_reculer());
    assert_eq!(p.emplacement(), vrai);
}

#[test]
fn lots_filtres_a_mesure_quand_la_recherche_est_ouverte() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a1.txt", "b1.txt", "a2.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    // La recherche s'ouvre avant ou pendant l'arrivée des lots.
    p.filtrer("A");
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["a1.txt", "a2.txt"]);
    p.filtrer("");
    assert_eq!(noms(&p), ["a1.txt", "a2.txt", "b1.txt"]);
    p.filtrer("b");
    assert_eq!(noms(&p), ["b1.txt"]);
    p.fermer_recherche();
    assert_eq!(noms(&p), ["a1.txt", "a2.txt", "b1.txt"]);
}

#[test]
fn reponse_d_une_generation_passee_jetee() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["vrai.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    let ancienne = p.generation;
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);

    let perime = Lecture::Lot {
        generation: ancienne,
        tri: Tri::default(),
        entrees: vec![Entree {
            nom: "fantome.txt".into(),
            ..Entree::default()
        }],
    };
    assert!(!p.recevoir(perime));
    let fin_perimee = Lecture::Fin {
        generation: ancienne,
        resultat: Err(ErreurListe::AccesRefuse),
        bilan: None,
    };
    assert!(!p.recevoir(fin_perimee));
    assert_eq!(noms(&p), ["vrai.txt"]);
    assert_eq!(p.erreur, None);
}

#[test]
fn actualiser_garde_la_liste_puis_la_remplace_selection_gardee() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "b.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.choisir(|s, l| s.cliquer(l, 1, Modificateurs::default()));

    fs::write(tmp.path().join("c.txt"), b"x").unwrap();
    fs::remove_file(tmp.path().join("a.txt")).unwrap();
    p.actualiser();
    assert_eq!(noms(&p), ["a.txt", "b.txt"], "rien ne bouge avant la fin");
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["b.txt", "c.txt"]);
    assert!(p.contenu().selection.est_choisi(OsStr::new("b.txt")));
    assert_eq!(p.contenu().curseur(), Some(0));
    assert!(
        !p.historique.peut_reculer(),
        "actualiser n'ajoute pas de pas"
    );
}

#[test]
fn recherche_filtre_par_nom_et_retire_la_selection_cachee() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(
        tmp.path(),
        &["Téléchargements"],
        &["autre.txt", "telecharge.zip"],
    );
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.choisir(|s, l| s.cliquer(l, 1, Modificateurs::default()));
    assert!(p.contenu().selection.est_choisi(OsStr::new("autre.txt")));

    p.ouvrir_recherche();
    assert_eq!(texte_cherche(&p), Some(""));
    assert_eq!(
        p.contenu().entrees().len(),
        3,
        "une recherche vide ne cache rien"
    );
    assert_eq!(p.total_du_dossier(), None);
    p.filtrer("TELECH");
    assert_eq!(noms(&p), ["Téléchargements", "telecharge.zip"]);
    assert_eq!(p.total_du_dossier(), Some(3), "2 résultats sur 3");
    assert!(
        !p.contenu().selection.est_choisi(OsStr::new("autre.txt")),
        "R10 : sélection recalée"
    );

    p.fermer_recherche();
    assert_eq!(p.recherche(), None);
    assert_eq!(p.contenu().entrees().len(), 3);
    assert_eq!(p.total_du_dossier(), None);
}

#[test]
fn aller_ferme_la_recherche() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["sous"], &["x.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.filtrer("x");
    p.aller(&texte(&tmp.path().join("sous")));
    assert_eq!(p.recherche(), None);
    attendre(&mut p, &rx);
}

/// Applique les réponses des ouvriers (lectures, surveillance) jusqu'à ce que `fini` soit
/// vrai.
fn attendre_que(p: &mut Panneau, reception: &Receiver<Lecture>, fini: impl Fn(&Panneau) -> bool) {
    while !fini(p) {
        let lecture = reception
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse d'un ouvrier");
        p.recevoir(lecture);
    }
}

#[test]
fn surveillance_suit_le_dossier_selection_gardee_par_nom() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "b.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.choisir(|s, l| s.cliquer(l, 1, Modificateurs::default()));
    p.partage().borrow_mut().prendre_ecarts();

    fs::write(tmp.path().join("0.txt"), b"x").unwrap();
    fs::rename(tmp.path().join("a.txt"), tmp.path().join("z.txt")).unwrap();
    attendre_que(&mut p, &rx, |p| noms(p) == ["0.txt", "b.txt", "z.txt"]);
    // Seules les lignes touchées changent : la liste ne se refait pas d'un bloc.
    let ecarts = p.partage().borrow_mut().prendre_ecarts();
    assert!(!ecarts.is_empty(), "{ecarts:?}");
    assert!(!ecarts.contains(&Ecart::Tout), "{ecarts:?}");
    assert!(p.contenu().selection.est_choisi(OsStr::new("b.txt")));
    assert_eq!(p.contenu().curseur(), Some(1));

    // Un fichier choisi renommé reste choisi sous son nouveau nom.
    fs::rename(tmp.path().join("b.txt"), tmp.path().join("c.txt")).unwrap();
    attendre_que(&mut p, &rx, |p| noms(p) == ["0.txt", "c.txt", "z.txt"]);
    assert!(p.contenu().selection.est_choisi(OsStr::new("c.txt")));
    assert_eq!(p.contenu().selection.bilan().0, 1);
}

#[test]
fn surveillance_respecte_la_recherche_ouverte() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["photo-a.png"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.filtrer("photo");
    fs::write(tmp.path().join("autre.txt"), b"x").unwrap();
    fs::write(tmp.path().join("photo-b.png"), b"x").unwrap();
    attendre_que(&mut p, &rx, |p| noms(p) == ["photo-a.png", "photo-b.png"]);
    p.fermer_recherche();
    assert_eq!(noms(&p), ["autre.txt", "photo-a.png", "photo-b.png"]);
}

/// Une salve de la surveillance en place, telle que l'ouvrier la remet.
fn salve(p: &Panneau, changements: Vec<Changement>, lus: &[(&str, &str, u64)]) -> Lecture {
    Lecture::Changements {
        generation: p.suivi.generation(),
        changements,
        lus: lus
            .iter()
            .map(|&(signale, nom, taille)| {
                let entree = Entree {
                    nom: nom.into(),
                    taille,
                    ..Entree::default()
                };
                (OsString::from(signale), entree)
            })
            .collect(),
    }
}

#[test]
fn salve_ne_refait_que_les_lignes_touchees() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "b.txt", "c.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.partage().borrow_mut().prendre_ecarts();

    // Modifié sans changer de rang (tri par nom) : sa ligne seule.
    let modifie = salve(
        &p,
        vec![Changement::Modifie("b.txt".into())],
        &[("b.txt", "b.txt", 99)],
    );
    assert!(p.recevoir(modifie));
    assert_eq!(
        p.partage().borrow_mut().prendre_ecarts(),
        [Ecart::Change(1)]
    );
    assert_eq!(p.contenu().entrees()[1].taille, 99);

    // Ajouté puis supprimé : une ligne arrive à son rang, une autre part.
    let ajoute = salve(
        &p,
        vec![
            Changement::Ajoute("ab.txt".into()),
            Changement::Supprime("c.txt".into()),
        ],
        &[("ab.txt", "ab.txt", 1)],
    );
    assert!(p.recevoir(ajoute));
    assert_eq!(
        p.partage().borrow_mut().prendre_ecarts(),
        [Ecart::Retire(2), Ecart::Ajoute(1)]
    );
    assert_eq!(noms(&p), ["a.txt", "ab.txt", "b.txt"]);
}

#[test]
fn bilan_de_la_selection_suit_un_fichier_choisi_qui_grandit() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "b.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.choisir(|s, l| s.tout(l));
    assert_eq!(p.contenu().selection.bilan(), (2, Some(2)));

    let grandi = salve(
        &p,
        vec![Changement::Modifie("b.txt".into())],
        &[("b.txt", "b.txt", 5000)],
    );
    assert!(p.recevoir(grandi));
    assert_eq!(p.contenu().selection.bilan(), (2, Some(5001)));

    let parti = salve(&p, vec![Changement::Supprime("a.txt".into())], &[]);
    assert!(p.recevoir(parti));
    assert_eq!(p.contenu().selection.bilan(), (1, Some(5000)));
}

#[test]
fn toute_salve_dit_que_le_dossier_a_change_sur_le_disque() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    assert!(!p.prendre_salve(), "une lecture n'est pas une salve");

    // Appliquée.
    let modifie = salve(
        &p,
        vec![Changement::Modifie("a.txt".into())],
        &[("a.txt", "a.txt", 9)],
    );
    assert!(p.recevoir(modifie));
    assert!(p.prendre_salve());
    assert!(!p.prendre_salve(), "prise une seule fois");

    // Débordement (une grosse copie) : la liste ne change pas encore, le dossier se relit.
    let deborde = salve(&p, vec![Changement::ARelire], &[]);
    assert!(!p.recevoir(deborde));
    assert!(p.lit_encore());
    assert!(p.prendre_salve());

    // Différée pendant cette relecture, puis appliquée à sa fin.
    let differee = salve(
        &p,
        vec![Changement::Modifie("a.txt".into())],
        &[("a.txt", "a.txt", 12)],
    );
    assert!(!p.recevoir(differee));
    assert!(p.prendre_salve(), "différée");
    attendre(&mut p, &rx);
    assert!(p.prendre_salve(), "appliquée à la fin de la lecture");
}

/// Deux salves pendant une même lecture : la seconde ne connaît le fichier que par son nom court.
#[test]
fn un_nom_court_remplace_ce_que_disait_le_nom_long() {
    const LONG: &str = "Nouveau document.txt";
    const COURT: &str = "NOUVEA~1.TXT";
    let lu = |taille| Entree {
        nom: LONG.into(),
        taille,
        ..Entree::default()
    };
    let modifie = |nom: &str| vec![Changement::Modifie(nom.into())];
    let depart = || {
        let mut suivi = Suivi::default();
        suivi.differer(modifie(LONG), HashMap::from([(LONG.into(), lu(1))]));
        suivi
    };

    // La liste, qui montrait ce fichier, une fois ces salves appliquées : ses noms et leur taille.
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &[LONG]);
    let finale = |(changements, lus): (Vec<Changement>, HashMap<OsString, Entree>)| {
        let (mut p, rx) = panneau();
        p.aller(&texte(tmp.path()));
        attendre(&mut p, &rx);
        assert_eq!(noms(&p), [LONG]);
        p.changer(changements, lus);
        let contenu = p.contenu();
        let lignes = contenu.entrees().iter();
        (lignes.map(|e| (e.nom.clone(), e.taille))).collect::<Vec<_>>()
    };

    let mut suivi = depart();
    suivi.differer(modifie(COURT), HashMap::from([(COURT.into(), lu(2))]));
    let Apres::Appliquer((changements, lus)) = suivi.apres_lecture() else {
        panic!("rien à relire");
    };
    assert_eq!(lus, HashMap::from([(COURT.into(), lu(2))]));
    assert_eq!(finale((changements, lus)), [(LONG.into(), 2)]);

    // Parti ou caché, il n'a pas été relu : son nom long ne se devine pas.
    let mut suivi = depart();
    suivi.differer(modifie(COURT), HashMap::new());
    assert!(matches!(suivi.apres_lecture(), Apres::Relire));

    // Lu une première fois sous son nom court, il se reconnaît.
    let mut suivi = depart();
    suivi.differer(modifie(COURT), HashMap::from([(COURT.into(), lu(2))]));
    suivi.differer(modifie(COURT), HashMap::new());
    let Apres::Appliquer((changements, lus)) = suivi.apres_lecture() else {
        panic!("rien à relire");
    };
    assert_eq!(lus, HashMap::new());
    assert_eq!(finale((changements, lus)), []);
}

#[test]
fn salve_sous_un_nom_court_sans_doublon_ni_fantome() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "Nouveau document.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);

    // Signalé sous son nom court, relu sous son nom long : la ligne change, pas de doublon.
    let court = salve(
        &p,
        vec![Changement::Modifie("NOUVEA~1.TXT".into())],
        &[("NOUVEA~1.TXT", "Nouveau document.txt", 42)],
    );
    p.partage().borrow_mut().prendre_ecarts();
    assert!(p.recevoir(court));
    assert_eq!(noms(&p), ["a.txt", "Nouveau document.txt"]);
    assert_eq!(p.contenu().entrees()[1].taille, 42);

    // Supprimé sous son nom court : la liste ne le retrouve pas, le dossier se relit.
    let parti = salve(&p, vec![Changement::Supprime("NOUVEA~1.TXT".into())], &[]);
    assert!(!p.recevoir(parti));
    assert!(p.lit_encore(), "une relecture est partie");
}

#[test]
fn dossier_regarde_puis_supprime_dit_qu_il_n_existe_plus() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["regarde"], &[]);
    remplir(&tmp.path().join("regarde"), &[], &["f.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(&tmp.path().join("regarde")));
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["f.txt"]);

    fs::remove_dir_all(tmp.path().join("regarde")).unwrap();
    attendre_que(&mut p, &rx, |p| p.erreur.is_some());
    assert_eq!(p.erreur, Some(ErreurListe::Introuvable));
    assert!(p.contenu().entrees().is_empty());
}

#[test]
fn trier_par_une_colonne_puis_inverser() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["dossier"], &["a.txt", "b.png"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["dossier", "a.txt", "b.png"]);
    p.choisir(|s, l| s.cliquer(l, 1, Modificateurs::default()));

    p.trier_par(Colonne::Type);
    assert_eq!(p.tri().colonne, Colonne::Type);
    assert!(p.tri().croissant);
    // « Image PNG » passe avant « Texte » ; les dossiers restent en tête.
    assert_eq!(noms(&p), ["dossier", "b.png", "a.txt"]);
    assert_eq!(p.contenu().curseur(), Some(2), "la sélection suit le nom");
    p.trier_par(Colonne::Type);
    assert!(!p.tri().croissant);
    assert_eq!(noms(&p), ["dossier", "a.txt", "b.png"]);
    assert!(p.contenu().selection.est_choisi(OsStr::new("a.txt")));
    assert_eq!(p.contenu().curseur(), Some(1));
}

/// Vrai si le dossier s'ouvre sans partage : plus aucune poignée n'y est ouverte.
fn ouverture_exclusive(dossier: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_LIST_DIRECTORY, sans partage, FILE_FLAG_BACKUP_SEMANTICS (un dossier).
    fs::OpenOptions::new()
        .access_mode(0x1)
        .share_mode(0)
        .custom_flags(0x0200_0000)
        .open(dossier)
        .is_ok()
}

#[test]
fn suspendre_coupe_la_surveillance_et_fait_taire_la_lecture() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    assert!(
        !ouverture_exclusive(tmp.path()),
        "la surveillance tient le dossier"
    );

    p.suspendre();
    // La surveillance s'arrête sur un ouvrier : la poignée tombe peu après.
    let fin = std::time::Instant::now() + Duration::from_secs(2);
    while !ouverture_exclusive(tmp.path()) {
        assert!(std::time::Instant::now() < fin, "poignée encore ouverte");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(noms(&p), ["a.txt"], "la liste reste telle quelle");

    // Une relecture en cours se tait : ce qu'elle rapporte encore est jeté.
    p.actualiser();
    let relecture = p.generation;
    p.suspendre();
    assert!(!p.lit_encore());
    assert_ne!(p.generation, relecture);
    while let Ok(lecture) = rx.recv_timeout(Duration::from_millis(200)) {
        assert!(!p.recevoir(lecture));
    }
}

/// a, U+D800 seul, b, « .txt » : un nom qui n'est pas de l'Unicode valide.
fn nom_casse() -> OsString {
    use std::os::windows::ffi::OsStringExt;
    OsString::from_wide(&[0x61, 0xD800, 0x62, 0x2E, 0x74, 0x78, 0x74])
}

#[test]
fn entrer_dans_un_dossier_hors_unicode() {
    let tmp = tempfile::tempdir().unwrap();
    let dossier = tmp.path().join(nom_casse());
    fs::create_dir(&dossier).unwrap();
    fs::write(dossier.join(nom_casse()), b"x").unwrap();
    let (mut p, rx) = panneau();
    p.aller(tmp.path());
    attendre(&mut p, &rx);
    assert_eq!(p.erreur, None);
    let i = p
        .contenu()
        .entrees()
        .iter()
        .position(|e| e.nom == nom_casse())
        .expect("le dossier est dans la liste, sous son vrai nom");

    // Le chemin réel se construit sur le nom réel, pas sur le texte montré.
    let chemin = p.chemin_de(&nom_casse()).unwrap();
    assert_eq!(chemin, texte(tmp.path()).join(nom_casse()));
    assert!(chemin.is_dir());
    assert_ne!(chemin, texte(tmp.path()).join("a\u{FFFD}b.txt"));
    assert!(p.contenu().entrees()[i].est_dossier);

    p.aller(&chemin);
    attendre(&mut p, &rx);
    assert_eq!(p.erreur, None, "lu sans erreur");
    assert_eq!(p.emplacement(), chemin, "l'emplacement garde ses unités");
    assert_eq!(p.contenu().entrees().len(), 1);
    let seul = p.chemin_de(&p.contenu().entrees()[0].nom).unwrap();
    assert!(seul.exists());

    // Remonter choisit le dossier quitté, par son vrai nom.
    assert!(p.parent());
    attendre(&mut p, &rx);
    assert!(p.contenu().selection.est_choisi(&nom_casse()));
    assert_eq!(p.contenu().curseur(), Some(i));
}

#[test]
fn choisir_plusieurs_noms_a_leur_arrivee() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "z.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.choisir(|s, l| s.cliquer(l, 1, Modificateurs::default()));

    // Rien n'est encore là : la sélection ne bouge pas.
    p.choisir_a_l_arrivee(
        vec!["x.txt".into(), "b.txt".into(), "x.txt".into()],
        true,
        Instant::now(),
    );
    assert!(p.contenu().selection.est_choisi(OsStr::new("z.txt")));
    assert!(!p.prendre_voir_curseur());

    // x arrive seul : il est choisi, et passe en renommage (le premier attendu).
    fs::write(tmp.path().join("x.txt"), b"x").unwrap();
    p.actualiser();
    attendre(&mut p, &rx);
    assert!(p.contenu().selection.est_choisi(OsStr::new("x.txt")));
    assert!(!p.contenu().selection.est_choisi(OsStr::new("z.txt")));
    assert!(p.prendre_voir_curseur());
    assert_eq!(p.prendre_renommage(), Some(OsString::from("x.txt")));
    assert_eq!(p.prendre_renommage(), None, "une seule fois");

    // Puis b : les deux sont choisis, curseur sur x, le premier attendu (b est avant dans la
    // liste).
    fs::write(tmp.path().join("b.txt"), b"x").unwrap();
    p.actualiser();
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["a.txt", "b.txt", "x.txt", "z.txt"]);
    let choisis: Vec<&str> = ["a.txt", "b.txt", "x.txt", "z.txt"]
        .into_iter()
        .filter(|n| p.contenu().selection.est_choisi(OsStr::new(n)))
        .collect();
    assert_eq!(choisis, ["b.txt", "x.txt"]);
    assert_eq!(p.contenu().curseur(), Some(2));
    assert!(p.prendre_voir_curseur());
    assert_eq!(p.prendre_renommage(), None);

    // Tous arrivés : plus rien n'est attendu, la sélection de l'utilisateur tient.
    p.choisir(|s, l| s.cliquer(l, 0, Modificateurs::default()));
    p.actualiser();
    attendre(&mut p, &rx);
    assert!(p.contenu().selection.est_choisi(OsStr::new("a.txt")));
    assert!(!p.contenu().selection.est_choisi(OsStr::new("x.txt")));

    // Les noms déjà là sont choisis tout de suite.
    p.choisir_a_l_arrivee(vec!["z.txt".into()], false, Instant::now());
    assert!(p.contenu().selection.est_choisi(OsStr::new("z.txt")));
    assert!(!p.contenu().selection.est_choisi(OsStr::new("a.txt")));
    assert_eq!(p.prendre_renommage(), None);
}

#[test]
fn choisir_soi_meme_oublie_les_noms_attendus() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "z.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.choisir_a_l_arrivee(vec!["x.txt".into()], true, Instant::now());
    // L'utilisateur choisit avant l'arrivée de x : son choix tient.
    p.choisir(|s, l| s.cliquer(l, 1, Modificateurs::default()));
    fs::write(tmp.path().join("x.txt"), b"x").unwrap();
    p.actualiser();
    attendre(&mut p, &rx);
    assert!(p.contenu().selection.est_choisi(OsStr::new("z.txt")));
    assert!(!p.contenu().selection.est_choisi(OsStr::new("x.txt")));
    assert!(!p.prendre_voir_curseur());
    assert_eq!(p.prendre_renommage(), None, "ni renommage");
}

#[test]
fn chercher_ou_taper_un_chemin_compte_comme_un_geste() {
    // Ctrl+Maj+N, puis Ctrl+F, une frappe dans la recherche ou Ctrl+L avant l'arrivée du
    // dossier créé : l'utilisateur est passé à autre chose, le dossier n'est ni choisi ni mis
    // en renommage à son arrivée.
    // Sans geste (le témoin), le dossier arrive choisi, en renommage.
    let rien: fn(&mut Panneau) = |_| {};
    for (geste, attendu) in [
        (rien, true),
        (Panneau::ouvrir_recherche as fn(&mut Panneau), false),
        (|p: &mut Panneau| p.filtrer(""), false),
        (Panneau::noter_un_geste, false),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        remplir(tmp.path(), &[], &["a.txt"]);
        let (mut p, rx) = panneau();
        p.aller(&texte(tmp.path()));
        attendre(&mut p, &rx);
        // Deux instants pris de suite peuvent être égaux : le lancement est reculé.
        let lancee = Instant::now() - Duration::from_millis(1);
        p.choisir_a_l_arrivee(vec!["x".into()], true, lancee);
        geste(&mut p);
        fs::create_dir(tmp.path().join("x")).unwrap();
        attendre_que(&mut p, &rx, |p| noms(p).contains(&"x".to_owned()));
        assert_eq!(p.contenu().selection.est_choisi(OsStr::new("x")), attendu);
        assert_eq!(p.prendre_renommage().is_some(), attendu, "renommage");
    }
}

#[test]
fn un_choix_fait_pendant_l_operation_tient_a_sa_fin() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "x.txt", "z.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    // Un collage est lancé, puis l'utilisateur choisit z pendant qu'il tourne. Deux instants
    // pris de suite peuvent être égaux (même tic de l'horloge) : le lancement est reculé.
    let lancee = Instant::now() - Duration::from_millis(1);
    p.choisir(|s, l| s.cliquer(l, 2, Modificateurs::default()));
    // Fini : x, déjà là, n'est pas choisi à sa place.
    p.choisir_a_l_arrivee(vec!["x.txt".into()], false, lancee);
    assert!(p.contenu().selection.est_choisi(OsStr::new("z.txt")));
    assert!(!p.contenu().selection.est_choisi(OsStr::new("x.txt")));
    assert!(!p.prendre_voir_curseur());
    // Une opération lancée après ce choix, elle, choisit ce qu'elle a mis.
    p.choisir_a_l_arrivee(vec!["x.txt".into()], false, Instant::now());
    assert!(p.contenu().selection.est_choisi(OsStr::new("x.txt")));
    assert!(!p.contenu().selection.est_choisi(OsStr::new("z.txt")));
}

// --- Renommer sur place et créer (dessin B) ---

/// Choisit `nom` seul, comme un clic sur sa ligne.
fn choisir_seul(p: &mut Panneau, nom: &OsStr) {
    p.choisir(|s, l| {
        let i = l
            .iter()
            .position(|e| e.nom == nom)
            .expect("le nom est montré");
        s.cliquer(l, i, Modificateurs::default());
    });
}

/// Un panneau sur un dossier temporaire qui contient `fichiers`, avec `nom` choisi seul et en
/// renommage.
fn en_renommage(fichiers: &[&str], nom: &str) -> (tempfile::TempDir, Panneau, Receiver<Lecture>) {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], fichiers);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    choisir_seul(&mut p, OsStr::new(nom));
    assert!(p.commencer_renommage().is_some());
    assert_eq!(p.renommage(), Some(OsStr::new(nom)));
    (tmp, p, rx)
}

/// Le texte de la règle 3 : Récif n'écrit jamais « � » à la place d'une unité d'origine.
const NOM_ILLISIBLE: &str = "Ce nom contient un caractère que Récif ne peut pas afficher (\u{FFFD}) : remplacez-le pour renommer.";

#[test]
fn une_operation_qui_finit_pendant_un_renommage_ne_lui_prend_pas_sa_ligne() {
    // Deux collages lancés avant F2 sur a.txt : celui dont les éléments sont attendus, et
    // celui qui finit pendant le renommage. Ni l'un ni l'autre ne choisit ce qu'il a mis : le
    // renommage compte comme un choix de l'utilisateur (R159).
    let (tmp, mut p, rx) = en_renommage(&["a.txt", "z.txt"], "a.txt");
    p.abandonner_nom();
    p.choisir_a_l_arrivee(vec!["x.txt".into()], false, Instant::now());
    // Deux instants pris de suite peuvent être égaux : le lancement est reculé.
    let lancee = Instant::now() - Duration::from_millis(1);
    assert!(p.commencer_renommage().is_some());
    p.choisir_a_l_arrivee(vec!["z.txt".into()], false, lancee);
    assert!(!p.contenu().selection.est_choisi(OsStr::new("z.txt")));
    // x arrive par la surveillance : il n'est pas choisi non plus.
    fs::write(tmp.path().join("x.txt"), b"x").unwrap();
    attendre_que(&mut p, &rx, |p| noms(p).contains(&"x.txt".to_owned()));
    assert!(!p.contenu().selection.est_choisi(OsStr::new("x.txt")));
    assert_eq!(p.renommage(), Some(OsStr::new("a.txt")), "le champ reste");
    // Fermé, le renommage laisse le choix à l'utilisateur : une opération lancée avant ne
    // choisit toujours rien.
    assert_eq!(p.valider_nom("a.txt"), Validation::Rien);
    p.choisir_a_l_arrivee(vec!["z.txt".into()], false, lancee);
    assert!(p.contenu().selection.est_choisi(OsStr::new("a.txt")));
    assert!(!p.contenu().selection.est_choisi(OsStr::new("z.txt")));
}

#[test]
fn renommer_garde_l_edition_si_le_nom_est_pris() {
    let (_tmp, mut p, _rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    assert_eq!(
        p.valider_nom("B.TXT"),
        Validation::Erreur("Un élément porte déjà ce nom.".into())
    );
    assert_eq!(p.renommage(), Some(OsStr::new("a.txt")), "le champ reste");
}

#[test]
fn renommer_seulement_la_casse() {
    let (tmp, mut p, _rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    let emplacement = p.emplacement().clone();
    assert_eq!(
        p.valider_nom("A.txt"),
        Validation::Renommer {
            chemin: texte(tmp.path()).join("a.txt"),
            nom: "A.txt".into(),
        }
    );
    assert_eq!(p.renommage(), None, "le champ se ferme");
    // Entrée valide le nom sans rien ouvrir : le panneau reste où il est, rien ne se relit.
    assert_eq!(p.emplacement(), emplacement);
    assert!(!p.lit_encore());
    // Le panneau décide, le chantier renomme : rien n'a encore bougé sur le disque.
    assert!(tmp.path().join("a.txt").exists());
}

#[test]
fn renommer_nettoie_la_saisie() {
    let (tmp, mut p, _rx) = en_renommage(&["a.txt"], "a.txt");
    assert_eq!(
        p.valider_nom(".."),
        Validation::Erreur(ErreurNom::Points.to_string())
    );
    assert_eq!(p.renommage(), Some(OsStr::new("a.txt")), "le champ reste");
    assert_eq!(
        p.valider_nom("rapport.  "),
        Validation::Renommer {
            chemin: texte(tmp.path()).join("a.txt"),
            nom: "rapport".into(),
        }
    );
    // Le même nom, à un espace près : rien à faire, le champ se ferme.
    choisir_seul(&mut p, OsStr::new("a.txt"));
    assert!(p.commencer_renommage().is_some());
    assert_eq!(p.valider_nom("a.txt "), Validation::Rien);
    assert_eq!(p.renommage(), None);
}

#[test]
fn nom_invalide() {
    let (_tmp, mut p, _rx) = en_renommage(&["a.txt"], "a.txt");
    assert_eq!(
        p.valider_nom("a:b"),
        Validation::Erreur("Un nom ne peut pas contenir \\ / : * ? \" < > |".into())
    );
    assert_eq!(p.renommage(), Some(OsStr::new("a.txt")));
    // Échap : rien ne change, le champ se ferme.
    p.abandonner_nom();
    assert_eq!(p.renommage(), None);
    assert_eq!(
        p.valider_nom("b.txt"),
        Validation::Rien,
        "plus rien à valider"
    );
}

#[test]
fn nom_casse_survit_au_renommage_abandonne() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join(nom_casse()), b"x").unwrap();
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    choisir_seul(&mut p, &nom_casse());
    let casse = texte(tmp.path()).join(nom_casse());

    // Le champ montre « a�b.txt » ; « a�b » (5 octets UTF-8) est présélectionné.
    assert_eq!(
        p.commencer_renommage(),
        Some(("a\u{FFFD}b.txt".to_owned(), 0..5))
    );
    p.abandonner_nom();
    assert!(casse.exists(), "abandonné : le nom n'est pas touché");

    // Validé tel quel : rien à faire, même si le texte montré n'est pas le vrai nom.
    p.commencer_renommage();
    assert_eq!(p.valider_nom("a\u{FFFD}b.txt"), Validation::Rien);
    assert_eq!(p.renommage(), None);
    assert!(casse.exists());

    // Changé ailleurs, « � » gardé : refusé, il remplacerait l'unité d'origine.
    p.commencer_renommage();
    assert_eq!(
        p.valider_nom("a\u{FFFD}b.md"),
        Validation::Erreur(NOM_ILLISIBLE.into())
    );
    assert_eq!(p.renommage(), Some(nom_casse().as_os_str()));

    // « � » remplacé : renommé, depuis le vrai chemin.
    assert_eq!(
        p.valider_nom("propre.txt"),
        Validation::Renommer {
            chemin: casse.clone(),
            nom: "propre.txt".into(),
        }
    );
    assert!(casse.exists(), "le chantier renomme, pas le panneau");
}

/// Crée `nom` dans le dossier du panneau par le chantier, avec les opérations réelles du fictif
/// (dans `racine`, le dossier temporaire du test), puis remet chaque `Suite::Choisir` au panneau
/// comme la liaison (`choisir_a_l_arrivee`).
fn creer_par_le_chantier(p: &mut Panneau, racine: &Path, genre: Genre, nom: OsString) {
    exterieur::poser(Exterieur::Fictif(Rc::new(Fictif::dans(
        racine.to_path_buf(),
    ))));
    let (envoi, reception) = mpsc::channel();
    let mut chantier = Chantier::new(Arc::new(move |nouvelle| {
        let _ = envoi.send(nouvelle);
    }));
    let mut suites = chantier.creer(1, p.emplacement().clone(), genre, nom);
    loop {
        let nouvelle = match reception.try_recv() {
            Ok(nouvelle) => nouvelle,
            Err(_) if !chantier.occupe() => break,
            Err(_) => reception
                .recv_timeout(Duration::from_secs(30))
                .expect("une création bloquée plus de 30 s"),
        };
        suites.extend(chantier.recevoir(nouvelle));
    }
    for suite in suites {
        if let Suite::Choisir {
            chemins,
            renommer,
            lancee,
            ..
        } = suite
        {
            let noms = chemins
                .iter()
                .filter_map(|c| c.file_name().map(OsStr::to_os_string))
                .collect();
            p.choisir_a_l_arrivee(noms, renommer, lancee);
        }
    }
}

#[test]
fn nouveau_dossier_passe_en_renommage() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(
        tmp.path(),
        &["Nouveau dossier"],
        &["nouveau document texte.TXT"],
    );
    let racine = texte(tmp.path());
    let (mut p, rx) = panneau();
    p.aller(&racine);
    attendre(&mut p, &rx);
    // Les noms déjà pris, sans casse, sont sautés.
    assert_eq!(p.nom_nouveau(Genre::Dossier), "Nouveau dossier (2)");
    assert_eq!(
        p.nom_nouveau(Genre::FichierTexte),
        "Nouveau document texte (2).txt"
    );

    let nom = p.nom_nouveau(Genre::Dossier);
    creer_par_le_chantier(&mut p, &racine, Genre::Dossier, nom.clone());
    assert!(racine.join(&nom).is_dir(), "créé sur le disque");
    // La surveillance l'apporte : il est choisi seul, puis passe en renommage.
    attendre_que(&mut p, &rx, |p| {
        p.contenu().entrees().iter().any(|e| e.nom == nom)
    });
    assert_eq!(p.prendre_renommage(), Some(nom.clone()));
    assert_eq!(
        p.commencer_renommage(),
        Some(("Nouveau dossier (2)".to_owned(), 0..19)),
        "un dossier : tout son nom présélectionné"
    );
    assert_eq!(p.renommage(), Some(nom.as_os_str()));
    let contenu = p.contenu();
    let i = contenu.selection.seul_choisi(contenu.entrees());
    assert_eq!(i.map(|i| &contenu.entrees()[i].nom), Some(&nom));
}

#[test]
fn nouveau_fichier_texte_preselectionne_son_nom_sans_extension() {
    let tmp = tempfile::tempdir().unwrap();
    let racine = texte(tmp.path());
    let (mut p, rx) = panneau();
    p.aller(&racine);
    attendre(&mut p, &rx);
    let nom = p.nom_nouveau(Genre::FichierTexte);
    assert_eq!(nom, "Nouveau document texte.txt");
    creer_par_le_chantier(&mut p, &racine, Genre::FichierTexte, nom.clone());
    assert!(racine.join(&nom).is_file());
    attendre_que(&mut p, &rx, |p| {
        p.contenu().entrees().iter().any(|e| e.nom == nom)
    });
    assert_eq!(p.prendre_renommage(), Some(nom.clone()));
    assert_eq!(
        p.commencer_renommage(),
        Some(("Nouveau document texte.txt".to_owned(), 0..22))
    );
}

#[test]
fn changer_de_dossier_ferme_le_renommage() {
    let (tmp, mut p, rx) = en_renommage(&["a.txt"], "a.txt");
    fs::create_dir(tmp.path().join("ailleurs")).unwrap();
    p.aller(&texte(&tmp.path().join("ailleurs")));
    assert_eq!(p.renommage(), None);
    attendre(&mut p, &rx);
    assert_eq!(
        p.valider_nom("b.txt"),
        Validation::Rien,
        "plus rien à valider"
    );
    assert!(tmp.path().join("a.txt").exists(), "rien renommé");
    // Revenir ne le rouvre pas.
    assert!(p.precedent());
    attendre(&mut p, &rx);
    assert_eq!(p.renommage(), None);
}

#[test]
fn la_selection_qui_part_ou_le_dossier_relu_ferment_le_renommage() {
    // Un autre élément choisi.
    let (_tmp, mut p, _rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    choisir_seul(&mut p, OsStr::new("b.txt"));
    assert_eq!(p.renommage(), None);

    // Un second élément ajouté au choix : il n'est plus seul.
    let (_tmp, mut p, _rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    p.choisir(|s, l| {
        s.cliquer(
            l,
            1,
            Modificateurs {
                ctrl: true,
                maj: false,
            },
        );
    });
    assert_eq!(p.renommage(), None);

    // L'élément supprimé par un autre programme : il quitte la liste et le choix, et la
    // liaison le dira (R166).
    let (tmp, mut p, rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    fs::remove_file(tmp.path().join("a.txt")).unwrap();
    attendre_que(&mut p, &rx, |p| noms(p) == ["b.txt"]);
    assert_eq!(p.renommage(), None);
    assert_eq!(p.prendre_renommage_perdu().as_deref(), Some("a.txt"));
    assert_eq!(p.prendre_renommage_perdu(), None, "une seule fois");

    // Le dossier relu à la demande (F5) : un geste, qui ne dit rien.
    let (_tmp, mut p, rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    p.actualiser();
    assert_eq!(p.renommage(), None);
    attendre(&mut p, &rx);
    assert_eq!(p.prendre_renommage_perdu(), None);

    // Un tri ne change ni le dossier ni le choix : le renommage tient.
    let (_tmp, mut p, _rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    p.trier_par(Colonne::Nom);
    assert_eq!(p.renommage(), Some(OsStr::new("a.txt")));
    // Rien de choisi, ou deux éléments : pas de renommage.
    p.abandonner_nom();
    p.choisir(|s, l| s.tout(l));
    assert_eq!(p.commencer_renommage(), None);
    p.choisir(|s, _| s.vider());
    assert_eq!(p.commencer_renommage(), None);
    assert_eq!(p.renommage(), None);
}

#[test]
fn une_relecture_de_la_surveillance_garde_le_renommage() {
    // R166 : la surveillance doit tout relire (`ARelire`, comme pour un téléchargement qui
    // avance). L'élément toujours là sous son nom : le renommage reste ouvert, sans avis.
    let (_tmp, mut p, rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    p.recevoir(salve(&p, vec![Changement::ARelire], &[]));
    assert!(p.lit_encore(), "la salve relance une lecture");
    attendre(&mut p, &rx);
    assert_eq!(p.renommage(), Some(OsStr::new("a.txt")));
    assert_eq!(p.prendre_renommage_perdu(), None);
    assert_eq!(
        p.valider_nom("c.txt"),
        Validation::Renommer {
            chemin: p.chemin_de(OsStr::new("a.txt")).unwrap(),
            nom: "c.txt".into(),
        },
        "le nom tapé se valide toujours"
    );

    // Un disque parti ou revenu relit aussi le dossier sans geste.
    let (_tmp, mut p, rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    p.relire();
    attendre(&mut p, &rx);
    assert_eq!(p.renommage(), Some(OsStr::new("a.txt")));

    // Parti pendant la relecture : le renommage se ferme sans rien écrire, et la liaison le
    // dit.
    let (tmp, mut p, rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    fs::remove_file(tmp.path().join("a.txt")).unwrap();
    p.recevoir(salve(&p, vec![Changement::ARelire], &[]));
    attendre(&mut p, &rx);
    assert_eq!(p.renommage(), None);
    assert_eq!(p.prendre_renommage_perdu().as_deref(), Some("a.txt"));
    assert_eq!(noms(&p), ["b.txt"]);

    // Renommé par un autre programme : de même, et rien n'est écrit sous le nom tapé.
    let (tmp, mut p, rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    fs::rename(tmp.path().join("a.txt"), tmp.path().join("c.txt")).unwrap();
    p.recevoir(salve(&p, vec![Changement::ARelire], &[]));
    attendre(&mut p, &rx);
    assert_eq!(p.renommage(), None);
    assert_eq!(p.prendre_renommage_perdu().as_deref(), Some("a.txt"));
    assert_eq!(
        p.valider_nom("d.txt"),
        Validation::Rien,
        "plus rien à valider"
    );
    assert_eq!(noms(&p), ["b.txt", "c.txt"]);

    // Renommé, vu par une salve ordinaire de la surveillance (sans relecture) : de même.
    let (tmp, mut p, rx) = en_renommage(&["a.txt", "b.txt"], "a.txt");
    fs::rename(tmp.path().join("a.txt"), tmp.path().join("c.txt")).unwrap();
    attendre_que(&mut p, &rx, |p| noms(p) == ["b.txt", "c.txt"]);
    assert_eq!(p.renommage(), None);
    assert_eq!(p.prendre_renommage_perdu().as_deref(), Some("a.txt"));
}

#[test]
fn dossier_montre_renomme_ailleurs_suivi_sans_fermer_le_renommage() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a"], &[]);
    remplir(&tmp.path().join("a"), &[], &["f.txt", "g.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(&tmp.path().join("a")));
    attendre(&mut p, &rx);
    choisir_seul(&mut p, OsStr::new("f.txt"));
    assert!(p.commencer_renommage().is_some());

    // Renommé par un autre programme : le retour sur la fenêtre fait relire son chemin réel.
    fs::rename(tmp.path().join("a"), tmp.path().join("z")).unwrap();
    let z = texte(&tmp.path().join("z"));
    p.verifier_chemin();
    attendre_que(&mut p, &rx, |p| p.emplacement() == z && !p.lit_encore());
    assert_eq!(chemin_du_pas(&p), Some(&z));
    assert_eq!(p.erreur, None);
    assert_eq!(noms(&p), ["f.txt", "g.txt"]);
    // Le dossier a changé de nom, pas l'élément : son renommage reste ouvert (R166).
    assert_eq!(p.renommage(), Some(OsStr::new("f.txt")));
    assert_eq!(p.prendre_renommage_perdu(), None);
    assert_eq!(
        p.valider_nom("h.txt"),
        Validation::Renommer {
            chemin: z.join("f.txt"),
            nom: "h.txt".into(),
        }
    );
}

#[test]
fn chemin_affiche_qui_ne_mene_plus_au_dossier_cede_au_chemin_reel() {
    // Un dossier montré par un autre chemin du même nom que lui (une jonction `vue\a` vers
    // `reel\a`) : renommé, le chemin affiché garderait son parent et prendrait le nouveau nom,
    // `vue\b`, qui ne mène nulle part. L'onglet prend alors le chemin réel, sans erreur.
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["reel", "vue"], &[]);
    remplir(&tmp.path().join("reel"), &["a"], &[]);
    remplir(&tmp.path().join(r"reel\a"), &[], &["f.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(&tmp.path().join(r"reel\a")));
    attendre(&mut p, &rx);
    let vue = texte(&tmp.path().join("vue")).join("a");
    p.corriger_le_chemin(vue);

    fs::rename(tmp.path().join(r"reel\a"), tmp.path().join(r"reel\b")).unwrap();
    let reel = texte(&tmp.path().join(r"reel\b"));
    p.verifier_chemin();
    attendre_que(&mut p, &rx, |p| p.emplacement() == reel && !p.lit_encore());
    assert_eq!(p.erreur, None);
    assert_eq!(noms(&p), ["f.txt"]);
    assert_eq!(chemin_du_pas(&p), Some(&reel));
}

#[test]
fn chemin_affiche_qui_mene_a_un_autre_dossier_cede_au_chemin_reel() {
    // Comme ci-dessus, mais `vue\b` existe : un autre dossier. Sa lecture réussit ; sa
    // surveillance y lit un autre chemin réel que celui du dossier renommé : l'onglet prend
    // le chemin réel.
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["reel", "vue"], &[]);
    remplir(&tmp.path().join("reel"), &["a"], &[]);
    remplir(&tmp.path().join(r"reel\a"), &[], &["f.txt"]);
    remplir(&tmp.path().join("vue"), &["b"], &[]);
    remplir(&tmp.path().join(r"vue\b"), &[], &["autre.txt"]);
    let (mut p, rx) = panneau();
    // Un pas d'avant mène vraiment à l'autre dossier `vue\b` : il doit y mener encore.
    let autre = texte(&tmp.path().join(r"vue\b"));
    p.aller(&autre);
    attendre(&mut p, &rx);
    p.aller(&texte(&tmp.path().join(r"reel\a")));
    attendre(&mut p, &rx);
    let vue = texte(&tmp.path().join("vue")).join("a");
    p.corriger_le_chemin(vue);

    fs::rename(tmp.path().join(r"reel\a"), tmp.path().join(r"reel\b")).unwrap();
    let reel = texte(&tmp.path().join(r"reel\b"));
    p.verifier_chemin();
    attendre_que(&mut p, &rx, |p| p.emplacement() == reel && !p.lit_encore());
    assert_eq!(p.erreur, None);
    assert_eq!(noms(&p), ["f.txt"]);
    assert_eq!(chemin_du_pas(&p), Some(&reel));
    assert!(p.precedent());
    assert_eq!(
        p.emplacement(),
        autre,
        "le pas de l'autre dossier n'est pas rebasé"
    );
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["autre.txt"]);
}

#[test]
fn jonction_renommee_l_onglet_prend_le_chemin_reel() {
    // Le dossier montré par une jonction : renommée par un autre programme, elle ne mène plus
    // au dossier, qui n'a pas bougé. Le retour sur la fenêtre le voit (R239).
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["reel", "vue"], &[]);
    remplir(&tmp.path().join("reel"), &["a"], &[]);
    remplir(&tmp.path().join(r"reel\a"), &[], &["f.txt"]);
    jonction(&tmp.path().join(r"vue\a"), &tmp.path().join(r"reel\a"));
    let (mut p, rx) = panneau();
    let vue = texte(&tmp.path().join(r"vue\a"));
    p.aller(&vue);
    attendre(&mut p, &rx);
    assert_eq!(p.emplacement(), vue);

    fs::rename(tmp.path().join(r"vue\a"), tmp.path().join(r"vue\c")).unwrap();
    let reel = texte(&tmp.path().join(r"reel\a"));
    p.verifier_chemin();
    // Le chemin réel est pris d'emblée : aucune lecture de l'ancien chemin affiché, qui finirait
    // en « introuvable » avant le repli.
    let mut introuvables = 0;
    while !(p.emplacement() == reel && !p.lit_encore()) {
        let lecture = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse d'un ouvrier");
        if let Lecture::Fin {
            resultat: Err(ErreurListe::Introuvable),
            ..
        } = &lecture
        {
            introuvables += 1;
        }
        p.recevoir(lecture);
    }
    assert_eq!(introuvables, 0);
    assert_eq!(p.erreur, None);
    assert_eq!(noms(&p), ["f.txt"]);
    assert_eq!(chemin_du_pas(&p), Some(&reel));
    fs::remove_dir(tmp.path().join(r"vue\c")).unwrap();
}

#[test]
fn la_surveillance_qui_fait_relire_reste_et_dit_ou_va_le_dossier() {
    // R252 : un `ARelire` seul arrive pendant qu'un autre programme renomme le dossier montré
    // (sa poignée rouverte entre deux tours). La relecture ne trouve plus le dossier, mais la
    // surveillance, gardée, dit où il est allé : l'onglet le suit sans dire d'erreur.
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a"], &[]);
    remplir(&tmp.path().join("a"), &[], &["f.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(&tmp.path().join("a")));
    attendre(&mut p, &rx);
    let surveillance = p.suivi.generation();

    fs::rename(tmp.path().join("a"), tmp.path().join("z")).unwrap();
    // Reçu avant le `Deplace` que la surveillance a remis ou va remettre.
    assert!(!p.recevoir(salve(&p, vec![Changement::ARelire], &[])));
    assert!(p.lit_encore());
    assert_ne!(
        p.generation, surveillance,
        "la liste se relit sous une génération neuve"
    );
    assert_eq!(p.suivi.generation(), surveillance, "la surveillance reste");
    let z = texte(&tmp.path().join("z"));
    while !(p.emplacement() == z && !p.lit_encore()) {
        let lecture = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse d'un ouvrier");
        p.recevoir(lecture);
        assert_eq!(p.erreur, None, "le dossier dit introuvable");
    }
    assert_eq!(noms(&p), ["f.txt"]);
    assert_eq!(chemin_du_pas(&p), Some(&z));
}

#[test]
fn relu_sans_le_trouver_l_onglet_attend_ce_que_dit_la_surveillance() {
    // Le dossier montré par une jonction, renommée par un autre programme : la surveillance ne
    // le voit pas, son dossier n'a pas bougé. Un `ARelire` le fait relire : introuvable, mais la
    // surveillance vit. L'onglet garde sa liste, sans erreur, et lui demande où est le dossier :
    // la jonction n'y mène plus, il prend le chemin réel (R239, R252).
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["reel", "vue"], &[]);
    remplir(&tmp.path().join("reel"), &["a"], &[]);
    remplir(&tmp.path().join(r"reel\a"), &[], &["f.txt"]);
    jonction(&tmp.path().join(r"vue\a"), &tmp.path().join(r"reel\a"));
    let (mut p, rx) = panneau();
    p.aller(&texte(&tmp.path().join(r"vue\a")));
    attendre(&mut p, &rx);

    fs::rename(tmp.path().join(r"vue\a"), tmp.path().join(r"vue\c")).unwrap();
    p.recevoir(salve(&p, vec![Changement::ARelire], &[]));
    let reel = texte(&tmp.path().join(r"reel\a"));
    let mut a_attendu = false;
    while !(p.emplacement() == reel && !p.lit_encore()) {
        let lecture = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse d'un ouvrier");
        let introuvable = matches!(
            &lecture,
            Lecture::Fin { generation, resultat: Err(ErreurListe::Introuvable), .. }
                if *generation == p.generation
        );
        p.recevoir(lecture);
        assert_eq!(p.erreur, None, "le dossier dit introuvable");
        if introuvable && p.suivi.attend() {
            assert!(p.lit_encore(), "l'attente compte comme une lecture");
            assert_eq!(noms(&p), ["f.txt"], "la liste reste");
            a_attendu = true;
        }
    }
    assert!(a_attendu, "l'onglet n'a pas attendu la surveillance");
    assert_eq!(noms(&p), ["f.txt"]);
    assert_eq!(chemin_du_pas(&p), Some(&reel));
    fs::remove_dir(tmp.path().join(r"vue\c")).unwrap();
}

/// La fin de la lecture en cours, introuvable, comme si le dossier venait de partir.
fn fin_introuvable(p: &Panneau) -> Lecture {
    Lecture::Fin {
        generation: p.generation,
        resultat: Err(ErreurListe::Introuvable),
        bilan: None,
    }
}

#[test]
fn l_onglet_n_attend_qu_une_fois_puis_dit_l_erreur() {
    // Une surveillance qui tient le dossier où on le cherche répond `ARelire` ; si la lecture
    // ne le trouve toujours pas, l'onglet dit l'erreur au lieu d'attendre encore (une attente
    // sans fin, sans minuterie), et la surveillance reste.
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a"], &[]);
    remplir(&tmp.path().join("a"), &[], &["f.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(&tmp.path().join("a")));
    attendre(&mut p, &rx);

    // Une relecture qu'elle demande, qui « ne trouve pas » le dossier : l'onglet attend, et la
    // vraie fin de cette lecture, venue après, est ignorée.
    p.recevoir(salve(&p, vec![Changement::ARelire], &[]));
    assert!(!p.recevoir(fin_introuvable(&p)));
    assert!(p.suivi.attend() && p.lit_encore());
    assert_eq!(p.erreur, None);
    assert_eq!(noms(&p), ["f.txt"]);
    // Pendant l'attente, aucun nom ne s'applique.
    let ajoute = salve(
        &p,
        vec![Changement::Ajoute("g.txt".into())],
        &[("g.txt", "g.txt", 1)],
    );
    assert!(!p.recevoir(ajoute));
    assert_eq!(noms(&p), ["f.txt"]);
    // Sa réponse (le dossier est là où on le cherche) : une relecture, qui ne le trouve pas.
    attendre_que(&mut p, &rx, |p| !p.suivi.attend());
    assert!(p.lit_encore(), "une relecture est partie");
    assert!(p.recevoir(fin_introuvable(&p)), "la liste devient l'erreur");
    assert_eq!(p.erreur, Some(ErreurListe::Introuvable));
    assert!(!p.lit_encore());
    assert!(p.suivi.vivante(), "la surveillance reste");

    // Un `ARelire` d'elle fait relire, cette fois pour de bon.
    p.recevoir(salve(&p, vec![Changement::ARelire], &[]));
    attendre(&mut p, &rx);
    assert_eq!(p.erreur, None);
    assert_eq!(noms(&p), ["f.txt"]);
}

#[test]
fn un_chemin_rebase_identique_ne_relit_pas() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a"], &[]);
    let (mut p, rx) = panneau();
    let a = texte(&tmp.path().join("a"));
    p.aller(&a);
    attendre(&mut p, &rx);
    // Le même chemin à la lettre : rien à relire.
    assert!(!p.chemin_deplace(&a, &a));
    assert!(!p.lit_encore());
    // Seule la casse change : le chemin montré change, il se relit.
    let casse = a.with_file_name("A");
    assert!(p.chemin_deplace(&a, &casse));
    assert_eq!(p.emplacement(), casse);
    assert!(p.lit_encore());
    attendre(&mut p, &rx);
}

#[test]
fn un_cliche_tient_tant_que_le_dossier_et_le_choix_ne_bougent_pas() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "b.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    choisir_seul(&mut p, OsStr::new("a.txt"));
    let cliche = p.cliche();
    assert!(p.tient(&cliche));

    // Un fichier qui arrive sans toucher au choix : il tient encore.
    fs::write(tmp.path().join("c.txt"), b"x").unwrap();
    attendre_que(&mut p, &rx, |p| noms(p) == ["a.txt", "b.txt", "c.txt"]);
    assert!(p.tient(&cliche));

    // Le choix change : il ne tient plus ; revenu au même choix, il tient de nouveau (la boîte
    // de confirmation, elle, s'est fermée au premier changement).
    choisir_seul(&mut p, OsStr::new("b.txt"));
    assert!(!p.tient(&cliche));
    choisir_seul(&mut p, OsStr::new("a.txt"));
    assert!(p.tient(&cliche), "le même choix");

    // Le dossier relu, les mêmes fichiers choisis : il tient, pendant et après.
    p.actualiser();
    assert!(p.tient(&cliche));
    attendre(&mut p, &rx);
    assert!(p.tient(&cliche));

    // Le dossier renommé : ses fichiers ont un autre chemin, seul l'avis d'une opération tient.
    let (ici, ailleurs) = (
        p.emplacement().clone(),
        tmp.path().with_file_name("ailleurs"),
    );
    assert!(p.chemin_deplace(&ici, &ailleurs));
    assert!(!p.tient(&cliche));
    assert!(p.tient_malgre_le_chemin(&cliche));
    assert!(p.chemin_deplace(&ailleurs, &ici));
    attendre(&mut p, &rx);
    assert!(p.tient(&cliche));

    // La relecture ne trouve plus le fichier choisi : il ne tient plus.
    fs::remove_file(tmp.path().join("a.txt")).unwrap();
    p.actualiser();
    attendre(&mut p, &rx);
    assert!(!p.tient(&cliche));

    // Un choix fait par l'appli se reprend dans le cliché ; un autre choix le défait.
    let mut cliche = p.cliche();
    choisir_seul(&mut p, OsStr::new("c.txt"));
    assert!(!p.tient_malgre_le_chemin(&cliche));
    p.reprendre_le_choix(&mut cliche);
    assert!(p.tient_malgre_le_chemin(&cliche));

    // Un autre dossier non plus, pour aucun des deux.
    let cliche = p.cliche();
    fs::create_dir(tmp.path().join("ailleurs")).unwrap();
    p.aller(&texte(&tmp.path().join("ailleurs")));
    assert!(!p.tient(&cliche));
    assert!(!p.tient_malgre_le_chemin(&cliche));
    attendre(&mut p, &rx);
}

#[test]
fn glisser_une_ligne_non_choisie_la_choisit_seule() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "b.txt", "c.txt"]);
    let t = texte(tmp.path());
    let (mut p, rx) = panneau();
    p.aller(&t);
    attendre(&mut p, &rx);
    let choisis = |p: &Panneau| {
        let contenu = p.contenu();
        contenu
            .selection
            .choisies(contenu.entrees())
            .map(|e| e.nom.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    let a_et_b = |p: &mut Panneau| {
        choisir_seul(p, OsStr::new("a.txt"));
        p.choisir(|s, l| {
            s.cliquer(
                l,
                1,
                Modificateurs {
                    ctrl: true,
                    maj: false,
                },
            )
        });
        assert_eq!(choisis(p), ["a.txt", "b.txt"]);
    };

    // Une ligne qui n'est pas choisie est choisie seule, puis glissée seule.
    a_et_b(&mut p);
    assert_eq!(p.preparer_glisser(2), [t.join("c.txt")]);
    assert_eq!(choisis(&p), ["c.txt"]);

    // Une ligne choisie glisse tout le choix, qui ne change pas.
    a_et_b(&mut p);
    assert_eq!(p.preparer_glisser(0), [t.join("a.txt"), t.join("b.txt")]);
    assert_eq!(choisis(&p), ["a.txt", "b.txt"]);

    // Hors de la liste : rien ne glisse, et le choix reste.
    assert!(p.preparer_glisser(3).is_empty());
    assert_eq!(choisis(&p), ["a.txt", "b.txt"]);
}

mod a_plat;
mod ecrire;
mod groupes;
mod lieu;
mod muet;
mod page;
mod pages;
mod resultats;
mod tailles;

#[test]
fn un_fichier_perdu_pendant_une_lecture_ne_laisse_pas_de_fantome() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[], &["a.txt", "b.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.relire_pour_la_surveillance();
    let ajoute = |nom: &str| Changement::Ajoute(nom.into());
    let modifie = |nom: &str| Changement::Modifie(nom.into());
    // Créés, vus une fois ; puis l'un devient caché (la surveillance ne le relit plus), l'autre
    // est renommé vers un nom caché.
    let deux = [
        ("n.txt", "n.txt", 1),
        ("m.txt", "m.txt", 1),
        ("k.txt", "k.txt", 1),
    ];
    let vus = salve(
        &p,
        vec![ajoute("n.txt"), ajoute("m.txt"), ajoute("k.txt")],
        &deux,
    );
    p.recevoir(vus);
    let parti = Changement::Renomme {
        ancien: "m.txt".into(),
        nouveau: "l.txt".into(),
    };
    let caches = salve(&p, vec![modifie("n.txt"), parti], &[]);
    p.recevoir(caches);
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["a.txt", "b.txt", "k.txt"]);
}
