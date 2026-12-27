//! Un nom change de main pendant que des demandes l'attendent : aucune ne prend le nouveau venu pour l'élément
//! choisi, ni l'inverse (R1767 et suivantes).

use super::enchainees::{Tenu, abandons, tenu, verrou};
use super::*;

const NOM_REPRIS: &str = "Un autre élément a pris ce nom entre-temps : rien n'a été fait.";

/// `x` et `y` dans `a`, et deux dossiers vides.
fn x_y_d_e() -> (Tenu, [PathBuf; 4]) {
    let e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let y = e.t.fichier(r"a\y.txt", "y");
    let (d, f) = (e.t.dossier("d"), e.t.dossier("e"));
    (e, [x, y, d, f])
}

/// Applique les nouvelles jusqu'à ce qu'il ne reste que `lignes` lignes en cours ; rend les avis.
fn jusqu_a(e: &mut Tenu, lignes: usize) -> Vec<String> {
    let mut suites = Vec::new();
    while e.t.chantier().libelles_en_cours().len() > lignes {
        let nouvelle = e.t.banc.reception.recv_timeout(GARDE_FOU).unwrap();
        suites.extend(e.t.banc.chantier.recevoir(nouvelle));
    }
    avis(&suites)
}

fn supprimer(cible: &Path) -> Demande {
    Demande::Supprimer {
        cibles: vec![cible.to_owned()],
    }
}

fn copier(source: &Path, dossier: &Path) -> Demande {
    Demande::Copier {
        sources: vec![source.to_owned()],
        dossier: dossier.to_owned(),
    }
}

fn agir(e: &mut Tenu, demande: Demande) {
    let suites = (e.t.chantier()).agir_sur_des_resultats(FENETRE, demande);
    assert!(avis(&suites).is_empty());
}

// --- Le nom est repris pendant le déplacement lui-même ---

/// `a\x - Copie.txt` est déjà arrivé dans `d`, le déplacement court encore ; Ctrl+V de `a\x.txt` sur place en refait
/// un. Rend le nouveau, puis de quoi laisser finir le déplacement.
fn une_copie_refaite_pendant_le_deplacement() -> (Tenu, PathBuf, impl FnOnce(&mut Tenu)) {
    let (mut e, [x, _, d, _]) = x_y_d_e();
    let copie = e.t.fichier(r"a\x - Copie.txt", "ancienne");
    let gros = e.t.fichier(r"a\zz.bin", "gros");
    e.t.banc.fictif.retenir.set(false);
    let (retenue, la) = e.t.banc.fictif.tenir_au_depart_de(copie.clone());
    let envoi = depot(vec![copie.clone(), gros], d, EffetsDepot::DEPLACEMENT);
    let _ = e.t.chantier().deposer(envoi);
    let _ = e.t.banc.deja_la();
    assert!(la.recv_timeout(GARDE_FOU).unwrap(), "fini trop tôt");
    let a = e.t.chemin("a");
    e.copier(&x, &a);
    jusqu_a(&mut e, 1);
    assert_eq!(e.lire(r"a\x - Copie.txt"), "x");
    (e, copie, move |_: &mut Tenu| retenue.lacher())
}

#[test]
fn une_copie_refaite_pendant_le_deplacement_n_est_pas_l_ancienne() {
    for geste in ["F2", "F7", "F8"] {
        let (mut e, copie, lacher) = une_copie_refaite_pendant_le_deplacement();
        let f = e.t.chemin("e");
        match geste {
            "F2" => e.renommer(&copie, "z.txt"),
            "F7" => e.copier(&copie, &f),
            _ => e.deplacer(&copie, &f),
        }
        lacher(&mut e);
        let dits = avis(&e.t.banc.au_repos());
        assert_eq!(e.lire(r"d\x - Copie.txt"), "ancienne", "{geste} : {dits:?}");
        assert_eq!(e.lire(r"a\x - Copie.txt"), "x", "{geste} : {dits:?}");
        assert!(noms(&f).is_empty(), "{geste} : {dits:?}");
        assert!(dits.iter().any(|d| d == NOM_REPRIS), "{geste} : {dits:?}");
    }
}

/// Le second F8 vers le même dossier n'est pas « déjà fait » : c'est un autre fichier.
#[test]
fn le_meme_envoi_du_nouveau_venu_n_est_pas_deja_fait() {
    let (mut e, copie, lacher) = une_copie_refaite_pendant_le_deplacement();
    let d = e.t.chemin("d");
    e.deplacer(&copie, &d);
    lacher(&mut e);
    let dits = avis(&e.t.banc.au_repos());
    assert_eq!(e.lire(r"a\x - Copie.txt"), "x");
    assert!(dits.iter().any(|d| d == NOM_REPRIS), "{dits:?}");
}

/// Une suppression a l'identité de sa cible : le nouveau venu, choisi, s'en va, et l'ancien reste.
#[test]
fn supprimer_le_nouveau_venu_ne_touche_pas_a_l_ancien() {
    let (mut e, copie, lacher) = une_copie_refaite_pendant_le_deplacement();
    e.supprimer(&copie, true);
    lacher(&mut e);
    let dits = avis(&e.t.banc.au_repos());
    assert_eq!(e.lire(r"d\x - Copie.txt"), "ancienne", "{dits:?}");
    assert!(!copie.exists(), "{dits:?}");
}

#[test]
fn des_resultats_et_un_collage_en_lecture_ne_s_y_trompent_pas() {
    for collage in [true, false] {
        let (mut e, copie, lacher) = une_copie_refaite_pendant_le_deplacement();
        let f = e.t.chemin("e");
        if collage {
            e.t.banc.fictif.retenir_les_lectures.set(true);
            let _ = e.t.chantier().copier(FENETRE, vec![copie]);
            let _ = e.t.chantier().coller(FENETRE, f.clone());
        } else {
            e.t.banc.fictif.retenir_les_relectures.set(true);
            agir(&mut e, copier(&copie, &f));
        }
        lacher(&mut e);
        jusqu_a(&mut e, 1);
        e.t.banc.fictif.finir_les_lectures();
        e.t.banc.fictif.finir_les_relectures(true);
        let dits = avis(&e.t.banc.au_repos());
        assert_eq!(dits, [NOM_REPRIS], "{collage}");
        assert!(noms(&f).is_empty());
    }
}

// --- Une suppression de résultats, pendant sa relecture ---

#[test]
fn la_copie_echoue_pendant_la_relecture_de_la_suppression() {
    let (mut e, [x, _, d, _]) = x_y_d_e();
    e.t.banc.fictif.retenir_les_relectures.set(true);
    e.copier(&x, &d);
    agir(&mut e, supprimer(&x));
    let tenu = verrou(&x);
    e.la_premiere();
    drop(tenu);
    e.t.banc.fictif.finir_les_relectures(true);
    let dits = e.finir();
    assert_eq!(e.lire(r"a\x.txt"), "x", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn un_autre_prend_le_nom_pendant_la_relecture_de_la_suppression() {
    let (mut e, [x, y, d, _]) = x_y_d_e();
    e.t.banc.fictif.retenir_les_relectures.set(true);
    e.deplacer(&x, &d);
    e.renommer(&y, "x.txt");
    agir(&mut e, supprimer(&x));
    e.t.banc.fictif.retenir.set(false);
    e.t.banc.fictif.finir();
    jusqu_a(&mut e, 1);
    e.t.banc.fictif.finir_les_relectures(true);
    let dits = e.finir();
    assert_eq!(e.lire(r"a\x.txt"), "y", "{dits:?}");
    assert_eq!(e.lire(r"d\x.txt"), "x", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

/// Sans rien de tel, elle se fait ; et une opération sans lien peut échouer.
#[test]
fn la_suppression_relue_se_fait_encore() {
    let (mut e, [x, y, d, f]) = x_y_d_e();
    e.t.banc.fictif.retenir_les_relectures.set(true);
    e.copier(&x, &d);
    e.copier(&y, &f);
    agir(&mut e, supprimer(&x));
    let tenu = verrou(&y);
    e.t.banc.fictif.finir();
    jusqu_a(&mut e, 1);
    drop(tenu);
    e.t.banc.fictif.finir_les_relectures(true);
    let dits = e.finir();
    assert!(!x.exists(), "{dits:?}");
    assert_eq!(e.lire(r"d\x.txt"), "x");
    assert_eq!(abandons(&dits), 0, "{dits:?}");
}

/// Une copie demandée après elle, et arrêtée pendant qu'elle l'attend, n'est pas une opération d'avant.
#[test]
fn ce_qui_suit_la_suppression_relue_ne_l_arrete_pas() {
    let (mut e, [x, _, d, _]) = x_y_d_e();
    e.t.banc.fictif.retenir_les_relectures.set(true);
    agir(&mut e, supprimer(&x));
    e.copier(&x, &d);
    e.t.chantier().arreter(2);
    jusqu_a(&mut e, 1);
    e.t.banc.fictif.finir_les_relectures(true);
    let dits = e.finir();
    assert!(!x.exists(), "{dits:?}");
    assert_eq!(abandons(&dits), 0, "{dits:?}");
}

#[test]
fn un_collage_refuse_pendant_la_relecture_de_la_suppression() {
    let (mut e, [x, _, d, _]) = x_y_d_e();
    e.t.banc.fictif.retenir_les_lectures.set(true);
    e.t.banc.fictif.retenir_les_relectures.set(true);
    let _ = e.t.chantier().copier(FENETRE, vec![x.clone()]);
    let _ = e.t.chantier().coller(FENETRE, d);
    agir(&mut e, supprimer(&x));
    (e.t.banc.fictif.panne).replace(Some(ErreurPressePapiers::Occupe));
    e.t.banc.fictif.finir_les_lectures();
    jusqu_a(&mut e, 1);
    e.t.banc.fictif.finir_les_relectures(true);
    let dits = e.finir();
    assert_eq!(e.lire(r"a\x.txt"), "x", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

#[test]
fn une_relecture_refusee_pendant_celle_de_la_suppression() {
    let (mut e, [x, ..]) = x_y_d_e();
    e.t.banc.fictif.retenir_les_relectures.set(true);
    // Un nom déjà pris.
    let demande = Demande::Renommer {
        chemin: x.clone(),
        nom: "y.txt".into(),
    };
    agir(&mut e, demande);
    agir(&mut e, supprimer(&x));
    e.t.banc.fictif.finir_les_relectures(true);
    let dits = e.finir();
    assert_eq!(e.lire(r"a\x.txt"), "x", "{dits:?}");
    assert_eq!(abandons(&dits), 1, "{dits:?}");
}

// --- L'élément est parti sans pouvoir être suivi ---

#[test]
fn la_copie_d_un_element_jete_ne_prend_pas_celui_qui_a_son_nom() {
    for (repris, relue) in [(true, false), (true, true), (false, false)] {
        let (mut e, [x, y, _, f]) = x_y_d_e();
        e.t.banc.fictif.retenir_les_relectures.set(true);
        e.supprimer(&x, true);
        if repris {
            e.renommer(&y, "x.txt");
        }
        if relue {
            agir(&mut e, copier(&x, &f));
        } else {
            e.copier(&x, &f);
        }
        e.t.banc.fictif.retenir.set(false);
        e.t.banc.fictif.finir();
        let mut dits = jusqu_a(&mut e, usize::from(relue));
        e.t.banc.fictif.finir_les_relectures(true);
        dits.extend(e.finir());
        assert!(noms(&f).is_empty(), "{dits:?}");
        let dernier = dits.last().unwrap();
        if repris {
            assert_eq!(dernier, NOM_REPRIS);
            assert_eq!(e.lire(r"a\x.txt"), "y");
        } else {
            assert!(dernier.contains("n'existe plus"), "{dits:?}");
        }
    }
}

// --- Des dossiers fondus, et ce qui est déjà arrivé ---

/// `k` de `a` et de `b` se fondent tour à tour dans celui de `c` : `c\k\t` mêle les deux.
#[test]
fn un_sous_dossier_ou_un_autre_s_est_fondu_n_est_pas_suivi() {
    let mut e = tenu();
    e.t.banc.fictif.remplacer.set(true);
    let un = e.t.fichier(r"a\k\t\1.txt", "1");
    e.t.fichier(r"b\k\t\2.txt", "2");
    e.t.fichier(r"c\k\3.txt", "3");
    let (f, g) = (e.t.dossier("f"), e.t.dossier("g"));
    let sources = vec![e.t.chemin(r"a\k"), e.t.chemin(r"b\k")];
    let envoi = depot(sources, e.t.chemin("c"), EffetsDepot::DEPLACEMENT);
    let _ = e.t.chantier().deposer(envoi);
    e.copier(&e.t.chemin(r"a\k\t"), &f);
    e.copier(&un, &g);
    let dits = e.finir();
    assert_eq!(noms(&e.t.chemin(r"c\k\t")), ensemble(["1.txt", "2.txt"]));
    assert!(noms(&f).is_empty(), "{dits:?}");
}

#[test]
fn f8_puis_f7_vers_le_meme_dossier_ne_fait_pas_de_doublon() {
    let (mut e, [x, _, d, _]) = x_y_d_e();
    e.deplacer(&x, &d);
    e.copier(&x, &d);
    let dits = e.finir();
    assert_eq!(noms(&d), ensemble(["x.txt"]), "{dits:?}");
    let deja = "Rien n'a été copié : tout est déjà dans ce dossier.";
    assert_eq!(dits, ["1 élément déplacé ici.", deja]);
}

/// Un autre déplacement, demandé avant la copie, l'en fait repartir : la copie n'y est pas encore de trop.
#[test]
fn ce_qui_repart_du_dossier_s_y_copie_encore() {
    for echoue in [false, true] {
        let (mut e, [x, _, d, f]) = x_y_d_e();
        e.deplacer(&x, &d);
        e.deplacer(&d.join("x.txt"), &f);
        e.copier(&x, &d);
        let mut dits = e.la_premiere();
        // Le second ne part pas : l'élément est resté là où la copie le mettrait.
        let verrou = echoue.then(|| verrou(&d.join("x.txt")));
        dits.extend(e.la_premiere());
        drop(verrou);
        dits.extend(e.finir());
        assert_eq!(noms(&d), ensemble(["x.txt"]), "{dits:?}");
        assert_eq!(f.join("x.txt").exists(), !echoue, "{dits:?}");
        let fin = if echoue {
            "Rien n'a été copié : tout est déjà dans ce dossier."
        } else {
            "1 élément copié ici."
        };
        assert_eq!(dits.last().unwrap(), fin, "{dits:?}");
    }
}

#[test]
fn seul_ce_qui_y_est_deja_quitte_la_copie() {
    let (mut e, [x, y, d, _]) = x_y_d_e();
    e.deplacer(&x, &d);
    let envoi = depot(vec![x, y], d.clone(), EffetsDepot::COPIE);
    let _ = e.t.chantier().deposer(envoi);
    let dits = e.finir();
    assert_eq!(noms(&d), ensemble(["x.txt", "y.txt"]), "{dits:?}");
    assert_eq!(dits, ["1 élément déplacé ici.", "1 élément copié ici."]);
}

/// Demandée sur place dès le geste, la copie reste un doublon voulu.
#[test]
fn une_copie_voulue_sur_place_se_fait_apres_un_renommage() {
    let (mut e, [x, ..]) = x_y_d_e();
    let a = e.t.chemin("a");
    e.renommer(&x, "z.txt");
    e.copier(&x, &a);
    let dits = e.finir();
    let attendus = ensemble(["y.txt", "z.txt", "z - Copie.txt"]);
    assert_eq!(noms(&a), attendus, "{dits:?}");
}
