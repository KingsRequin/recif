//! « Ajouter à la soundboard » (R2829, R2830), d'un dossier et des Récents : ce qui part vers son appli, et quand la ligne se
//! montre.

use super::gestes::noter;
use super::*;
use crate::actions::{CibleMenu, lignes_du_menu};
use crate::choix;
use crate::exterieur::Programme;
use crate::liaison::essais::contexte;

const SON: &str = r"a\-l'été & 100 % à Nîmes.MP3";
const AUTRE: &str = r"a\b.wav";
const TEXTE: &str = r"a\c.txt";

/// Le dossier `a`, avec ces trois fichiers ; l'appli de soundboard est installée, ou non.
fn essai(soundboard: bool) -> Essai {
    let e = Essai::avec(|racine| {
        for nom in [SON, AUTRE, TEXTE] {
            fs::write(racine.join(nom), nom).unwrap();
        }
        noter(&racine.join(SON));
    });
    e.soundboard(soundboard);
    e
}

impl Essai {
    /// L'appli de soundboard s'installe, ou s'en va, et Récif regarde de nouveau ce qu'il y a sur ce PC.
    fn soundboard(&self, installe: bool) {
        self.fictif.reglages.soundboard.set(installe);
        choix::relire();
        self.tourner();
    }

    fn propose_la_soundboard(&self) -> bool {
        let lignes = lignes_du_menu(CibleMenu::Lignes, &contexte(self.numero));
        let mut lignes = lignes.iter().flatten();
        lignes.any(|ligne| ligne.action == Action::AjouterALaSoundboard)
    }

    /// Demande l'ajout de ce qui est choisi ; ce qui s'est lancé.
    fn ajouter(&self) -> Vec<Programme> {
        self.action(Action::AjouterALaSoundboard);
        self.fictif.lances.take()
    }
}

#[test]
fn un_son_part_vers_la_soundboard_d_un_dossier_et_des_recents() {
    let e = essai(true);
    let son = e.chemin(SON);
    for ou in ["a", "récents"] {
        match ou {
            "a" => e.aller(&e.chemin("a")),
            _ => e.aller(Path::new(ou)),
        }
        e.choisir(&[&son]);
        assert!(e.propose_la_soundboard(), "{ou}");
        assert_eq!(e.ajouter(), [Programme::Soundboard(son.clone())], "{ou}");
        // Elle ouvre elle-même sa découpe : Récif ne dit rien.
        assert_eq!(e.avis(), "");
    }
    // Donné à la soundboard, un son n'est pas ouvert : il n'entre pas dans les Récents.
    e.aller(&e.chemin("a"));
    let autre = e.chemin(AUTRE);
    e.choisir(&[&autre]);
    assert_eq!(e.ajouter(), [Programme::Soundboard(autre.clone())]);
    assert!(!retenus().contains(&autre));
}

#[test]
fn ni_deux_sons_ni_un_autre_fichier() {
    let e = essai(true);
    let [son, autre, texte] = [SON, AUTRE, TEXTE].map(|nom| e.chemin(nom));
    for choisis in [&[&son, &autre][..], &[&texte], &[]] {
        e.aller(&e.chemin("b"));
        e.aller(&e.chemin("a"));
        let choisis = choisis.iter().map(|c| c.as_path()).collect::<Vec<_>>();
        e.choisir(&choisis);
        assert!(!e.propose_la_soundboard(), "{choisis:?}");
        assert_eq!(e.ajouter(), []);
    }
}

#[test]
fn sans_soundboard_pas_de_ligne() {
    let e = essai(false);
    e.choisir(&[&e.chemin(SON)]);
    assert!(!e.propose_la_soundboard());
    assert_eq!(e.ajouter(), []);
    e.soundboard(true);
    assert!(e.propose_la_soundboard());
    e.soundboard(false);
    assert!(!e.propose_la_soundboard());
}

#[test]
fn un_lancement_refuse_se_dit() {
    let e = essai(true);
    e.choisir(&[&e.chemin(SON)]);
    e.fictif.lancements_en_panne.set(true);
    e.ajouter();
    let avis = e.avis();
    assert!(
        avis.starts_with("Le son n'est pas parti vers la soundboard ("),
        "{avis}"
    );
}
