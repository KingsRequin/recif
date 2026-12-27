//! Les essais de ce qu'un panneau dit à celui d'en face, sur de vrais dossiers temporaires.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use recif_core::chemin::memes_composants;
use recif_core::tri::Colonne;
use recif_sys::essais::jonction;
use recif_sys::liste::vraie_casse;

use super::*;
use crate::chemins_reels::avec_les_reels;
use crate::ouvriers::Lecture;

/// Un panneau et ce que ses ouvriers rapportent.
struct Lu {
    p: Panneau,
    reception: Receiver<Lecture>,
}

impl Lu {
    fn sur(chemin: &Path) -> Self {
        let (envoi, reception) = mpsc::channel();
        let retour = Arc::new(move |lecture| {
            let _ = envoi.send(lecture);
        });
        let mut lu = Self {
            p: Panneau::new(retour),
            reception,
        };
        lu.p.aller(chemin);
        lu.finir();
        lu
    }

    fn finir(&mut self) {
        while self.p.lit_encore() {
            let lecture = self.reception.recv_timeout(Duration::from_secs(30));
            self.p.recevoir(lecture.expect("réponse d'un ouvrier"));
        }
    }
}

fn dossier(sous: &[&str], fichiers: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let racine = vraie_casse(tmp.path()).unwrap();
    for d in sous {
        fs::create_dir_all(racine.join(d)).unwrap();
    }
    for f in fichiers {
        fs::write(racine.join(f), b"x").unwrap();
    }
    (tmp, racine)
}

fn noms(p: &Panneau) -> Option<Vec<OsString>> {
    let entrees = p.dossier_entier()?;
    Some(entrees.into_iter().map(|e| e.nom).collect())
}

#[test]
fn le_dossier_entier_ignore_la_recherche() {
    let (_tmp, racine) = dossier(&[], &["a.txt", "b.txt"]);
    let mut lu = Lu::sur(&racine);
    let version = lu.p.version_du_dossier();
    lu.p.filtrer("a");
    assert_eq!(lu.p.contenu().entrees().len(), 1);
    assert_eq!(noms(&lu.p).unwrap(), ["a.txt", "b.txt"]);
    lu.p.trier_par(Colonne::Nom);
    lu.p.fermer_recherche();
    // Ni la recherche ni le tri n'en font une autre version ; une relecture, si.
    assert_eq!(lu.p.version_du_dossier(), version);
    lu.p.actualiser();
    assert!(noms(&lu.p).is_none(), "pas pendant la lecture");
    assert!(lu.p.peut_recevoir(), "une relecture n'empêche pas l'envoi");
    lu.finir();
    assert_ne!(lu.p.version_du_dossier(), version);
}

#[test]
fn un_dossier_illisible_n_a_pas_d_entrees_a_comparer() {
    let (_tmp, racine) = dossier(&[], &[]);
    let lu = Lu::sur(&racine.join("absent"));
    assert!(lu.p.erreur.is_some());
    assert!(noms(&lu.p).is_none() && !lu.p.peut_recevoir());
}

#[test]
fn le_meme_dossier_ecrit_autrement() {
    let (_tmp, racine) = dossier(&["a", "b"], &[]);
    jonction(&racine.join("lien"), &racine.join("a"));
    let a = Lu::sur(&racine.join("a"));
    let texte = racine.join("a").to_string_lossy().into_owned();
    for autre in [
        texte.to_uppercase(),
        format!(r"\\?\{texte}"),
        racine.join("lien").to_string_lossy().into_owned(),
    ] {
        let autre = Lu::sur(Path::new(&autre));
        assert!(autre.p.erreur.is_none(), "{:?}", autre.p.emplacement());
        assert!(
            a.p.meme_dossier_que(&autre.p),
            "{:?}",
            autre.p.emplacement()
        );
    }
    assert!(!a.p.meme_dossier_que(&Lu::sur(&racine.join("b")).p));
    // Montré sous un autre nom, son chemin réel est retenu pour les opérations.
    let deux_noms = avec_les_reels(&[racine.join(r"lien\x.txt")]);
    assert_eq!(deux_noms.len(), 2, "{deux_noms:?}");
    assert!(memes_composants(&deux_noms[1], &racine.join(r"a\x.txt")));
    assert_eq!(avec_les_reels(&[racine.join(r"b\x.txt")]).len(), 1);
}

#[test]
fn le_meme_dossier_le_reste_pendant_sa_relecture() {
    let (_tmp, racine) = dossier(&["vrai", "autre"], &[]);
    let lien = racine.join("lien");
    jonction(&lien, &racine.join("vrai"));
    let ici = Lu::sur(&racine.join("vrai"));
    let mut la_bas = Lu::sur(&lien);
    assert!(ici.p.meme_dossier_que(&la_bas.p));
    // F5 réarme la surveillance : ce qu'elle avait dit vaut jusqu'à ce que la neuve réponde.
    la_bas.p.actualiser();
    assert!(ici.p.meme_dossier_que(&la_bas.p), "oublié par la relecture");
    la_bas.finir();
    assert!(ici.p.meme_dossier_que(&la_bas.p));
    // Un autre dossier, lui, n'en garde rien.
    la_bas.p.aller(&racine.join("autre"));
    assert!(
        !ici.p.meme_dossier_que(&la_bas.p),
        "gardé d'un dossier à l'autre"
    );
}

#[test]
fn un_dossier_n_entre_pas_dans_lui_meme_meme_par_une_jonction() {
    let (_tmp, racine) = dossier(&["a", r"a\sous", "b"], &[]);
    jonction(&racine.join("lien"), &racine.join("a"));
    let depuis = Lu::sur(&racine);
    let refus = |vers: &str, nom: &str| {
        let vers = Lu::sur(&racine.join(vers));
        let noms = [OsString::from(nom)];
        depuis
            .p
            .refus_vers(&noms, &vers.p, EffetsDepot::DEPLACEMENT)
    };
    assert_eq!(refus(r"a\sous", "a"), Some(Refus::DansLuiMeme));
    assert_eq!(refus(r"lien\sous", "a"), Some(Refus::DansLuiMeme));
    assert_eq!(refus("b", "a"), None);
}
