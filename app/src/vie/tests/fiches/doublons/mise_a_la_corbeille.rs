//! Du bouton de la boîte à la fin de l'opération : elle ne dit que ce qui est fait, et ne retire que ce qui est parti.

use recif_core::annulation::{ALaCorbeille, Faite};
use recif_core::corbeille::Fiche;
use recif_sys::liste::chemin_etendu;
use recif_sys::operations::Bilan;

use super::*;
use crate::actions::chantier::agir_au_chantier;
use crate::liaison::outils::doublons::{paniquer_au_compte_pour_un_essai, se_compte_pour_un_essai};

const EN_COURS: &str = "Mise à la corbeille…";

impl Essai {
    fn etat_dit(&self) -> String {
        self.doublons().get_etat().into()
    }

    /// Où la recherche a trouvé ce fichier.
    fn au(&self, nom: &str) -> PathBuf {
        self.banc.chemin("e").join(nom)
    }

    /// La prochaine opération mettra ces fichiers à la corbeille, et laissera ceux-là.
    fn prevoir(&self, partis: &[&str], restes: &[&str], erreurs: &[&str]) {
        let elements = partis.iter().map(|nom| ALaCorbeille {
            origine: self.au(nom),
            dans_la_corbeille: format!(r"C:\$Recycle.Bin\Fictif\$R{}", nom.len()).into(),
        });
        let elements: Vec<_> = elements.collect();
        self.fictif.bilans.borrow_mut().push_back(Bilan {
            avance: !elements.is_empty(),
            faite: (!elements.is_empty()).then_some(Faite::Corbeille { elements }),
            erreurs: erreurs.iter().map(|e| (*e).to_owned()).collect(),
            restes: restes.iter().map(|nom| self.au(nom)).collect(),
            ..Bilan::default()
        });
    }
}

#[test]
fn rien_ne_se_dit_ni_ne_se_retire_avant_la_fin() {
    let e = sur(&DEUX);
    e.garder(true);
    e.fictif.retenir.set(true);
    e.jeter();
    assert_eq!(e.jetes().len(), 1);
    assert_eq!((e.etat_dit().as_str(), e.message()), (EN_COURS, "".into()));
    assert_eq!(e.vues().len(), 7);
    let d = e.doublons();
    assert!(d.get_fige() && d.get_occupee() && !d.get_pret());
    // Un second clic ne fait rien de plus.
    e.jeter();
    assert_eq!(e.jetes().len(), 1);
    e.fictif.finir();
    e.tourner();
    assert_eq!(e.vues(), []);
    assert!(!d.get_fige() && !d.get_occupee() && !d.get_grave());
    assert_eq!(
        e.message(),
        "3 fichiers mis à la corbeille. Ferme cette boîte, et Ctrl+Z les rend."
    );
}

/// Pendant qu'un ouvrier refait la liste, la recherche en trouve encore : rien ne se perd.
#[test]
fn ce_qui_arrive_pendant_le_compte_reste() {
    let e = sur(&DEUX);
    e.garder(true);
    e.fictif.retenir.set(true);
    e.jeter();
    e.fictif.finir();
    while !se_compte_pour_un_essai(e.numero) {
        e.boucle.recv_timeout(Duration::from_secs(60)).unwrap()();
    }
    trouver_pour_un_essai(e.numero, vec![inconnu(1, 5_000)]);
    e.tourner();
    assert_eq!(e.noms_vus(), ["2 fichiers de 4,9 Ko", "1-1", "1-2"]);
}

#[test]
fn ce_qui_n_est_pas_parti_reste_et_se_dit() {
    let e = sur(&DEUX);
    e.garder(true);
    e.prevoir(
        &["a.txt"],
        &[r"sous\b.txt", "d.txt"],
        &["« b.txt » : Accès refusé."],
    );
    e.jeter();
    assert_eq!(e.jetes().len(), 1);
    // Il reste deux fichiers du grand groupe : il reste aussi. Rien n'est parti du petit.
    let mut noms = e.noms_vus();
    assert_eq!(noms.remove(0), "2 fichiers de 16 o");
    noms.sort();
    assert_eq!(
        noms,
        ["2 fichiers de 3 o", "b.txt", "c.txt", "d.txt", "e.txt"]
    );
    assert_eq!(e.les_coches(), ["b.txt", "d.txt"]);
    assert_eq!(
        e.message(),
        "1 fichier mis à la corbeille. Ferme cette boîte, et Ctrl+Z le rend. 2 fichiers n'ont pas pu partir : « b.txt » : Accès refusé."
    );
    assert!(e.doublons().get_grave());
    // Et se redemande.
    e.oublier();
    e.jeter();
    assert_eq!(e.jetes(), [["b.txt", "d.txt"]]);
    assert_eq!(e.vues(), []);
}

#[test]
fn rien_n_est_promis_si_rien_n_est_parti() {
    let e = sur(&DEUX);
    e.garder(true);
    e.fictif.refuser.set(true);
    e.jeter();
    assert_eq!(e.vues().len(), 7);
    let message = e.message();
    assert!(
        message.starts_with("Rien n'est parti à la corbeille. L'opération n'a pas pu commencer"),
        "{message}"
    );
    assert!(!message.contains("Ctrl+Z") && e.doublons().get_grave());
    assert!(e.doublons().get_pret(), "à reprendre");
}

/// Ni à la corbeille, ni là où il était : la boîte ne le promet pas.
#[test]
fn ce_qui_a_disparu_ne_se_promet_pas() {
    let e = sur(&DEUX);
    e.garder(true);
    e.fictif.retenir.set(true);
    e.prevoir(&["a.txt", r"sous\b.txt"], &[], &[]);
    e.jeter();
    fs::remove_file(e.au("d.txt")).unwrap();
    e.fictif.finir();
    e.tourner();
    assert_eq!(e.vues(), []);
    assert_eq!(
        e.message(),
        "2 fichiers mis à la corbeille. Ferme cette boîte, et Ctrl+Z les rend. 1 fichier n'est plus là, et n'est pas \
         dans la corbeille."
    );
}

#[test]
fn fermer_la_boite_n_arrete_pas_l_operation() {
    let e = sur(&DEUX);
    e.garder(true);
    e.fictif.retenir.set(true);
    e.jeter();
    e.presser(Key::Escape);
    assert!(!e.boite_ouverte());
    // Rien d'autre ne se jette pendant ce temps, même d'une boîte rouverte.
    e.action(Action::TrouverLesDoublons);
    e.garder(true);
    e.jeter();
    assert_eq!(e.jetes().len(), 1);
    e.fictif.retenir.set(false);
    e.fictif.finir();
    e.tourner();
    assert_eq!(e.vues().len(), 7, "la fin ne va pas à une autre boîte");
    e.presser(Key::Escape);
    e.oublier();
    e.ctrl_z();
    assert_eq!(e.demandes().len(), 1, "tout était bien parti");
}

#[test]
fn arreter_arrete_l_operation() {
    let e = sur(&DEUX);
    e.garder(true);
    e.fictif.retenir.set(true);
    e.jeter();
    e.doublons().invoke_arreter();
    e.tourner();
    e.fictif.finir();
    e.tourner();
    assert_eq!((e.vues().len(), e.les_coches().len()), (7, 3));
    assert_eq!(
        e.message(),
        "Rien n'est parti à la corbeille. Arrêté : 3 fichiers sont restés."
    );
}

/// Ce que la vérification a lu, une autre opération a pu le changer depuis.
#[test]
fn une_operation_entre_temps_fait_tout_relire() {
    use crate::liaison::outils::doublons::relectures_pour_un_essai;
    let e = sur(&DEUX);
    e.garder(true);
    let avant = relectures_pour_un_essai();
    e.doublons().invoke_jeter();
    let (fenetre, autre) = (e.numero, e.banc.chemin(SEUL));
    agir_au_chantier(move |c| c.supprimer(fenetre, vec![autre], false));
    e.tourner();
    assert_eq!(relectures_pour_un_essai() - avant, 2);
    // La première est la suppression ordinaire.
    e.fictif.demandes.borrow_mut().remove(0);
    assert_eq!(e.jetes(), [["a.txt", "b.txt", "d.txt"]]);
}

/// Windows ferait de la place en effaçant les plus anciens : l'utilisateur le sait avant.
#[test]
fn une_corbeille_presque_pleine_se_dit_avant() {
    let e = sur(&DEUX);
    let volume = e.volume();
    let corbeille = &e.fictif.fausse_corbeille;
    let racine = {
        let ou = e.banc.chemin("une autre, pleine");
        corbeille.retirer_le_disque(&volume);
        corbeille.poser_un_disque(&volume, &ou).unwrap()
    };
    let ancien = Fiche {
        origine: r"C:\ancien.txt".into(),
        taille: 10,
        supprime_ms: 1_700_000_000_000,
    };
    corbeille
        .jeter(&racine, &ancien, |ou| fs::write(ou, "0123456789"))
        .unwrap();
    // 35 octets à jeter, et 10 déjà là.
    corbeille.regler(&volume, Some(44));
    e.garder(true);
    e.jeter();
    let pleine = "La corbeille est presque pleine : Windows en effacera les plus anciens. Clique encore pour \
                  continuer.";
    assert_eq!((e.message().as_str(), e.demandes().len()), (pleine, 0));
    // Ce qui est coché a changé : c'est une autre demande.
    e.garder(false);
    e.jeter();
    assert_eq!((e.message().as_str(), e.demandes().len()), (pleine, 0));
    e.jeter();
    assert_eq!(e.jetes().len(), 1);

    e.presser(Key::Escape);
    e.oublier();
    corbeille.regler(&volume, Some(45));
    e.action(Action::TrouverLesDoublons);
    e.garder(true);
    e.jeter();
    assert_eq!(e.jetes().len(), 1, "tout juste la place");
}

/// Le disque a pu se réveiller, ou la corbeille se rallumer dans Windows.
#[test]
fn un_refus_de_l_ouverture_se_redemande_au_clic() {
    let e = dans_un_dossier(&DEUX);
    let volume = e.volume();
    let corbeille = &e.fictif.fausse_corbeille;
    corbeille.regler(&volume, None);
    e.action(Action::TrouverLesDoublons);
    e.garder(true);
    let coupee = "La corbeille de ce disque est coupée dans Windows : rien ne s'y jette d'ici.";
    assert_eq!(e.message(), coupee);
    e.jeter();
    assert_eq!((e.message().as_str(), e.demandes().len()), (coupee, 0));
    corbeille.regler(&volume, Some(1000));
    e.jeter();
    assert_eq!(e.jetes().len(), 1);
}

#[test]
fn un_chemin_trop_long_reste_et_le_groupe_aussi() {
    let e = dans_un_dossier(&[("a.txt", GRAND), ("b.txt", GRAND), ("c.txt", GRAND)]);
    let long = (0..3).fold(e.banc.chemin("e"), |ou, _| ou.join("l".repeat(90)));
    fs::create_dir_all(chemin_etendu(&long)).unwrap();
    let long = long.join("long.txt");
    fs::copy(e.au("a.txt"), chemin_etendu(&long)).unwrap();
    e.action(Action::TrouverLesDoublons);
    assert_eq!(e.noms_vus()[0], "4 fichiers de 16 o");
    e.garder(false);
    assert_eq!(e.les_coches(), ["b.txt", "c.txt", "long.txt"]);
    e.jeter();
    assert_eq!(e.jetes(), [["b.txt", "c.txt"]]);
    assert_eq!(e.les_coches(), ["long.txt"]);
    assert_eq!(e.vues().len(), 3);
    assert_eq!(
        e.message(),
        "2 fichiers mis à la corbeille. Ferme cette boîte, et Ctrl+Z les rend. 1 fichier est resté : son chemin est \
         trop long pour la corbeille."
    );
    // Seul, rien ne part.
    e.oublier();
    e.jeter();
    assert!(e.demandes().is_empty());
    assert_eq!(
        e.message(),
        "Rien n'est parti à la corbeille. 1 fichier est resté : son chemin est trop long pour la corbeille."
    );
    fs::remove_dir_all(chemin_etendu(&e.au(&"l".repeat(90)))).unwrap();
}

#[test]
fn les_noms_d_un_fichier_se_comptent() {
    let e = dans_un_dossier(&[("a.txt", GRAND), ("b.txt", GRAND)]);
    fs::hard_link(e.au("a.txt"), e.au("a bis.txt")).unwrap();
    e.action(Action::TrouverLesDoublons);
    assert_eq!(e.noms_vus()[0], "2 fichiers (3 noms) de 16 o");
    e.garder(true);
    assert_eq!(
        e.doublons().get_bouton(),
        "Mettre 1 fichier (2 noms) à la corbeille (16 o)"
    );
    e.jeter();
    assert_eq!(
        e.message(),
        "1 fichier (2 noms) mis à la corbeille. Ferme cette boîte, et Ctrl+Z le rend."
    );
}

/// Une autre opération passe devant : Ctrl+Z déferait l'autre.
#[test]
fn la_promesse_s_efface_quand_une_autre_operation_suit() {
    let e = sur(&DEUX);
    e.garder(true);
    e.jeter();
    assert!(e.message().contains("Ctrl+Z"));
    let (fenetre, autre) = (e.numero, e.banc.chemin(SEUL));
    agir_au_chantier(move |c| c.supprimer(fenetre, vec![autre], false));
    e.tourner();
    assert_eq!(e.message(), "3 fichiers mis à la corbeille.");
}

#[test]
fn un_seul_de_ses_noms_parti_se_dit_et_se_reprend() {
    let e = dans_un_dossier(&[("a.txt", GRAND), ("b.txt", GRAND)]);
    fs::hard_link(e.au("a.txt"), e.au("a bis.txt")).unwrap();
    e.action(Action::TrouverLesDoublons);
    e.garder(true);
    e.prevoir(
        &["a.txt"],
        &["a bis.txt"],
        &["« a bis.txt » : Accès refusé."],
    );
    e.jeter();
    assert_eq!(
        e.message(),
        "1 fichier n'est à la corbeille que sous une partie de ses noms. Ferme cette boîte, et Ctrl+Z le rend. \
         « a bis.txt » : Accès refusé."
    );
    assert!(e.doublons().get_grave());
}

/// Un défaut de Récif pendant le compte : la boîte le dit, et une autre vérification reste possible.
#[test]
fn une_panique_du_compte_ne_fige_rien() {
    let e = sur(&DEUX);
    e.garder(true);
    paniquer_au_compte_pour_un_essai();
    e.jeter();
    assert!(e.message().contains("n'a pas pu compter"));
    assert!(e.doublons().get_grave() && !e.doublons().get_fige());
    e.oublier();
    e.jeter();
    assert_eq!(e.jetes().len(), 1);
}
