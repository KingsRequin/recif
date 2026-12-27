//! Ce qui attend un déplacement le suit (R675) : l'élément choisi au moment du geste, là où il est arrivé,
//! et jamais un autre qui aurait pris son nom. Dans le doute, rien ne suit.

use super::enchainees::{Tenu, abandons, tenu};
use super::*;

fn p(chemin: &str) -> PathBuf {
    PathBuf::from(chemin)
}

fn paires(couples: &[(&str, &str)]) -> Vec<(PathBuf, PathBuf)> {
    couples.iter().map(|(a, b)| (p(a), p(b))).collect()
}

/// `x` dans `a`, et deux dossiers vides.
fn x_d_e() -> (Tenu, PathBuf, PathBuf, PathBuf) {
    let e = tenu();
    let x = e.t.fichier(r"a\x.txt", "x");
    let (d, f) = (e.t.dossier("d"), e.t.dossier("e"));
    (e, x, d, f)
}

// --- Sur de vrais fichiers ---

#[test]
fn f8_puis_f7_copie_depuis_l_arrivee() {
    let (mut e, x, d, f) = x_d_e();
    e.deplacer(&x, &d);
    e.copier(&x, &f);
    assert_eq!(e.parties(), 1, "le déplacement seul");
    let dits = e.finir();
    assert_eq!(e.lire(r"d\x.txt"), "x", "{dits:?}");
    assert_eq!(e.lire(r"e\x.txt"), "x", "{dits:?}");
    assert!(!x.exists());
}

#[test]
fn une_suppression_ne_suit_pas_un_deplacement() {
    for definitif in [true, false] {
        let (mut e, x, d, _) = x_d_e();
        e.deplacer(&x, &d);
        e.supprimer(&x, definitif);
        let dits = e.finir();
        assert_eq!(abandons(&dits), 1, "{dits:?}");
        assert_eq!(e.lire(r"d\x.txt"), "x");
        assert!(e.t.dans_la_corbeille().is_empty());
    }
}

/// De même quand la boîte de Maj+Suppr est ouverte, et pour ce qui est sous un dossier déplacé.
#[test]
fn une_suppression_reservee_ne_suit_pas_un_deplacement() {
    let (mut e, x, d, _) = x_d_e();
    e.deplacer(&e.t.chemin("a"), &d);
    let boite = e.t.chantier().reserver_la_suppression(FENETRE, vec![x]);
    let mut dits = e.finir();
    let suites = e.t.chantier().confirmer_la_reserve(boite);
    dits.extend(avis(&suites));
    dits.extend(e.finir());
    assert_eq!(abandons(&dits), 1, "{dits:?}");
    assert_eq!(e.lire(r"d\a\x.txt"), "x");
}

#[test]
fn deux_f8_puis_f7() {
    // Le second F8 reste sans objet, et la copie part de l'arrivée.
    let (mut e, x, d, f) = x_d_e();
    e.deplacer(&x, &d);
    e.deplacer(&x, &d);
    e.copier(&x, &f);
    let dits = e.finir();
    assert_eq!(dits, ["1 élément déplacé ici.", "1 élément copié ici."]);
    assert_eq!(e.lire(r"d\x.txt"), "x");
    assert_eq!(e.lire(r"e\x.txt"), "x");
}

#[test]
fn l_arrivee_suit_son_dossier_deplace() {
    let (mut e, x, d, f) = x_d_e();
    e.deplacer(&d, &f);
    e.copier(&x, &d);
    let _ =
        e.t.chantier()
            .creer(FENETRE, d, Genre::FichierTexte, "neuf.txt".into());
    assert_eq!(e.parties(), 1, "le dossier d'abord");
    let dits = e.finir();
    assert_eq!(
        noms(&e.t.chemin(r"e\d")),
        ensemble(["x.txt", "neuf.txt"]),
        "{dits:?}"
    );
    assert_eq!(noms(&e.t.racine), ensemble(["a", "e"]));
}

#[test]
fn aller_retour_avant_la_troisieme() {
    // Déplacé puis ramené : la copie part de là où il est revenu, et un nouveau F8 le renvoie.
    let (mut e, x, d, f) = x_d_e();
    e.deplacer(&x, &d);
    e.deplacer(&d.join("x.txt"), &e.t.chemin("a"));
    e.copier(&x, &f);
    e.deplacer(&x, &d);
    let dits = e.finir();
    assert_eq!(e.lire(r"e\x.txt"), "x", "{dits:?}");
    assert_eq!(noms(&d), ensemble(["x.txt"]), "{dits:?}");
    assert!(noms(&e.t.chemin("a")).is_empty());
}

#[test]
fn le_parent_deplace_emmene_l_enfant() {
    let (mut e, x, d, f) = x_d_e();
    e.deplacer(&e.t.chemin("a"), &d);
    e.copier(&x, &f);
    e.renommer(&x, "y.txt");
    let dits = e.finir();
    assert_eq!(e.lire(r"e\x.txt"), "x", "{dits:?}");
    assert_eq!(noms(&e.t.chemin(r"d\a")), ensemble(["y.txt"]), "{dits:?}");
}

#[test]
fn l_enfant_deplace_avant_son_parent() {
    // L'enfant est parti ailleurs : le parent, déplacé ensuite, ne l'emmène plus.
    let (mut e, x, d, f) = x_d_e();
    e.deplacer(&x, &d);
    e.deplacer(&e.t.chemin("a"), &f);
    e.renommer(&x, "y.txt");
    let dits = e.finir();
    assert_eq!(noms(&d), ensemble(["y.txt"]), "{dits:?}");
    assert!(noms(&e.t.chemin(r"e\a")).is_empty());
}

#[test]
fn ctrl_z_d_un_deplacement_est_suivi() {
    let (mut e, x, d, f) = x_d_e();
    e.deplacer(&x, &d);
    e.finir();
    e.t.banc.fictif.retenir.set(true);
    let _ = e.t.chantier().annuler(FENETRE);
    e.copier(&d.join("x.txt"), &f);
    assert_eq!(e.parties(), 1);
    let dits = e.finir();
    assert_eq!(e.lire(r"e\x.txt"), "x", "{dits:?}");
    assert_eq!(e.lire(r"a\x.txt"), "x");
}

#[test]
fn la_casse_seule_est_suivie() {
    let (mut e, x, d, _) = x_d_e();
    e.renommer(&x, "X.txt");
    e.deplacer(&x, &d);
    let dits = e.finir();
    assert_eq!(noms(&d), ensemble(["X.txt"]), "{dits:?}");
}

#[test]
fn un_nom_repris_entre_temps_ne_trompe_pas_la_copie() {
    // `y` prend le nom que `x` vient de quitter : la copie demandée sur `x` reste sur `x`.
    let (mut e, x, d, f) = x_d_e();
    let y = e.t.fichier(r"a\y.txt", "y");
    e.deplacer(&x, &d);
    e.renommer(&y, "x.txt");
    e.copier(&x, &f);
    let dits = e.finir();
    assert_eq!(e.lire(r"e\x.txt"), "x", "{dits:?}");
    assert_eq!(e.lire(r"a\x.txt"), "y");
}

#[test]
fn un_dossier_fusionne_n_est_pas_suivi() {
    // `sous` se fond dans celui de `d` : le suivre copierait aussi `ancien.txt`, jamais demandé.
    let mut e = tenu();
    e.t.banc.fictif.remplacer.set(true);
    let x = e.t.fichier(r"a\sous\x.txt", "x");
    e.t.fichier(r"d\sous\ancien.txt", "ancien");
    let (d, f, g) = (e.t.chemin("d"), e.t.dossier("f"), e.t.dossier("g"));
    let sous = e.t.chemin(r"a\sous");
    e.deplacer(&sous, &d);
    e.copier(&sous, &f);
    // Ce fichier-là, Windows a dit où il est allé.
    e.copier(&x, &g);
    let dits = e.finir();
    assert!(noms(&f).is_empty(), "{dits:?}");
    assert_eq!(e.lire(r"g\x.txt"), "x", "{dits:?}");
    assert_eq!(
        noms(&e.t.chemin(r"d\sous")),
        ensemble(["ancien.txt", "x.txt"])
    );
}

#[test]
fn rien_ne_se_met_dans_soi_meme_en_suivant() {
    // Mettre `e` dans `d`, qui vient d'entrer dans `e` : refusé, et rien ne bouge.
    for effet in [EffetsDepot::COPIE, EffetsDepot::DEPLACEMENT] {
        let (mut e, x, d, f) = x_d_e();
        e.deplacer(&x, &f);
        e.deplacer(&d, &f);
        e.deposer(&f, &d, effet);
        let dits = e.finir();
        let refus = "Un dossier ne peut pas être collé dans lui-même.";
        assert_eq!(dits.last().unwrap(), refus, "{dits:?}");
        assert_eq!(noms(&f), ensemble(["d", "x.txt"]));
        assert!(noms(&f.join("d")).is_empty());
        assert_eq!(noms(&e.t.racine), ensemble(["a", "e"]));
    }
}

#[test]
fn un_collage_suit_un_deplacement_fini_pendant_sa_lecture() {
    let (mut e, x, d, f) = x_d_e();
    e.t.banc.fictif.retenir_les_lectures.set(true);
    let _ = e.t.chantier().copier(FENETRE, vec![x.clone()]);
    e.deplacer(&x, &d);
    let _ = e.t.chantier().coller(FENETRE, f);
    e.la_premiere();
    e.t.banc.fictif.finir_les_lectures();
    let dits = e.finir();
    assert_eq!(e.lire(r"e\x.txt"), "x", "{dits:?}");
}

/// Des résultats se relisent pendant que leur fichier finit de partir : la copie le suit, la suppression non.
#[test]
fn des_resultats_deplaces_pendant_leur_relecture() {
    for suivie in [true, false] {
        let (mut e, x, d, f) = x_d_e();
        e.t.banc.fictif.retenir_les_relectures.set(true);
        e.deplacer(&x, &d);
        let demande = if suivie {
            Demande::Copier {
                sources: vec![x],
                dossier: f.clone(),
            }
        } else {
            Demande::Supprimer { cibles: vec![x] }
        };
        let _ = e.t.chantier().agir_sur_des_resultats(FENETRE, demande);
        let mut dits = e.la_premiere();
        e.t.banc.fictif.finir_les_relectures(true);
        dits.extend(e.finir());
        assert_eq!(e.lire(r"d\x.txt"), "x", "{dits:?}");
        assert_eq!(f.join("x.txt").exists(), suivie, "{dits:?}");
        if !suivie {
            assert!(dits.last().unwrap().contains("n'existe plus"), "{dits:?}");
        }
    }
}

// --- Sur ce que Windows répondrait ---

/// Un déplacement finit sur `bilan` ; ce que demandent alors les envois faits pendant qu'il courait.
fn apres(bilan: Bilan, envois: Vec<Depot>) -> Vec<Demande> {
    let mut b = simule();
    b.fictif.retenir.set(true);
    b.fictif.bilans.borrow_mut().push_back(bilan);
    // Tout `C:\a` : chaque envoi l'attend.
    let premier = depot(vec![p(r"C:\a")], p(r"C:\z"), EffetsDepot::DEPLACEMENT);
    let _ = b.chantier.deposer(premier);
    for envoi in envois {
        let _ = b.chantier.deposer(envoi);
    }
    b.deja_la();
    assert_eq!(b.fictif.demandes.borrow().len(), 1);
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos();
    b.fictif.demandes.borrow()[1..].to_vec()
}

fn copie(sources: &[&str], dossier: &str) -> Depot {
    let sources = sources.iter().map(|s| p(s)).collect();
    depot(sources, p(dossier), EffetsDepot::COPIE)
}

fn copier(sources: &[&str], dossier: &str) -> Demande {
    Demande::Copier {
        sources: sources.iter().map(|s| p(s)).collect(),
        dossier: p(dossier),
    }
}

fn deplacement(couples: &[(&str, &str)]) -> Bilan {
    Bilan {
        faite: Some(Faite::Deplacement {
            paires: paires(couples),
        }),
        crees: couples.iter().map(|(_, apres)| p(apres)).collect(),
        ..Bilan::default()
    }
}

#[test]
fn vers_un_autre_disque_seul_ce_qui_est_parti_est_suivi() {
    // Windows annonce un dossier avant son contenu : `d` est encore là, en partie.
    let bilan = Bilan {
        annulee: true,
        restes: vec![p(r"C:\a\d")],
        ..deplacement(&[(r"C:\a\x", r"D:\b\x"), (r"C:\a\d", r"D:\b\d")])
    };
    let envoi = copie(&[r"C:\a\x", r"C:\a\d", r"C:\a\d\y", r"C:\a\z"], r"C:\f");
    let attendu = copier(&[r"D:\b\x", r"C:\a\d", r"C:\a\d\y", r"C:\a\z"], r"C:\f");
    assert_eq!(apres(bilan, vec![envoi]), [attendu]);
}

#[test]
fn deux_homonymes_arrives_au_meme_endroit_ne_sont_pas_suivis() {
    // Le second a remplacé le premier : `C:\b\x` n'est plus sûrement l'un ou l'autre.
    let bilan = deplacement(&[(r"C:\a\x", r"C:\b\x"), (r"C:\a\s\x", r"C:\b\x")]);
    let envoi = copie(&[r"C:\a\x"], r"C:\f");
    assert_eq!(apres(bilan, vec![envoi]), [copier(&[r"C:\a\x"], r"C:\f")]);
}

#[test]
fn une_arrivee_douteuse_n_est_pas_suivie() {
    let bilan = Bilan {
        douteux: vec![p(r"C:\b\X"), p(r"C:\b\d\y")],
        ..deplacement(&[(r"C:\a\x", r"C:\b\x"), (r"C:\a\d", r"C:\b\d")])
    };
    let envoi = copie(&[r"C:\a\x", r"C:\a\d\y", r"C:\a\d\z"], r"C:\f");
    let attendu = copier(&[r"C:\a\x", r"C:\a\d\y", r"C:\b\d\z"], r"C:\f");
    assert_eq!(apres(bilan, vec![envoi]), [attendu]);
}

#[test]
fn un_fichier_d_une_fusion_n_en_cache_pas_un_autre() {
    // `d` arrive d'un bloc, puis un autre `d` s'y fond : son `y` a pris la place de celui du premier.
    let bilan = deplacement(&[(r"C:\a\d", r"C:\b\d"), (r"C:\a\s\d\y", r"C:\b\d\y")]);
    let envoi = copie(&[r"C:\a\d\y", r"C:\a\d\z", r"C:\a\s\d\y"], r"C:\f");
    let attendu = copier(&[r"C:\a\d\y", r"C:\b\d\z", r"C:\b\d\y"], r"C:\f");
    assert_eq!(apres(bilan, vec![envoi]), [attendu]);
}

#[test]
fn un_dossier_arrive_puis_grossi_d_une_fusion_n_est_pas_suivi() {
    let mut bilan = deplacement(&[(r"C:\a\d", r"C:\b\d")]);
    bilan.crees.push(p(r"C:\b\d"));
    let envoi = copie(&[r"C:\a\d"], r"C:\f");
    assert_eq!(apres(bilan, vec![envoi]), [copier(&[r"C:\a\d"], r"C:\f")]);
}

/// `a` et `b` échangent leurs noms.
fn echange() -> Bilan {
    let couples = [(r"C:\a\a", r"C:\a\b"), (r"C:\a\b", r"C:\a\a")];
    Bilan {
        faite: Some(Faite::RenommageEnLot {
            paires: paires(&couples),
        }),
        ..deplacement(&couples)
    }
}

#[test]
fn un_echange_de_noms_est_suivi_d_un_coup() {
    let envois = vec![
        copie(&[r"C:\a\a", r"C:\a\b\y"], r"C:\f"),
        copie(&[r"C:\a\x"], r"C:\a\a"),
    ];
    let attendus = [
        copier(&[r"C:\a\b", r"C:\a\a\y"], r"C:\f"),
        copier(&[r"C:\a\x"], r"C:\a\b"),
    ];
    assert_eq!(apres(echange(), envois), attendus);
}

#[test]
fn un_collage_en_lecture_suit_un_echange_d_un_coup() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    b.fictif.retenir_les_lectures.set(true);
    b.fictif.bilans.borrow_mut().push_back(echange());
    let _ = b.chantier.copier(FENETRE, vec![p(r"C:\a\a")]);
    let _ = b.chantier.deposer(depot(
        vec![p(r"C:\a")],
        p(r"C:\z"),
        EffetsDepot::DEPLACEMENT,
    ));
    let _ = b.chantier.coller(FENETRE, p(r"C:\a\b"));
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.deja_la();
    b.fictif.finir_les_lectures();
    b.au_repos();
    let attendu = copier(&[r"C:\a\b"], r"C:\a\a");
    assert_eq!(b.fictif.demandes.borrow()[1..], [attendu]);
}
