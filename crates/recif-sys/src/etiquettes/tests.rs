//! Ce que Windows fait vraiment aux numéros et aux dates, sur de vrais fichiers temporaires.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::PathBuf;

use recif_core::etiquettes::{COPIE_GARDE_L_ETIQUETTE, Couleur, Etiquettes};
use recif_core::noms_suivis::Deplacements;
use tempfile::TempDir;
use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MoveFileExW, REPLACE_FILE_FLAGS, ReplaceFileW,
};
use windows::core::PCWSTR;

use super::*;
use crate::liste::vers_wide;

const MAINTENANT: i64 = 1_798_000_000_000;

struct Banc {
    tmp: TempDir,
    etiquettes: Etiquettes,
}

impl Banc {
    fn nouveau() -> Self {
        Self {
            tmp: tempfile::tempdir().unwrap(),
            etiquettes: Etiquettes::default(),
        }
    }

    fn chemin(&self, nom: &str) -> PathBuf {
        self.tmp.path().join(nom)
    }

    /// Chaque fichier naît à une date à lui, loin de celle des autres.
    fn ecrire(&self, nom: &str) {
        use std::os::windows::fs::FileTimesExt;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{Duration, SystemTime};
        static RANG: AtomicU64 = AtomicU64::new(1);
        let age = Duration::from_secs(1000 * RANG.fetch_add(1, Ordering::Relaxed));
        let fichier = File::create(self.chemin(nom)).unwrap();
        let dates = fs::FileTimes::new().set_created(SystemTime::now() - age);
        fichier.set_times(dates).unwrap();
    }

    fn poser(&mut self, nom: &str, couleur: Couleur) {
        let cible = cible_de(&self.chemin(nom)).unwrap();
        assert!(cible.identite.is_some(), "un disque aux numéros sûrs");
        let retrait = self.etiquettes.poser(&[cible], Some(couleur), MAINTENANT);
        assert_eq!(retrait.combien(), 1);
    }

    fn renommer(&self, ancien: &str, nouveau: &str) {
        fs::rename(self.chemin(ancien), self.chemin(nouveau)).unwrap();
    }

    fn suivre(&mut self, paires: &[(&str, &str)]) {
        let paires = paires.iter();
        let paires: Vec<_> = (paires.map(|(a, b)| (self.chemin(a), self.chemin(b)))).collect();
        self.etiquettes
            .suivre(&Deplacements::de(paires), MAINTENANT);
    }

    /// Les couleurs de `sous`, le dossier lui-même s'il est vide.
    fn couleurs(&mut self, sous: &str) -> HashMap<OsString, Couleur> {
        let dossier = self.chemin(sous);
        let volume = volume_du_dossier(&dossier).unwrap();
        assert!(volume.is_some());
        let vus = numeros_du_dossier(&dossier).unwrap();
        let a_chercher = self.etiquettes.a_chercher(&dossier).unwrap();
        let sorts = a_chercher.douteux(volume, &vus).into_iter();
        let sorts = sorts.filter_map(|n| Some((n, sort_du_numero(&dossier, n)?)));
        let sorts = sorts.collect();
        let lu = (self.etiquettes).rapprocher(volume, &dossier, &vus, &sorts, MAINTENANT);
        lu.couleurs
    }
}

fn seul(nom: &str, couleur: Couleur) -> HashMap<OsString, Couleur> {
    HashMap::from([(nom.into(), couleur)])
}

#[test]
fn un_dossier_dit_tout_ce_qu_il_contient_d_une_passe() {
    let b = Banc::nouveau();
    assert_eq!(numeros_du_dossier(b.tmp.path()).unwrap(), []);
    // Plus que n'en tient un tampon, de noms longs, accentués ou d'une lettre.
    let long = "é".repeat(200);
    let noms: Vec<String> = (0..400).map(|i| format!("{long}{i}")).collect();
    for nom in noms.iter().map(String::as_str).chain(["x"]) {
        File::create(b.chemin(nom)).unwrap();
    }
    fs::create_dir(b.chemin("sous")).unwrap();
    let vus = numeros_du_dossier(b.tmp.path()).unwrap();
    assert_eq!(vus.len(), 402);
    let volume = volume_du_dossier(b.tmp.path()).unwrap().unwrap();
    for vu in &vus {
        let cible = cible_de(&b.tmp.path().join(&vu.nom)).unwrap();
        assert_eq!(cible.identite, vu.numero.map(|numero| (volume, numero)));
        assert_eq!(cible.creation, vu.creation);
    }
    let absent = b.chemin("absent");
    assert!(numeros_du_dossier(&absent).is_err() && cible_de(&absent).is_err());
}

/// Un élément qui ne se laisse pas ouvrir a le même numéro et la même date, dans la liste de son dossier.
#[test]
fn un_element_ferme_se_lit_dans_son_dossier() {
    let b = Banc::nouveau();
    b.ecrire("x");
    b.ecrire("autre");
    let attendue = cible_de(&b.chemin("X")).unwrap();
    assert!(attendue.identite.is_some());
    assert_eq!(cible_dans_son_dossier(&b.chemin("X")).unwrap(), attendue);
    // Un absent ne fait pas lire tout le dossier, peut-être très grand.
    assert_eq!(LISTES.take(), 1);
    assert!(cible_de(&b.chemin("absent")).is_err());
    assert_eq!(LISTES.take(), 0);
}

#[test]
fn suit_un_renommage_fait_ailleurs() {
    let mut b = Banc::nouveau();
    b.ecrire("x");
    b.ecrire("autre");
    b.poser("x", Couleur::Rouge);
    b.renommer("x", "y");
    assert_eq!(b.couleurs(""), seul("y", Couleur::Rouge));
    fs::create_dir(b.chemin("sous")).unwrap();
    b.renommer("y", r"sous\z");
    assert_eq!(b.couleurs("sous"), seul("z", Couleur::Rouge));
    assert_eq!(b.couleurs(""), HashMap::new());
}

#[test]
fn suit_un_enregistrement_par_replacefile() {
    let mut b = Banc::nouveau();
    b.ecrire("x");
    b.ecrire("tmp");
    b.poser("x", Couleur::Vert);
    let ancien = cible_de(&b.chemin("x")).unwrap();
    let wide = |nom| vers_wide(b.chemin(nom).as_os_str());
    let (x, tmp) = (wide("x"), wide("tmp"));
    // SAFETY: deux chaînes terminées par 0, vivantes pendant l'appel.
    unsafe {
        let (x, tmp) = (PCWSTR(x.as_ptr()), PCWSTR(tmp.as_ptr()));
        ReplaceFileW(x, tmp, PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None).unwrap();
    }
    let nouveau = cible_de(&b.chemin("x")).unwrap();
    assert_ne!(nouveau.identite, ancien.identite);
    assert_eq!(nouveau.creation, ancien.creation);
    assert_eq!(b.couleurs(""), seul("x", Couleur::Vert));
    // Elle le connaît maintenant par son numéro.
    b.renommer("x", "y");
    assert_eq!(b.couleurs(""), seul("y", Couleur::Vert));
}

/// Ce qui fixe R1719 : écarter l'ancien, puis donner son nom au nouveau. Windows donne alors au nouveau la date de
/// l'ancien.
#[test]
fn suit_ecrire_puis_renommer() {
    let mut b = Banc::nouveau();
    b.ecrire("x");
    b.ecrire("tmp");
    b.poser("x", Couleur::Bleu);
    let ancien = cible_de(&b.chemin("x")).unwrap();
    fs::remove_file(b.chemin("x")).unwrap();
    b.renommer("tmp", "x");
    let nouveau = cible_de(&b.chemin("x")).unwrap();
    assert_ne!(nouveau.identite, ancien.identite);
    assert_eq!(nouveau.creation, ancien.creation);
    assert_eq!(b.couleurs(""), seul("x", Couleur::Bleu));
}

/// L'ancien n'existe plus : le nouveau, qui garde sa propre date, prend sa couleur (R1893).
#[test]
fn suit_un_renommage_qui_remplace() {
    let par_windows = |tmp: &Path, x: &Path| {
        let (tmp, x) = (vers_wide(tmp.as_os_str()), vers_wide(x.as_os_str()));
        let (tmp, x) = (PCWSTR(tmp.as_ptr()), PCWSTR(x.as_ptr()));
        // SAFETY: deux chaînes terminées par 0, vivantes pendant l'appel.
        unsafe { MoveFileExW(tmp, x, MOVEFILE_REPLACE_EXISTING) }.unwrap();
    };
    let par_rust = |tmp: &Path, x: &Path| fs::rename(tmp, x).unwrap();
    for remplacer in [&par_windows as &dyn Fn(&Path, &Path), &par_rust] {
        let mut b = Banc::nouveau();
        b.ecrire("x");
        b.ecrire("tmp");
        b.poser("x", Couleur::Bleu);
        let [ancien, tmp] = ["x", "tmp"].map(|nom| cible_de(&b.chemin(nom)).unwrap());
        remplacer(&b.chemin("tmp"), &b.chemin("x"));
        let nouveau = cible_de(&b.chemin("x")).unwrap();
        assert_eq!(nouveau.identite, tmp.identite);
        assert_ne!(nouveau.creation, ancien.creation);
        assert_eq!(b.couleurs(""), seul("x", Couleur::Bleu));
        b.renommer("x", "y");
        assert_eq!(b.couleurs(""), seul("y", Couleur::Bleu));
    }
}

/// Supprimé mais tenu, un fichier s'ouvre encore par son numéro : on ne sait pas, puis on sait.
#[test]
fn un_ancien_encore_tenu_ne_donne_sa_couleur_qu_une_fois_lache() {
    let mut b = Banc::nouveau();
    b.ecrire("x");
    b.ecrire("tmp");
    b.poser("x", Couleur::Vert);
    let ancien = cible_de(&b.chemin("x")).unwrap().identite.unwrap();
    let tenu = File::open(b.chemin("x")).unwrap();
    b.renommer("tmp", "x");
    assert_eq!(sort_du_numero(b.tmp.path(), ancien), None);
    for _ in 0..2 {
        assert_eq!(b.couleurs(""), HashMap::new());
    }
    drop(tenu);
    assert_eq!(b.couleurs(""), seul("x", Couleur::Vert));
}

/// Le neuf a pourtant la date de l'ancien, que Windows donne au nom repris aussitôt.
#[test]
fn un_neuf_ne_prend_pas_la_couleur_d_un_deplace() {
    let mut b = Banc::nouveau();
    b.ecrire("x");
    b.poser("x", Couleur::Orange);
    let ancien = cible_de(&b.chemin("x")).unwrap();
    fs::create_dir(b.chemin("sous")).unwrap();
    b.renommer("x", r"sous\x");
    File::create(b.chemin("x")).unwrap();
    let neuf = cible_de(&b.chemin("x")).unwrap();
    assert_eq!(neuf.creation, ancien.creation);
    assert_eq!(b.couleurs(""), HashMap::new());
    assert_eq!(b.couleurs("sous"), seul("x", Couleur::Orange));
    // Effacé pour de bon ensuite, non plus.
    b.renommer(r"sous\x", "ailleurs");
    fs::remove_file(b.chemin("ailleurs")).unwrap();
    assert_eq!(b.couleurs(""), HashMap::new());
}

#[test]
fn le_sort_d_un_numero_se_demande_au_disque() {
    let b = Banc::nouveau();
    let sort = |identite| sort_du_numero(b.tmp.path(), identite);
    b.ecrire("x");
    fs::create_dir(b.chemin("sous")).unwrap();
    for nom in ["x", "sous"] {
        let identite = cible_de(&b.chemin(nom)).unwrap().identite.unwrap();
        assert_eq!(sort(identite), Some(Sort::Vivant), "{nom}");
        // Tenu par un programme qui ne partage rien, il vit.
        if nom == "x" {
            let mut options = OpenOptions::new();
            let _tenu = options
                .read(true)
                .share_mode(0)
                .open(b.chemin(nom))
                .unwrap();
            assert_eq!(sort(identite), Some(Sort::Vivant));
        }
        let (volume, numero) = identite;
        assert_eq!(sort((volume ^ 1, numero)), None, "un autre disque");
        match nom {
            "x" => fs::remove_file(b.chemin(nom)).unwrap(),
            _ => fs::remove_dir(b.chemin(nom)).unwrap(),
        }
        assert_eq!(sort(identite), Some(Sort::Mort), "{nom}");
    }
}

/// Un autre programme échange deux noms : les dates restent aux noms et disent le contraire des numéros, qui l'emportent.
#[test]
fn echange_fait_ailleurs_chaque_couleur_suit_son_fichier() {
    let mut b = Banc::nouveau();
    b.ecrire("a");
    b.ecrire("b");
    b.poser("a", Couleur::Rouge);
    let creation = |b: &Banc, nom| cible_de(&b.chemin(nom)).unwrap().creation;
    let echanger = |b: &Banc| {
        let date_de_a = creation(b, "a");
        b.renommer("a", "~1");
        b.renommer("b", "a");
        b.renommer("~1", "b");
        assert_eq!(creation(b, "a"), date_de_a, "la date est restée au nom");
    };
    echanger(&b);
    assert_eq!(b.couleurs(""), seul("b", Couleur::Rouge));
    // Les deux en ont une.
    b.poser("a", Couleur::Bleu);
    echanger(&b);
    let attendu = [("a", Couleur::Rouge), ("b", Couleur::Bleu)];
    let attendu = attendu.map(|(nom, couleur)| (nom.into(), couleur));
    assert_eq!(b.couleurs(""), HashMap::from(attendu));
}

/// Le lot échange deux noms par des provisoires, et la liste se relit au milieu, ou non.
#[test]
fn suit_deux_noms_echanges() {
    for lue_au_milieu in [false, true] {
        let mut b = Banc::nouveau();
        for (nom, couleur) in [("a", Couleur::Rouge), ("b", Couleur::Bleu)] {
            b.ecrire(nom);
            b.poser(nom, couleur);
        }
        let creation = |b: &Banc, nom| cible_de(&b.chemin(nom)).unwrap().creation;
        let date_de_a = creation(&b, "a");
        b.renommer("a", "~1");
        b.renommer("b", "~2");
        if lue_au_milieu {
            b.couleurs("");
        }
        b.renommer("~1", "b");
        b.renommer("~2", "a");
        assert_eq!(creation(&b, "a"), date_de_a, "la date est restée au nom");
        b.suivre(&[("a", "b"), ("b", "a")]);
        let attendu = [("a", Couleur::Bleu), ("b", Couleur::Rouge)];
        let attendu = attendu.map(|(nom, couleur)| (nom.into(), couleur));
        assert_eq!(b.couleurs(""), HashMap::from(attendu), "{lue_au_milieu}");
    }
}

#[test]
fn une_copie_n_a_pas_l_etiquette() {
    let mut b = Banc::nouveau();
    b.ecrire("x");
    b.poser("x", Couleur::Jaune);
    fs::copy(b.chemin("x"), b.chemin("x - Copie")).unwrap();
    let couleurs = b.couleurs("");
    let copie = couleurs.contains_key(OsStr::new("x - Copie"));
    assert_eq!(copie, COPIE_GARDE_L_ETIQUETTE);
    assert_eq!(couleurs[OsStr::new("x")], Couleur::Jaune);
}

/// L'étiquette de « a. » n'est pas celle de « a ».
#[test]
fn un_nom_que_windows_change_a_son_etiquette_a_lui() {
    let banc = Banc::nouveau();
    banc.ecrire("a");
    let change = banc.chemin("a.");
    let absent = cible_de(&change).map(drop).unwrap_err();
    assert_eq!(absent.kind(), io::ErrorKind::NotFound);
    fs::write(chemin_etendu(&change), "").unwrap();
    let cible = cible_de(&change).unwrap();
    assert!(cible.identite.is_some());
    assert_ne!(
        cible.identite,
        cible_de(&banc.chemin("a")).unwrap().identite
    );
}
