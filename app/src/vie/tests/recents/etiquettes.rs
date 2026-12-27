//! Les étiquettes de couleur dans l'historique, dont rien ne surveille les éléments.

use recif_core::disposition::Cote;
use recif_core::etiquettes::{Cible, Couleur};
use recif_ui::EtiquettesDuMenu;

use super::gestes::{Trois, noter};
use super::*;
use crate::etiquettes;
use crate::liaison::essais::lignes_de;

/// Les étiquettes ne vivent qu'en mémoire.
struct SansTrace;

impl Drop for SansTrace {
    fn drop(&mut self) {
        etiquettes::lacher();
    }
}

fn bandes(e: &Trois) -> Vec<(String, i32)> {
    let lignes = lignes_de(e.numero, Cote::Premier).into_iter();
    let etiquetees = lignes.filter(|l| l.etiquette != 0);
    etiquetees.map(|l| (l.nom.into(), l.etiquette)).collect()
}

fn etiqueter(e: &Trois, couleur: Couleur) {
    let menu = e.ui.global::<EtiquettesDuMenu>();
    menu.invoke_choisir(couleur.numero());
    e.tourner();
}

/// D'un partage, rien ne se demande : sa dernière couleur connue se montre.
#[test]
fn un_element_non_verifie_garde_sa_couleur() {
    let _sans_trace = SansTrace;
    let e = Trois::nouveaux();
    let loin = PathBuf::from(r"\\serveur\partage\loin.txt");
    noter(&loin);
    let cible = Cible {
        chemin: loin,
        identite: None,
        creation: 1,
    };
    etiquettes::poser(&[cible], Some(Couleur::Violet)).unwrap();
    e.aux_recents();
    e.choisir(&[&e.un]);
    etiqueter(&e, Couleur::Vert);
    let mut montrees = bandes(&e);
    montrees.sort();
    let attendues = [("loin.txt", Couleur::Violet), ("un.txt", Couleur::Vert)];
    assert_eq!(
        montrees,
        attendues.map(|(nom, c)| (nom.to_owned(), c.numero()))
    );
}

/// Le nouveau fichier reprend la couleur même que l'on pose : rien ne change pour lui, mais les listes ne le savaient
/// pas. Dans un dossier, sa surveillance pourrait le dire avant le geste ; ici, rien ne le dit.
#[test]
fn poser_la_couleur_de_l_ancien_se_montre() {
    thread_local!(static DITS: Cell<usize> = const { Cell::new(0) });
    let _sans_trace = SansTrace;
    let e = Trois::nouveaux();
    e.choisir(&[&e.un]);
    etiqueter(&e, Couleur::Rouge);
    fs::rename(&e.deux, &e.un).unwrap();
    etiquettes::prevenir_par(|| DITS.set(DITS.get() + 1));
    etiqueter(&e, Couleur::Rouge);
    assert_eq!(DITS.take(), 1);
    etiqueter(&e, Couleur::Rouge);
    assert_eq!(DITS.take(), 0);
    assert_eq!(bandes(&e), [("un.txt".to_owned(), Couleur::Rouge.numero())]);
}
