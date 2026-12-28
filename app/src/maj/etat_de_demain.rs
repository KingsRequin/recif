//! Une version neuve écrit des fichiers que celle d'avant relira, si elle revient (R3012) : ce qu'elle y ajoute ne lui fait
//! rien perdre. Chaque fichier est d'abord écrit comme aujourd'hui, puis un champ inconnu s'ajoute à chacun de ses objets.

use std::fmt::Debug;
use std::fs;
use std::path::Path;

use recif_core::etat::Etat;
use recif_core::pages::Constat;
use recif_core::reglages::fichier as reglages;
use recif_core::stockage::lire_json;
use recif_core::{etiquettes, magasins, pages, recents};
use recif_sys::operations::{Carnet, Provisoires};
use serde::Serialize;
use serde_json::{Value, json};

const INCONNU: &str = "venu_de_demain";

/// `valeur` telle que l'écrirait la version suivante.
fn demain(valeur: &Value) -> Value {
    match valeur {
        // Le nom d'une façon de lancer un jeu, et non un champ : une neuve n'y en met qu'un aussi.
        Value::Object(champs) if champs.contains_key("steam") => valeur.clone(),
        Value::Object(champs) => {
            let mut neufs: serde_json::Map<_, _> = (champs.iter())
                .map(|(nom, valeur)| (nom.clone(), demain(valeur)))
                .collect();
            neufs.insert(INCONNU.into(), json!({ "a": [1, 2] }));
            Value::Object(neufs)
        }
        Value::Array(valeurs) => valeurs.iter().map(demain).collect(),
        simple => simple.clone(),
    }
}

/// Lit `aujourd_hui`, puis sa version de demain : ce que `lire` en tire est le même, et le fichier n'a pas changé.
#[track_caller]
fn se_relit<T: Debug>(aujourd_hui: &Value, lire: impl Fn(&Path) -> T) -> T {
    let dossier = tempfile::tempdir().unwrap();
    let fichier = dossier.path().join("fichier.json");
    let lu = |valeur: &Value| {
        let octets = serde_json::to_vec(valeur).unwrap();
        fs::write(&fichier, &octets).unwrap();
        let lu = lire(&fichier);
        assert_eq!(fs::read(&fichier).unwrap(), octets, "le fichier a changé");
        let noms = fs::read_dir(dossier.path()).unwrap().count();
        assert_eq!(noms, 1, "le fichier a été mis de côté");
        lu
    };
    let (avant, apres) = (lu(aujourd_hui), lu(&demain(aujourd_hui)));
    assert_eq!(format!("{avant:?}"), format!("{apres:?}"));
    apres
}

/// L'exemple est bien ce qu'écrit cette version : relu, il se récrit pareil.
#[track_caller]
fn est_ce_qui_s_ecrit(exemple: &Value, relu: &impl Serialize) {
    assert_eq!(&serde_json::to_value(relu).unwrap(), exemple);
}

#[test]
fn l_etat() {
    let onglets = json!(["C:\\", { "page": "jeux" },
        { "ailleurs": { "serveur": "alpha", "chemin": "/srv" } }]);
    let exemple = json!({
        "places": [{ "ecran": "E", "largeur_ecran": 3840, "hauteur_ecran": 2160, "x": 1, "y": 2, "largeur": 800,
            "hauteur": 600, "agrandie": false, "dpi": 144 }],
        "apercu_ferme": true,
        "session": { "fenetres": [{ "place": null, "double": false, "second_actif": false, "force": null,
            "rangees": [{ "onglets": onglets, "actif": 1 }] }] },
        "vues": [{ "dossier": "C:\\a", "genre": "miniatures" }],
    });
    let relu = se_relit(&exemple, |fichier| {
        let lecture = lire_json::<Etat>(fichier);
        assert!(lecture.illisible.is_none());
        lecture.valeurs
    });
    assert!(!relu.session_illisible && relu.vues_illisibles == 0);
    est_ce_qui_s_ecrit(&exemple, &relu);
}

#[test]
fn les_reglages() {
    let avant = "version = 1\nvoir_caches = true\n\n[[favoris]]\nchemin = 'C:\\a'\nnom = \"A\"\npicto = \"folder\"\n";
    let demain = format!("{INCONNU} = [1, 2]\n{avant}{INCONNU} = 1\n\n[{INCONNU}_aussi]\nb = 1\n");
    let (lus, constat) = reglages::lire(Some(avant.as_bytes()));
    assert_eq!(constat, reglages::Constat::Bon);
    assert!(lus.voir_caches && lus.favoris.len() == 1);
    let (relus, constat) = reglages::lire(Some(demain.as_bytes()));
    assert_eq!((relus, constat), (lus, reglages::Constat::Bon));
}

#[test]
fn les_pages() {
    let exemple = json!({ "version": 3, "prochain": 4, "pages": [
        { "id": "jeux", "nom": "Arcade", "picto": "book-open", "couleur": "anis", "ordre": "nom",
            "elements": [{ "chemin": "C:\\j", "est_dossier": true, "jeu": { "masque": true } }] },
        { "id": "page-3", "nom": "Notes", "picto": "folder-kanban", "couleur": "mixage",
            "elements": [{ "chemin": "C:\\p", "est_dossier": true, "nom": "Le mien" }] },
    ] });
    let relu = se_relit(&exemple, pages::lire);
    assert!(matches!(relu.constat, Constat::Bon), "{:?}", relu.constat);
    assert!(relu.pages.page(&pages::IdPage::projets()).is_none());
    let jeux = relu.pages.page(&pages::IdPage::jeux()).unwrap();
    assert_eq!(jeux.nom, "Arcade");
    assert_eq!(jeux.elements.len(), 1);
    est_ce_qui_s_ecrit(&exemple, &relu.pages);
}

#[test]
fn les_etiquettes() {
    let exemple = json!({ "version": 1, "etiquettes": [
        { "couleur": "rouge", "chemin": "C:\\a", "numero": "1f:2e", "creation": 3, "vue_le": 4 }] });
    let relu = se_relit(&exemple, etiquettes::lire);
    assert!(matches!(relu.constat, Constat::Bon), "{:?}", relu.constat);
    est_ce_qui_s_ecrit(&exemple, &relu.etiquettes);
}

#[test]
fn les_recents() {
    let exemple = json!({ "version": 1, "elements": [
        { "chemin": "C:\\a", "est_dossier": true, "ouvert_ms": 5 }] });
    let relu = se_relit(&exemple, recents::lire);
    assert!(matches!(relu.constat, Constat::Bon), "{:?}", relu.constat);
    est_ce_qui_s_ecrit(&exemple, &relu.recents);
}

#[test]
fn les_jeux() {
    let exemple = json!({ "version": 1, "heure": 7, "complet": true, "jeux": [
        { "nom": "Un jeu", "dossier": "C:\\j\\un", "lancement": { "steam": "620" },
            "a_mettre_a_jour": false, "presence": "presente" }] });
    let relu = se_relit(&exemple, magasins::releve::lire);
    est_ce_qui_s_ecrit(&exemple, &relu);
}

/// Ces deux-là décrivent le disque tel qu'il est : ils ne se rendent pas avec les autres (R3012), l'ancienne lit donc ceux
/// que la neuve a laissés.
#[test]
fn les_archives_et_les_lots_en_route() {
    let marque = "0123456789abcdef0123456789abcdef";
    let marque = &marque[..recif_core::extraction::TAILLE_D_UNE_MARQUE];
    let archives = json!([{ "arrivee": "C:\\a", "marque": marque }]);
    let relus = se_relit(&archives, |fichier| {
        Provisoires::lire(fichier.into()).unwrap().a_ranger()
    });
    assert!(relus);
    let lots = json!([{ "origine": "C:\\a", "provisoire": "C:\\b", "voulu": "C:\\c", "jour": 9 }]);
    assert!(se_relit(&lots, |fichier| Carnet::lire(fichier.into()).a_reparer()));
}
