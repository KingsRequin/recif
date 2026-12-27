//! La fiche d'un dossier, lue en deux temps (R395).

use recif_core::apercu::Plusieurs;

use super::*;
use crate::apercu::dossier::TAILLE_EN_CALCUL;

const IMAGES: &[&str] = &["a.jpg", "b.jpg"];

fn projets() -> Sujet {
    Sujet::Dossier(element("Projets", true))
}

/// Un banc dont le lecteur rend la fiche du dossier.
fn banc() -> Banc {
    Banc::new(|_| Conduite::Dossier(IMAGES))
}

/// Les valeurs des lignes Contenu et Taille.
fn contenu_et_taille(b: &Banc) -> Vec<String> {
    let infos = &b.apercu.etat().infos;
    let valeur = |libelle| infos.iter().find(|i| i.libelle == libelle);
    ["Contenu", "Taille"]
        .into_iter()
        .filter_map(valeur)
        .map(|i| i.valeur.clone())
        .collect()
}

fn change(sujet: &Sujet, modifie_ms: i64) -> Sujet {
    let mut sujet = sujet.clone();
    if let Sujet::Dossier(element) = &mut sujet {
        element.modifie_ms = modifie_ms;
    }
    sujet
}

const CONTENU: &str = "2 dossiers, 2 fichiers";

#[test]
fn les_enfants_se_montrent_avant_la_taille() {
    let mut b = banc();
    b.montrer(&projets());
    assert!(contenu_et_taille(&b).is_empty(), "rien avant la lecture");
    assert_eq!(b.finir_une_lecture().quoi, Quoi::Parcours);
    assert_eq!(contenu_et_taille(&b), [CONTENU, TAILLE_EN_CALCUL]);
    let lignes = b.apercu.etat().infos.len();
    assert!(!b.apercu.attentes().is_empty(), "la taille se calcule");
    assert_eq!(b.finir_une_lecture().quoi, Quoi::Taille);
    assert_eq!(contenu_et_taille(&b), [CONTENU, "2,0 Mo"]);
    assert_eq!(b.apercu.etat().infos.len(), lignes, "rien ne bouge");
    b.recevoir_les_images();
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn un_dossier_ne_se_reparcourt_ni_en_grand_ni_redimensionne() {
    let mut b = banc();
    b.montrer(&projets());
    b.finir_une_lecture();
    b.finir_une_lecture();
    b.apercu.carte(Some(carte((300, 250))), EN_GRAND, 1.0);
    b.apercu.carte(Some(carte(CADRE)), EN_GRAND, 1.5);
    b.apercu.ouvrir_en_grand();
    b.apercu.fermer_en_grand();
    b.montrer(&projets());
    assert!(b.apercu.travaux.au_repos());
    assert_eq!(b.releve().len(), 2, "ses enfants, puis sa taille");
}

#[test]
fn un_dossier_change_garde_sa_taille_en_attendant() {
    let mut b = banc();
    b.montrer(&projets());
    b.finir_une_lecture();
    // Il change trois fois pendant le calcul de sa taille : une seule relecture est retenue.
    for ms in 1..=3 {
        b.montrer(&change(&projets(), ms));
    }
    assert_eq!(b.finir_une_lecture().quoi, Quoi::Taille);
    let relecture = b.finir_une_lecture();
    assert_eq!((relecture.quoi, relecture.revision), (Quoi::Parcours, 1));
    assert_eq!(
        contenu_et_taille(&b),
        [CONTENU, "2,0 Mo"],
        "l'ancienne taille reste"
    );
    assert_eq!(b.finir_une_lecture().quoi, Quoi::Taille);
    assert!(b.apercu.travaux.au_repos());
    assert_eq!(b.releve().len(), 4);
}

fn mesure(sujet: &Sujet, taille: u64) -> Sujet {
    let mut sujet = sujet.clone();
    if let Sujet::Dossier(element) = &mut sujet {
        element.taille = taille;
    }
    sujet
}

/// Everything l'a dite : l'arbre ne se parcourt pas.
#[test]
fn la_taille_deja_connue_se_montre_sans_parcours() {
    let mut b = banc();
    b.montrer(&mesure(&projets(), 5 << 20));
    assert_eq!(b.finir_une_lecture().quoi, Quoi::Parcours);
    assert_eq!(contenu_et_taille(&b), [CONTENU, "5,0 Mo"]);
    assert!(b.apercu.travaux.au_repos());
    assert_eq!(b.releve().len(), 1);
}

/// Elle arrive pendant que l'aperçu montre le dossier : rien ne se relit, et le parcours ne la
/// remplace pas.
#[test]
fn la_taille_qui_arrive_ne_relit_rien() {
    let mut b = banc();
    b.montrer(&projets());
    b.finir_une_lecture();
    let numero = b.apercu.etat().numero_du_sujet;
    b.montrer(&mesure(&projets(), 5 << 20));
    assert_eq!(contenu_et_taille(&b), [CONTENU, "5,0 Mo"]);
    assert_eq!(b.finir_une_lecture().quoi, Quoi::Taille);
    assert_eq!(contenu_et_taille(&b), [CONTENU, "5,0 Mo"]);
    b.recevoir_les_images();
    let images = b.images_demandees.lock().unwrap().len();
    b.montrer(&mesure(&projets(), 6 << 20));
    assert_eq!(contenu_et_taille(&b), [CONTENU, "6,0 Mo"]);
    assert!(b.apercu.travaux.au_repos());
    assert_eq!(b.apercu.etat().numero_du_sujet, numero);
    assert_eq!(b.images_demandees.lock().unwrap().len(), images);
    assert_eq!(b.releve().len(), 2);
    // Everything ne la sait plus : celle du parcours revient.
    b.montrer(&projets());
    assert_eq!(contenu_et_taille(&b), [CONTENU, "2,0 Mo"]);
    assert!(b.apercu.travaux.au_repos());
}

/// Elle se perd sans que l'arbre ait été parcouru : il l'est.
#[test]
fn une_taille_perdue_se_compte() {
    let mut b = banc();
    b.montrer(&mesure(&projets(), 5 << 20));
    b.finir_une_lecture();
    b.montrer(&projets());
    assert_eq!(contenu_et_taille(&b), [CONTENU, TAILLE_EN_CALCUL]);
    assert_eq!(b.finir_une_lecture().quoi, Quoi::Taille);
    assert_eq!(contenu_et_taille(&b), [CONTENU, "2,0 Mo"]);
}

/// De plusieurs éléments choisis, la fiche suit, et leurs images restent.
#[test]
fn les_tailles_de_plusieurs_dossiers_ne_refont_que_la_fiche() {
    let plusieurs = |taille: u64| {
        let mut projets = element("Projets", true);
        projets.taille = taille;
        Sujet::Plusieurs(Plusieurs {
            nombre: 2,
            taille: Some(1024 + taille),
            dossiers_mesures: usize::from(taille > 0),
            familles: vec![(Famille::Image, 1), (Famille::Dossier, 1)],
            premiers: vec![projets, element("a.jpg", false)],
        })
    };
    let mut b = banc();
    b.montrer(&plusieurs(0));
    b.recevoir_les_images();
    let (numero, images) = (
        b.apercu.etat().numero_du_sujet,
        b.images_demandees.lock().unwrap().len(),
    );
    b.montrer(&plusieurs(1024));
    assert_eq!(b.apercu.etat().infos[0].valeur, "2,0 Ko, dont 1 dossier");
    assert_eq!(b.apercu.etat().numero_du_sujet, numero);
    assert!(!b.apercu.attend_des_illustrations());
    assert_eq!(b.images_demandees.lock().unwrap().len(), images);
}

#[test]
fn un_arbre_illisible_a_une_taille_inconnue() {
    let mut b = Banc::new(|demande| match demande.quoi {
        Quoi::Taille => Conduite::RetenueEnEchec,
        _ => Conduite::Dossier(IMAGES),
    });
    b.montrer(&projets());
    b.finir_une_lecture();
    b.finir_une_lecture();
    assert_eq!(contenu_et_taille(&b), [CONTENU, "Inconnue"]);
    // Un autre dossier ne reprend pas sa taille.
    b.montrer(&Sujet::Dossier(element("Photos", true)));
    b.finir_une_lecture();
    assert_eq!(contenu_et_taille(&b), [CONTENU, TAILLE_EN_CALCUL]);
}
