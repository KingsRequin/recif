//! « Ouvrir les dossiers de Windows dans Récif », dernière ligne de la page de réglages, rubrique « Windows ».

use super::reglages::DOSSIERS;
use recif_lien::pose::Etat;
use recif_ui::{LigneDeReglage, ReglagesUi};

use super::*;
use crate::lien;

impl Essai {
    fn avec_le_lien(etat: Option<Etat>) -> Self {
        let e = Self::neuf();
        e.fictif.lien.set(etat);
        e
    }

    fn des_dossiers(&self) -> LigneDeReglage {
        self.reglage(DOSSIERS)
    }

    fn changer_les_dossiers(&self) {
        self.choisir_le_reglage(DOSSIERS);
    }

    /// Ce qui n'a pas marché, dit dans la page.
    fn dit(&self) -> String {
        self.ui.global::<ReglagesUi>().get_message().into()
    }
}

#[test]
fn l_interrupteur_se_relit_et_se_bascule() {
    let e = Essai::avec_le_lien(Some(Etat::Eteint));
    e.ouvrir_les_reglages();
    assert!(!e.des_dossiers().allume);
    e.changer_les_dossiers();
    assert_eq!(e.fictif.lien.get(), Some(Etat::Allume));
    assert!(e.des_dossiers().allume, "la page reste ouverte, et le dit");
    assert_eq!(e.avis(), "");
    e.changer_les_dossiers();
    assert_eq!(e.fictif.lien.get(), Some(Etat::Eteint));
    assert!(!e.des_dossiers().allume);
    // Changé par un script : relu à l'ouverture.
    e.presser(Key::Escape);
    e.fictif.lien.set(Some(Etat::Allume));
    e.ouvrir_les_reglages();
    assert!(e.des_dossiers().allume);
}

#[test]
fn un_echec_se_dit_et_l_etat_reste() {
    let e = Essai::avec_le_lien(None);
    e.fictif.lien_en_panne.set(true);
    // Une phrase simple ; ce qu'a dit Windows est au journal.
    for (etat, debut) in [
        (Etat::Eteint, "L'Explorateur n'a pas pu être remplacé"),
        (
            Etat::Allume,
            "L'Explorateur n'a pas pu reprendre les dossiers",
        ),
    ] {
        e.fictif.lien.set(Some(etat));
        e.ouvrir_les_reglages();
        assert_eq!(e.dit(), "", "lire ne dit rien");
        e.changer_les_dossiers();
        assert_eq!(e.dit(), debut);
        assert_eq!(e.fictif.lien.get(), Some(etat));
        assert_eq!(e.des_dossiers().allume, etat == Etat::Allume);
        e.presser(Key::Escape);
    }
}

/// La porte part entre l'ouverture de la page et le clic.
#[test]
fn sans_porte_il_dit_de_reinstaller() {
    let e = Essai::avec_le_lien(Some(Etat::Eteint));
    e.ouvrir_les_reglages();
    e.fictif.lien_en_panne.set(true);
    e.fictif.lien_sans_porte.set(true);
    e.changer_les_dossiers();
    let attendu = "L'Explorateur n'a pas été remplacé : il faut réinstaller Récif";
    assert_eq!(e.dit(), attendu);
    assert!(e.des_dossiers().fige);
}

#[test]
fn au_demarrage_la_porte_partie_eteint_l_interrupteur() {
    let e = Essai::avec_le_lien(None);
    let verifie = |avant| {
        e.fictif.lien.set(Some(avant));
        lien::verifier();
        e.tourner();
        e.fictif.lien.get()
    };
    for etat in [Etat::Eteint, Etat::Allume, Etat::EnPartie] {
        assert_eq!(verifie(etat), Some(etat));
        assert_eq!(e.avis(), "");
    }
    assert_eq!(verifie(Etat::SansPorte), Some(Etat::Eteint));
    let attendu = "Le lien avec Windows a disparu : l'Explorateur a repris les dossiers";
    assert_eq!(e.avis(), attendu);
    // Les clés ne se rendent pas : il le dit aussi, à la suite de ce qui se montre déjà.
    e.fictif.lien_en_panne.set(true);
    assert_eq!(verifie(Etat::SansPorte), Some(Etat::SansPorte));
    let suite = format!("{attendu}. Les autres applis ne peuvent plus ouvrir de dossier");
    assert!(e.avis().starts_with(&suite), "{}", e.avis());
}

#[test]
fn un_registre_qui_ne_se_lit_pas_se_dit_au_clic() {
    let e = Essai::avec_le_lien(Some(Etat::Allume));
    e.fictif.lien_illisible.set(true);
    e.ouvrir_les_reglages();
    assert_eq!(e.dit(), "", "lire ne dit rien");
    e.changer_les_dossiers();
    assert_eq!(e.dit(), "Windows ne dit pas qui ouvre les dossiers");
    assert_eq!(e.fictif.lien.get(), Some(Etat::Allume), "rien ne change");
    // Il se lit de nouveau : un clic montre l'état, le suivant le change.
    e.fictif.lien_illisible.set(false);
    e.changer_les_dossiers();
    assert!(e.des_dossiers().allume);
    e.changer_les_dossiers();
    assert_eq!(e.fictif.lien.get(), Some(Etat::Eteint));
}

#[test]
fn un_clic_pendant_un_geste_ne_fait_rien() {
    let e = Essai::avec_le_lien(Some(Etat::Eteint));
    e.ouvrir_les_reglages();
    e.fictif.lien_retenu.set(true);
    e.changer_les_dossiers();
    e.changer_les_dossiers();
    e.presser(Key::Escape);
    e.ouvrir_les_reglages();
    let demandes = e.fictif.demandes_au_lien.borrow().len();
    assert_eq!(demandes, 1, "ni second clic, ni relecture");
    assert!(!e.des_dossiers().allume, "pas encore");
    e.fictif.lacher_le_lien();
    e.tourner();
    assert!(e.des_dossiers().allume);
}

#[test]
fn la_page_fermee_avant_la_reponse_ne_se_rouvre_pas() {
    let e = Essai::avec_le_lien(Some(Etat::Eteint));
    e.ouvrir_les_reglages();
    e.fictif.lien_retenu.set(true);
    e.changer_les_dossiers();
    e.presser(Key::Escape);
    e.fictif.lacher_le_lien();
    e.tourner();
    assert_eq!(e.fictif.lien.get(), Some(Etat::Allume));
    assert!(!e.boite_ouverte());
    e.ouvrir_les_reglages();
    assert!(e.des_dossiers().allume);
}

/// Une demande est partie après elle : sa réponse, arrivée en retard, dirait un état passé.
#[test]
fn une_reponse_perimee_ne_compte_pas() {
    let e = Essai::avec_le_lien(Some(Etat::Eteint));
    e.fictif.lien_retenu.set(true);
    lien::verifier();
    lien::verifier();
    let retenues = e.fictif.demandes_au_lien.take();
    let repondre = |rang: usize, etat| {
        (retenues[rang].retour)(lien::Reponse {
            etat: Some(etat),
            ..lien::Reponse::default()
        });
        e.tourner();
    };
    repondre(1, Etat::Allume);
    repondre(0, Etat::Eteint);
    e.ouvrir_les_reglages();
    assert!(e.des_dossiers().allume);
}

/// Récif installé sans le lien : rien à allumer. Des clés encore à lui se rendent, elles, porte ou non.
#[test]
fn sans_porte_seules_des_cles_a_rendre_se_changent() {
    let e = Essai::avec_le_lien(Some(Etat::Eteint));
    e.fictif.lien_sans_porte.set(true);
    lien::verifier();
    let se_change = |etat| {
        e.fictif.lien.set(Some(etat));
        e.ouvrir_les_reglages();
        let fige = e.des_dossiers().fige;
        e.presser(Key::Escape);
        !fige
    };
    assert!(!se_change(Etat::Eteint));
    for etat in [Etat::Allume, Etat::EnPartie, Etat::SansPorte] {
        assert!(se_change(etat), "{etat:?}");
    }
    assert!(!se_change(Etat::Eteint));
    // Posée pendant que Récif tourne : l'ouverture suivante de la page le permet.
    e.fictif.lien_sans_porte.set(false);
    assert!(se_change(Etat::Eteint));
}

/// La page fermée avant la réponse : ce qui n'a pas marché se dit dans la barre d'état.
#[test]
fn un_echec_arrive_page_fermee_se_dit_en_avis() {
    let e = Essai::avec_le_lien(Some(Etat::Eteint));
    e.fictif.lien_en_panne.set(true);
    e.ouvrir_les_reglages();
    e.fictif.lien_retenu.set(true);
    e.changer_les_dossiers();
    e.presser(Key::Escape);
    e.fictif.lacher_le_lien();
    e.tourner();
    assert_eq!(e.avis(), "L'Explorateur n'a pas pu être remplacé");
}
