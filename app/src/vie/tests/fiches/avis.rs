//! Ce que la barre d'état dit d'un geste sur une page, et son « Annuler ».

use std::path::Path;

use recif_core::pages::{Couleur, Picto};
use recif_ui::ActionUi;

use super::*;
use crate::actions::fiche::RIEN_DE_VRAI;
use crate::liaison::essais::reprendre_un_nom;

impl Essai {
    fn avec_annuler(&self) -> bool {
        self.ui.global::<Panneaux>().get_avis_bouton() == "Annuler"
    }
}

#[test]
fn annuler_dans_l_avis_rend_ce_que_cet_avis_dit_et_rien_d_autre() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER, PARTI]);
    assert!(!e.avec_annuler());
    e.touche(Key::Delete);
    assert_eq!(e.avis(), "2 éléments retirés de la page.");
    assert!(e.avec_annuler());
    // Un autre geste passe après, dans une autre fenêtre par exemple : ce n'est pas lui qui se défait.
    let note = e.banc.chemin(FICHES[2]);
    liaison::essais::nommer(e.numero, &note, "Autre");
    e.geste(|p| p.invoke_agir_sur_l_avis());
    assert_eq!(e.fiches(), FICHES);
    assert_eq!(e.nom(FICHIER).as_deref(), Some("Autre"));
    assert_eq!((e.avis().as_str(), e.avec_annuler()), ("", false));
    // Un second appui n'a plus rien à défaire.
    e.geste(|p| p.invoke_agir_sur_l_avis());
    assert_eq!(e.nom(FICHIER).as_deref(), Some("Autre"));
    assert!(e.demandes().is_empty());
}

#[test]
fn ctrl_z_emmene_l_avis_et_un_autre_avis_n_a_pas_d_annuler() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.touche(Key::Delete);
    e.texte("z", true, false);
    assert_eq!((e.avis().as_str(), e.avec_annuler()), ("", false));
    e.choisir(&[DOSSIER]);
    e.touche(Key::Delete);
    e.choisir(&[0]);
    e.texte("x", true, false);
    assert_eq!(e.avis(), format!("{RIEN_DE_VRAI}."));
    assert!(!e.avec_annuler());
}

const D_UN_RECIF_PLUS_RECENT: &str = r#"{"version":99,"prochain":1,"pages":[]}"#;

/// Les pages d'un fichier qu'un Récif plus récent a écrit.
fn charger_sans_retenir(e: &Essai, dossier: &Path) -> PathBuf {
    let fichier = dossier.join("pages.json");
    fs::write(&fichier, D_UN_RECIF_PLUS_RECENT).unwrap();
    pages::charger(Some(fichier.clone()), true);
    e.remettre();
    fichier
}

/// Le geste a lieu, et le premier avis dit qu'il ne durera pas.
#[test]
fn des_pages_qui_ne_se_retiennent_pas_le_disent_une_fois() {
    let e = Essai::neuf();
    let dossier = tempfile::tempdir().unwrap();
    let fichier = charger_sans_retenir(&e, dossier.path());
    e.choisir(&[DOSSIER]);
    e.touche(Key::Delete);
    let retire = "1 élément retiré de la page.";
    assert_eq!(e.avis(), format!("{retire} {}", pages::NON_RETENU));
    e.choisir(&[0]);
    e.touche(Key::Delete);
    assert_eq!(e.avis(), retire);
    assert_eq!(fs::read_to_string(fichier).unwrap(), D_UN_RECIF_PLUS_RECENT);
}

/// Une page créée ou modifiée, dont le second geste n'a pas d'avis à lui, le dit aussi.
#[test]
fn une_page_creee_ou_modifiee_sans_se_retenir_le_dit() {
    let e = Essai::neuf();
    let dossier = tempfile::tempdir().unwrap();
    for (rang, avis) in [(None, "Page « Neuve » créée. "), (Some(1), "")] {
        charger_sans_retenir(&e, dossier.path());
        match rang {
            None => e.nouvelle(),
            Some(rang) => e.choix_du_menu(rang, ActionUi::ModifierLaPage),
        }
        e.remplir("Neuve", Picto::Livre, Couleur::Anis);
        e.valider();
        assert_eq!(e.avis(), format!("{avis}{}", pages::NON_RETENU));
    }
}

/// F8 et la flèche du pont s'éteignent depuis une page, et disent pourquoi ; F7 reste.
#[test]
fn le_pont_n_offre_pas_de_deplacer_depuis_une_page() {
    let e = Essai::neuf();
    let pont = e.ui.global::<Panneaux>();
    e.choisir(&[DOSSIER]);
    assert!(pont.get_peut_copier() && !pont.get_peut_deplacer());
    assert_eq!(pont.get_refus_de_deplacer(), RIEN_DE_VRAI);
    // Depuis le vrai dossier `a`, où sont « projet » et « note.txt », les deux.
    e.geste(|p| p.invoke_ouvrir_ligne(UN, DOSSIER));
    e.geste(|p| p.invoke_parent(UN));
    e.choisir(&[0]);
    assert!(!e.sur_la_page());
    assert!(pont.get_peut_copier() && pont.get_peut_deplacer());
    assert_eq!(pont.get_refus_de_deplacer(), "");
}

/// Un renommage refusé par le disque, demandé d'un vrai dossier, ne rouvre pas le champ d'une fiche : il y
/// donnerait au nom affiché celui qu'on voulait pour le vrai.
#[test]
fn un_nom_pris_ailleurs_ne_se_reprend_pas_sur_une_fiche() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    reprendre_un_nom(e.numero, &e.banc.chemin(FICHES[0]), Path::new("pris"));
    e.tourner();
    assert_eq!(e.ui.get_rang_edite(), -1);
    assert!(e.avis().contains("n'a pas été renommé"), "{}", e.avis());
}
