//! L'état retenu d'une session à l'autre (la place des fenêtres, l'aperçu ouvert ou fermé, les
//! fenêtres à rouvrir), écrit dans `%APPDATA%\Recif\etat.json`, ou `etat-<nom>.json` pour une
//! instance d'un autre nom (`vie::nom`), par son [`Ecrivain`].

use std::path::PathBuf;

use recif_core::etat::Etat;
use recif_core::stockage::lire_json;

use crate::ecrivain::Ecrivain;
use crate::journal;

/// Lit l'état retenu dans `chemin` et démarre son écrivain, si `ecrire`. Un fichier qui existe
/// mais ne se lit pas, même après de nouvelles tentatives (verrouillé, accès refusé) : l'état
/// par défaut, un avertissement au journal, et rien n'est écrit pendant la session, pour ne pas
/// remplacer les places retenues par celles par défaut.
pub fn charger(chemin: Option<PathBuf>, ecrire: bool) -> (Etat, Ecrivain<Etat>) {
    let Some(chemin) = chemin else {
        return (Etat::default(), Ecrivain::aucun());
    };
    let lecture = lire_json::<Etat>(&chemin);
    if let Some(e) = &lecture.illisible {
        journal::avertissement(format_args!(
            "L'état n'a pas pu être lu dans {} : {e} ; places par défaut, et le fichier ne sera \
             pas réécrit avant la prochaine session",
            chemin.display()
        ));
    }
    let mut lu = lecture.valeurs;
    if std::mem::take(&mut lu.session_illisible) {
        // Ni son contenu ni l'erreur, qui en cite : des chemins de l'utilisateur.
        journal::avertissement(format_args!(
            "La session retenue dans {} est illisible : aucune fenêtre n'en revient ; les places \
             retenues restent",
            chemin.display()
        ));
    }
    let illisibles = std::mem::take(&mut lu.vues_illisibles);
    if illisibles > 0 {
        journal::avertissement(format_args!(
            "Affichages retenus illisibles dans {}, écartés : {illisibles} ; leurs dossiers repartent \
             en Détails",
            chemin.display()
        ));
    }
    let ecrivain = if ecrire && lecture.illisible.is_none() {
        // Une place de fenêtre perdue ne vaut pas un avis.
        Ecrivain::demarrer("l'état", chemin, lu.clone(), || {})
    } else {
        Ecrivain::aucun()
    };
    (lu, ecrivain)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::Path;
    use std::time::Duration;

    use recif_core::place::PlaceRetenue;
    use recif_core::stockage::ecrire_json;

    fn etat(x: i32) -> Etat {
        Etat {
            places: vec![PlaceRetenue {
                ecran: r"\\.\DISPLAY1".into(),
                largeur_ecran: 1920,
                hauteur_ecran: 1080,
                x,
                y: 80,
                largeur: 1280,
                hauteur: 800,
                agrandie: false,
                dpi: 96,
            }],
            ..Etat::default()
        }
    }

    #[test]
    fn sans_chemin_rien_n_est_ecrit() {
        let (_, ecrivain) = charger(None, true);
        ecrivain.ecrire(&etat(1));
        assert!(ecrivain.vider(Duration::from_secs(1)));
        drop(ecrivain);
    }

    /// `chemin` ouvert par un autre programme (antivirus, sauvegarde) qui ne partage rien.
    fn tenir(chemin: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = std::fs::OpenOptions::new();
        options.read(true).share_mode(0).open(chemin).unwrap()
    }

    #[test]
    fn un_etat_non_ecrit_se_dit_et_s_ecrit_des_que_possible() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        ecrire_json(&chemin, &etat(7)).unwrap();
        let (_, ecrivain) = charger(Some(chemin.clone()), true);
        let tenu = tenir(&chemin);
        ecrivain.ecrire(&etat(8));
        assert!(!ecrivain.vider(Duration::from_secs(60)), "rien n'est écrit");
        drop(tenu);
        assert_eq!(lire_json::<Etat>(&chemin).valeurs, etat(7));
        // Personne ne le renvoie : l'écrivain l'a gardé.
        assert!(ecrivain.vider(Duration::from_secs(60)));
        assert_eq!(lire_json::<Etat>(&chemin).valeurs, etat(8));
    }

    #[test]
    fn charger_lit_l_etat_et_l_ecrit() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        ecrire_json(&chemin, &etat(7)).unwrap();
        let (lu, ecrivain) = charger(Some(chemin.clone()), true);
        assert_eq!(lu, etat(7));
        ecrivain.ecrire(&etat(8));
        assert!(ecrivain.vider(Duration::from_secs(5)));
        assert_eq!(lire_json::<Etat>(&chemin).valeurs, etat(8));
    }

    #[test]
    fn charger_un_etat_absent_ou_abime_part_du_defaut_et_ecrit() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        let (lu, ecrivain) = charger(Some(chemin.clone()), true);
        assert_eq!(lu, Etat::default());
        ecrivain.ecrire(&etat(1));
        assert!(ecrivain.vider(Duration::from_secs(5)));
        assert_eq!(lire_json::<Etat>(&chemin).valeurs, etat(1));
        drop(ecrivain);
        // Abîmé : copié en .bak, puis remplacé comme avant.
        std::fs::write(&chemin, "{ abîmé").unwrap();
        let (lu, ecrivain) = charger(Some(chemin.clone()), true);
        assert_eq!(lu, Etat::default());
        ecrivain.ecrire(&etat(2));
        assert!(ecrivain.vider(Duration::from_secs(5)));
        assert_eq!(lire_json::<Etat>(&chemin).valeurs, etat(2));
        let copie = dossier.path().join("etat.json.bak");
        assert_eq!(std::fs::read_to_string(copie).unwrap(), "{ abîmé");
    }

    #[test]
    fn charger_une_session_et_des_vues_illisibles_garde_les_places_et_ne_le_dit_qu_une_fois() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        ecrire_json(&chemin, &etat(7)).unwrap();
        let texte = std::fs::read_to_string(&chemin).unwrap();
        let texte = texte.replacen('{', r#"{ "session": 12, "vues": ["rien", 3],"#, 1);
        std::fs::write(&chemin, texte).unwrap();
        let valeurs = lire_json::<Etat>(&chemin).valeurs;
        assert!(valeurs.session_illisible);
        assert_eq!(valeurs.vues_illisibles, 2);
        // Dits au journal, ils ne comptent plus comme un changement.
        let (lu, _) = charger(Some(chemin), true);
        assert_eq!(lu, etat(7));
    }

    #[test]
    fn charger_un_etat_illisible_ne_l_ecrase_pas_de_la_session() {
        use std::os::windows::fs::OpenOptionsExt;
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        ecrire_json(&chemin, &etat(7)).unwrap();
        let avant = std::fs::read(&chemin).unwrap();
        // Ouvert sans partage pendant toute la lecture (nouvelles tentatives comprises).
        let verrou = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&chemin)
            .unwrap();
        let (lu, ecrivain) = charger(Some(chemin.clone()), true);
        drop(verrou);
        assert_eq!(lu, Etat::default());
        // Le fichier redevenu lisible, la session continue : les places retenues restent.
        ecrivain.ecrire(&etat(1));
        assert!(ecrivain.vider(Duration::from_secs(5)));
        drop(ecrivain);
        assert_eq!(std::fs::read(&chemin).unwrap(), avant);
    }

    #[test]
    fn charger_sans_ecrire_n_ecrit_rien() {
        // L'essai de fluidité lit l'état mais ne l'écrit pas.
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        ecrire_json(&chemin, &etat(7)).unwrap();
        let (lu, ecrivain) = charger(Some(chemin.clone()), false);
        assert_eq!(lu, etat(7));
        ecrivain.ecrire(&etat(8));
        assert!(ecrivain.vider(Duration::from_secs(5)));
        assert_eq!(lire_json::<Etat>(&chemin).valeurs, etat(7));
    }
}
