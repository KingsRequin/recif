//! Les résultats après une opération de Récif, dont Everything n'a encore rien vu.

use std::cell::Cell;

use recif_core::noms_suivis::Deplacements;

use super::*;
use crate::apercu::horloge;
use crate::exterieur::Relu;

const RAPPORT: &str = r"sous\rapport.txt";
const RAPPORT_2: &str = r"sous\rapport 2.txt";

/// « rapport » cherché dans le dossier : deux résultats dans `sous`, qui existent.
fn cherche() -> Banc {
    let mut b = banc(&["rapport.txt", RAPPORT_2, RAPPORT]);
    b.p.filtrer("rapport");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[RAPPORT, RAPPORT_2], true);
    b
}

/// Une horloge que l'essai pousse.
pub(in crate::panneau::tests) fn horloge_posee() -> Rc<Cell<Duration>> {
    let heure = Rc::new(Cell::new(Duration::from_secs(100)));
    let lue = heure.clone();
    horloge::poser(Rc::new(move || lue.get()));
    heure
}

impl Banc {
    /// Une opération de Récif vient de changer ces éléments.
    pub(super) fn touche(&mut self, noms: &[&str]) {
        let chemins: Vec<PathBuf> = noms.iter().map(|nom| self.dossier().join(nom)).collect();
        self.p.relire_ces_resultats(&chemins);
        self.recevoir();
    }

    pub(super) fn deplace(&mut self, ancien: &str, nouveau: &str) -> bool {
        let paires = [(self.dossier().join(ancien), self.dossier().join(nouveau))];
        self.p
            .suivre_parmi_les_resultats(&Deplacements::de(&paires))
    }

    /// La minuterie de la relance sonne.
    pub(super) fn sonne(&mut self) {
        let recherche = self.p.resultats().unwrap().numero();
        self.p.recevoir(Lecture::Relancer { recherche });
    }

    /// La recherche repart, et cet étage est tout ce qu'elle rend.
    fn relance(&mut self, noms: &[&str]) {
        self.p.relancer();
        let a = self.demandes().pop().expect("une demande");
        self.etage(&a, SousDossiers, noms, true);
    }

    fn total(&self) -> Option<u32> {
        self.p.resultats().unwrap().etages()[0].total
    }
}

#[test]
fn un_resultat_disparu_n_est_jamais_une_cible() {
    let mut b = cherche();
    b.choisir(RAPPORT);
    fs::remove_file(b.dossier().join(RAPPORT)).unwrap();
    let chemin = b.dossier().join(RAPPORT);
    assert!(b.p.perdre_ces_resultats(&[chemin]));
    assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2]);
    assert!(b.p.cibles().is_empty());
    assert_eq!(b.total(), Some(1));
    // Everything, en retard, le rend encore : le disque a raison.
    b.relance(&[RAPPORT, RAPPORT_2]);
    b.recevoir();
    assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2]);
    assert_eq!(b.total(), Some(1));
}

/// Beaucoup d'éléments effacés d'un coup : le dossier se parcourt une fois, pas une fois par élément.
#[test]
fn un_lot_efface_parcourt_le_dossier_une_fois() {
    let fichiers: Vec<String> = (0..500).map(|i| format!("rapport {i}.txt")).collect();
    let tous: Vec<&str> = fichiers.iter().map(String::as_str).collect();
    let mut b = banc(&tous);
    b.p.filtrer("rapport");
    let (effaces, restent) = tous.split_at(499);
    let chemins: Vec<PathBuf> = effaces.iter().map(|nom| b.dossier().join(nom)).collect();
    PARCOURS.set(0);
    assert!(b.p.perdre_ces_resultats(&chemins));
    assert_eq!(PARCOURS.get(), 1);
    assert_eq!(noms(&b.p), restent);
}

#[test]
fn un_dossier_disparu_emmene_ses_resultats_et_revient_avec_eux() {
    let mut b = cherche();
    fs::rename(b.dossier().join("sous"), b.dossier().join("ailleurs")).unwrap();
    b.touche(&["sous"]);
    assert_eq!(noms(&b.p), ["rapport.txt"]);
    b.relance(&[RAPPORT, RAPPORT_2]);
    assert_eq!(noms(&b.p), ["rapport.txt"]);
    // Ctrl+Z le ramène : la recherche se relance, et ses résultats sont de retour.
    fs::rename(b.dossier().join("ailleurs"), b.dossier().join("sous")).unwrap();
    b.touche(&["sous"]);
    b.relance(&[RAPPORT, RAPPORT_2]);
    assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2, RAPPORT]);
}

#[test]
fn ce_qui_revient_ou_change_se_montre_sans_attendre() {
    let mut b = cherche();
    b.choisir(RAPPORT_2);
    fs::remove_file(b.dossier().join(RAPPORT)).unwrap();
    b.touche(&[RAPPORT]);
    assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2]);
    // Ctrl+Z.
    fs::write(b.dossier().join(RAPPORT), "restauré").unwrap();
    fs::write(b.dossier().join(r"sous\image.png"), "hors recherche").unwrap();
    b.touche(&[RAPPORT, r"sous\image.png"]);
    assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2, RAPPORT]);
    assert_eq!(choisis(&b.p), [RAPPORT_2], "le choix ne bouge pas");
    let taille = |b: &Banc| b.p.contenu().entrees()[2].taille;
    assert_eq!(taille(&b), "restauré".len() as u64);
    // Everything ne l'a pas encore revu.
    b.relance(&[RAPPORT_2]);
    assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2, RAPPORT]);
    assert_eq!(b.total(), Some(2));
}

#[test]
fn partout_une_copie_arrive_a_son_etage() {
    let mut b = banc(&[RAPPORT]);
    b.p.porter_la_recherche(Portee::Partout);
    b.p.chercher(Recherche {
        texte: "rapport".into(),
        portee: Portee::Partout,
        ..Recherche::default()
    });
    let a = b.demande();
    b.etage(&a, Courant, &[], true);
    remplir(
        &b.dossier(),
        &["node_modules"],
        &[r"node_modules\rapport.js"],
    );
    b.touche(&[RAPPORT, r"node_modules\rapport.js"]);
    let etages: Vec<_> = (b.p.resultats().unwrap().etages().iter())
        .map(|e| (e.endroit, e.entrees.len(), e.total))
        .collect();
    // Le dossier temporaire est sous AppData : tout y est technique.
    assert_eq!(etages, [(Courant, 0, Some(0)), (Technique, 2, Some(2))]);
    let rapport = b.dossier().join(RAPPORT).display().to_string();
    assert!(noms(&b.p).contains(&rapport));
    // Everything le range ailleurs : il ne se montre pas deux fois.
    b.p.relancer();
    let a = b.demande();
    b.etage(&a, Courant, &[&rapport], false);
    b.etage(&a, Technique, &[], true);
    assert_eq!(noms(&b.p).iter().filter(|n| **n == rapport).count(), 1);
}

#[test]
fn un_dossier_renomme_garde_ses_resultats_et_leur_choix() {
    let mut b = cherche();
    b.choisir(RAPPORT_2);
    fs::rename(b.dossier().join("sous"), b.dossier().join("neuf")).unwrap();
    assert!(b.deplace("sous", "neuf"));
    b.touche(&["sous", "neuf"]);
    let neufs = [r"neuf\rapport 2.txt", r"neuf\rapport.txt"];
    let mut montres = noms(&b.p);
    montres.sort();
    assert_eq!(montres, [neufs[0], neufs[1], "rapport.txt"]);
    assert_eq!(choisis(&b.p), [neufs[0]]);
    let choisi = b.p.chemin_de(&choisis(&b.p)[0]).unwrap();
    assert_eq!(choisi, b.dossier().join(neufs[0]));
    // Sorti du dossier montré, il n'est plus un résultat d'ici.
    let dehors = b.dossier().with_file_name("dehors");
    let paires = [(b.dossier().join("neuf"), dehors)];
    assert!(b.p.suivre_parmi_les_resultats(&Deplacements::de(&paires)));
    assert_eq!(noms(&b.p), ["rapport.txt"]);
}

#[test]
fn partout_un_dossier_renomme_change_les_chemins_entiers() {
    let mut b = banc(&["image.png"]);
    b.p.chercher(Recherche {
        texte: "rapport".into(),
        portee: Portee::Partout,
        ..Recherche::default()
    });
    let a = b.demande();
    b.etage(
        &a,
        Courant,
        &[r"Q:\a\rapport.txt", r"Q:\ab\rapport.txt"],
        true,
    );
    b.choisir(r"Q:\a\rapport.txt");
    let paires = [(PathBuf::from(r"Q:\a"), PathBuf::from(r"R:\b"))];
    assert!(b.p.suivre_parmi_les_resultats(&Deplacements::de(&paires)));
    assert_eq!(noms(&b.p), [r"Q:\ab\rapport.txt", r"R:\b\rapport.txt"]);
    assert_eq!(choisis(&b.p), [r"R:\b\rapport.txt"]);
}

#[test]
fn renomme_il_reste_jusqu_a_un_autre_texte_ou_f5() {
    for f5 in [false, true] {
        let mut b = cherche();
        b.choisir(RAPPORT);
        b.p.commencer_renommage().unwrap();
        assert!(matches!(
            b.p.valider_nom("note.txt"),
            Validation::Renommer { .. }
        ));
        fs::rename(
            b.dossier().join(RAPPORT),
            b.dossier().join(r"sous\note.txt"),
        )
        .unwrap();
        b.deplace(RAPPORT, r"sous\note.txt");
        b.touche(&[RAPPORT, r"sous\note.txt"]);
        // La relance ne le trouve plus, puisqu'il ne correspond plus.
        b.relance(&[RAPPORT_2]);
        let mut montres = noms(&b.p);
        montres.sort();
        assert_eq!(montres, ["rapport.txt", r"sous\note.txt", RAPPORT_2]);
        assert_eq!(choisis(&b.p), [r"sous\note.txt"]);
        if f5 {
            b.p.actualiser();
            b.lire();
            let a = b.demandes().pop().unwrap();
            b.etage(&a, SousDossiers, &[RAPPORT_2], true);
            assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2]);
        } else {
            b.p.filtrer("rappor");
            assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2]);
        }
    }
}

/// La surveillance du dossier montré peut dire le renommage avant ou après sa fin.
#[test]
fn renomme_dans_le_dossier_meme_il_reste_aussi() {
    for surveillance_d_abord in [true, false] {
        let mut b = cherche();
        b.choisir("rapport.txt");
        b.p.commencer_renommage().unwrap();
        assert!(matches!(
            b.p.valider_nom("note.txt"),
            Validation::Renommer { .. }
        ));
        let vu = |b: &mut Banc| {
            let renomme = Changement::Renomme {
                ancien: "rapport.txt".into(),
                nouveau: "note.txt".into(),
            };
            b.salve(vec![renomme], &["note.txt"]);
        };
        fs::rename(
            b.dossier().join("rapport.txt"),
            b.dossier().join("note.txt"),
        )
        .unwrap();
        if surveillance_d_abord {
            vu(&mut b);
        }
        b.deplace("rapport.txt", "note.txt");
        b.touche(&["rapport.txt", "note.txt"]);
        if !surveillance_d_abord {
            vu(&mut b);
        }
        assert_eq!(noms(&b.p), ["note.txt", RAPPORT_2, RAPPORT]);
        assert_eq!(choisis(&b.p), ["note.txt"], "{surveillance_d_abord}");
    }
}

#[test]
fn un_etage_relance_ne_ferme_pas_le_renommage() {
    let mut b = cherche();
    b.choisir(RAPPORT);
    b.p.commencer_renommage().unwrap();
    // Everything ne rend plus l'élément, qui existe toujours.
    b.relance(&[RAPPORT_2]);
    assert_eq!(b.p.renommage(), Some(OsStr::new(RAPPORT)));
    // Son dossier change de nom : le champ suit.
    b.deplace("sous", "neuf");
    assert_eq!(b.p.renommage(), Some(OsStr::new(r"neuf\rapport.txt")));
    // Un autre choix le ferme : l'élément est là, il n'y a rien à dire.
    b.choisir("rapport.txt");
    assert_eq!(b.p.renommage(), None);
    assert_eq!(b.p.prendre_renommage_perdu(), None);
}

#[test]
fn la_recherche_se_relance_une_fois_apres_la_derniere_operation() {
    let heure = horloge_posee();
    let mut b = cherche();
    b.choisir(RAPPORT_2);
    b.defiler(12.0);
    let avancer = |ms| heure.set(heure.get() + Duration::from_millis(ms));
    // Une rafale : trois opérations en une seconde et demie.
    for _ in 0..3 {
        b.touche(&[RAPPORT]);
        avancer(500);
        b.sonne();
        assert!(b.demandes().is_empty());
    }
    avancer(499);
    b.sonne();
    assert!(
        b.demandes().is_empty(),
        "moins d'une seconde après la dernière"
    );
    avancer(1);
    b.sonne();
    let a = b.demande();
    b.etage(&a, SousDossiers, &[RAPPORT, RAPPORT_2], true);
    assert_eq!(choisis(&b.p), [RAPPORT_2]);
    assert_eq!(b.p.contenu().defilement.haut, 12.0);
    avancer(10_000);
    b.sonne();
    assert!(b.demandes().is_empty(), "une seule fois");
}

#[test]
fn ce_qui_est_ailleurs_ou_perime_ne_relance_rien() {
    let heure = horloge_posee();
    let mut b = cherche();
    b.p.relire_ces_resultats(&[b.dossier().with_file_name("voisin.txt")]);
    heure.set(heure.get() + Duration::from_secs(5));
    b.sonne();
    assert!(b.demandes().is_empty(), "hors du dossier montré");
    // Une relecture revient après un changement de portée : ses noms ne veulent plus rien dire.
    b.fictif.retenir_les_relectures.set(true);
    b.touche(&[RAPPORT]);
    b.p.porter_la_recherche(Portee::Partout);
    let a = b.demande();
    b.etage(&a, Courant, &[r"Q:\rapport.txt"], true);
    fs::remove_file(b.dossier().join(RAPPORT)).unwrap();
    b.fictif.finir_les_relectures(true);
    b.recevoir();
    assert_eq!(noms(&b.p), [r"Q:\rapport.txt"]);
}

#[test]
fn un_disque_muet_ne_fait_rien_disparaitre() {
    let mut b = banc(&["image.png"]);
    b.p.chercher(Recherche {
        texte: "rapport".into(),
        portee: Portee::Partout,
        ..Recherche::default()
    });
    let a = b.demande();
    b.etage(&a, Courant, &[r"Q:\a\rapport.txt"], true);
    b.p.relire_ces_resultats(&[PathBuf::from(r"Q:\a\rapport.txt")]);
    b.recevoir();
    assert_eq!(noms(&b.p), [r"Q:\a\rapport.txt"]);
}

/// La fenêtre se ferme dans la seconde qui suit une opération : cachée, elle ne cherche plus rien, même si
/// une relecture qui revient ramène un élément.
#[test]
fn une_fenetre_qui_se_ferme_ne_relance_rien() {
    let heure = horloge_posee();
    let mut b = cherche();
    let chemin = b.dossier().join(RAPPORT);
    b.p.perdre_ces_resultats(&[chemin]);
    b.touche(&[RAPPORT_2]);
    b.fictif.retenir_les_relectures.set(true);
    b.touche(&[RAPPORT]);
    b.p.suspendre();
    b.fictif.finir_les_relectures(true);
    b.recevoir();
    heure.set(heure.get() + Duration::from_secs(5));
    b.sonne();
    assert!(b.demandes().is_empty());
}

/// Partie après l'échéance, une demande a vu l'opération ; partie avant, peut-être pas.
#[test]
fn seule_une_echeance_a_venir_survit_a_une_frappe_ou_a_f5() {
    let frapper: fn(&mut Banc) = |b| b.p.filtrer("rappor");
    let relire: fn(&mut Banc) = |b| {
        b.p.actualiser();
        b.lire();
    };
    for geste in [frapper, relire] {
        for (avant, relances) in [(500, 1), (5_000, 0)] {
            let heure = horloge_posee();
            let mut b = cherche();
            b.touche(&[RAPPORT]);
            heure.set(heure.get() + Duration::from_millis(avant));
            geste(&mut b);
            let a = b.demande();
            b.etage(&a, SousDossiers, &[RAPPORT, RAPPORT_2], true);
            heure.set(heure.get() + Duration::from_millis(500));
            b.sonne();
            assert_eq!(b.demandes().len(), relances, "{avant} ms après");
        }
    }
}

/// Supprimé, puis recréé par un autre programme sur un disque qui tarde à répondre : la recherche repart une
/// fois pour le redemander, pas sans fin.
#[test]
fn un_revenu_illisible_se_redemande_une_fois_plus_tard() {
    for lisible in [true, false] {
        let heure = horloge_posee();
        let mut b = cherche();
        let chemin = b.dossier().join(RAPPORT);
        b.p.perdre_ces_resultats(&[chemin]);
        b.fictif.retenir_les_relectures.set(true);
        let rendre = |b: &mut Banc, lisible| {
            let a = b.demande();
            b.etage(&a, SousDossiers, &[RAPPORT, RAPPORT_2], true);
            b.fictif.finir_les_relectures(lisible);
            b.recevoir();
        };
        b.p.relancer();
        rendre(&mut b, false);
        assert_eq!(noms(&b.p), ["rapport.txt", RAPPORT_2]);
        b.sonne();
        assert!(b.demandes().is_empty(), "pas aussitôt");
        heure.set(heure.get() + Duration::from_secs(10));
        b.sonne();
        rendre(&mut b, lisible);
        assert_eq!(noms(&b.p).contains(&RAPPORT.to_owned()), lisible);
        if !lisible {
            heure.set(heure.get() + Duration::from_secs(100));
            b.sonne();
            assert!(b.demandes().is_empty(), "une seule fois");
        }
    }
}

/// Un dossier revenu relance la recherche aussitôt, même si un autre élément, qui ne s'est pas laissé relire,
/// attendait ses dix secondes ; lui garde sa seconde chance.
#[test]
fn un_revenu_relance_aussitot_malgre_un_illisible_qui_attend() {
    let heure = horloge_posee();
    let mut b = cherche();
    let chemins = [RAPPORT, RAPPORT_2].map(|nom| b.dossier().join(nom));
    b.p.perdre_ces_resultats(&chemins);
    b.fictif.retenir_les_relectures.set(true);
    let rendre = |b: &mut Banc, lisible| {
        let a = b.demande();
        b.etage(&a, SousDossiers, &[RAPPORT, RAPPORT_2], true);
        b.fictif.finir_les_relectures(lisible);
        b.recevoir();
    };
    b.p.relancer();
    rendre(&mut b, false);
    b.sonne();
    assert!(b.demandes().is_empty(), "illisibles : pas aussitôt");
    // Le disque dit l'un d'eux revenu, une seconde plus tard.
    heure.set(heure.get() + Duration::from_secs(1));
    let mut revenu = trouves(&[RAPPORT_2]).remove(0);
    revenu.nom = "rapport 2.txt".into();
    let resultats = b.p.resultats().unwrap();
    let relus = Lecture::Relus {
        recherche: resultats.numero(),
        partout: resultats.partout(),
        relus: vec![(RAPPORT_2.into(), Relu::La(revenu))],
    };
    b.p.recevoir(relus);
    b.sonne();
    rendre(&mut b, false);
    assert!(!noms(&b.p).contains(&RAPPORT.to_owned()));
    // L'autre se redemande à son heure, une fois.
    heure.set(heure.get() + Duration::from_secs(9));
    b.sonne();
    rendre(&mut b, true);
    assert!(noms(&b.p).contains(&RAPPORT.to_owned()));
    // Revenu, il relance aussi, puis plus rien n'attend.
    b.sonne();
    rendre(&mut b, true);
    heure.set(heure.get() + Duration::from_secs(100));
    b.sonne();
    assert!(b.demandes().is_empty());
}
