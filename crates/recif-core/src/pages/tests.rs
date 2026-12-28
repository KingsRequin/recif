use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;

use serde_json::{Value, json};

use super::fichier::analyser;
use super::*;
use crate::chemin::REPLIS;
use crate::stockage::{ecrire_json, mettre_de_cote};

fn dossiers(chemins: &[&str]) -> Vec<Element> {
    let elements = chemins.iter().map(|c| Element::nouveau(*c, true));
    elements.collect()
}

pub(super) fn liste(chemins: &[&str]) -> Vec<PathBuf> {
    chemins.iter().map(PathBuf::from).collect()
}

pub(super) fn arrives(ajout: Option<Ajout>) -> usize {
    ajout.map_or(0, |ajout| ajout.combien())
}

/// Projets avec ces dossiers.
pub(super) fn projets(chemins: &[&str]) -> Pages {
    let mut pages = Pages::default();
    let ajout = pages.ajouter(&IdPage::projets(), dossiers(chemins));
    assert_eq!(arrives(ajout), chemins.len());
    pages
}

fn chemins_de(pages: &Pages, id: &IdPage) -> Vec<String> {
    let elements = pages.page(id).expect("la page").elements.iter();
    elements
        .map(|e| e.chemin.to_str().unwrap().to_owned())
        .collect()
}

pub(super) fn des_projets(pages: &Pages) -> Vec<String> {
    chemins_de(pages, &IdPage::projets())
}

fn suivre(pages: &mut Pages, paires: &[(&str, &str)]) -> bool {
    let paires: Vec<(PathBuf, PathBuf)> =
        paires.iter().map(|(a, b)| (a.into(), b.into())).collect();
    pages.suivre(&Deplacements::de(paires))
}

fn lu(texte: &str) -> (Pages, Constat) {
    analyser(texte.as_bytes())
}

#[test]
fn projets_et_jeux_sont_proposees_au_depart_et_ne_reviennent_pas_apres_suppression() {
    let mut pages = Pages::default();
    let noms: Vec<&str> = pages.toutes().iter().map(|p| p.nom.as_str()).collect();
    assert_eq!(noms, ["Projets", "Jeux"]);
    for id in [IdPage::projets(), IdPage::jeux()] {
        assert!(pages.supprimer(&id).is_some());
        assert_eq!(pages.supprimer(&id), None);
        let texte = serde_json::to_string(&pages).unwrap();
        let (relues, constat) = lu(&texte);
        assert!(matches!(constat, Constat::Bon));
        assert_eq!(relues, pages);
    }
    assert!(pages.toutes().is_empty());
}

#[test]
fn les_anciens_fichiers_retrouvent_les_pages_d_origine_manquantes() {
    for version in [1, 2] {
        let texte = json!({"version": version, "pages": []}).to_string();
        let (pages, constat) = lu(&texte);
        assert!(matches!(constat, Constat::Bon));
        assert_eq!(pages, Pages::default());
    }
}

#[test]
fn une_page_renommee_garde_son_identifiant_et_une_supprimee_ne_le_rend_pas() {
    let mut pages = Pages::default();
    assert_eq!(pages.creer("  ", Picto::Photo, Couleur::Ciel), None);
    let photos = (pages.creer(" Photos ", Picto::Photo, Couleur::Ciel)).unwrap();
    assert_eq!(pages.page(&photos).unwrap().nom, "Photos");
    assert!(pages.modifier(&photos, "Vacances", Picto::Voyage, Couleur::Anis));
    let page = pages.page(&photos).unwrap();
    assert_eq!(
        (page.nom.as_str(), page.picto, page.couleur),
        ("Vacances", Picto::Voyage, Couleur::Anis)
    );
    assert!(!pages.modifier(&photos, " ", Picto::Photo, Couleur::Ciel));
    assert_eq!(pages.page(&photos).unwrap().nom, "Vacances");
    assert_eq!(pages.supprimer(&photos).unwrap().nom, "Vacances");
    // Un onglet d'une session d'avant ne tombe pas sur la suivante, même après une relecture.
    let texte = serde_json::to_string(&pages).unwrap();
    let mut pages = lu(&texte).0;
    assert_ne!(
        pages.creer("Autre", Picto::Photo, Couleur::Ciel).unwrap(),
        photos
    );
}

#[test]
fn un_chemin_n_entre_qu_une_fois_dans_une_page() {
    let mut pages = projets(&[r"D:\essai\Un"]);
    let encore = [
        r"d:\ESSAI\un\",
        r"\\?\D:\essai\Un",
        r"relatif\deux",
        r"D:\essai\Deux",
        r"D:\essai\deux",
    ];
    let ajout = pages.ajouter(&IdPage::projets(), dossiers(&encore));
    assert_eq!(arrives(ajout), 1);
    assert_eq!(des_projets(&pages), [r"D:\essai\Un", r"D:\essai\Deux"]);
    // Une autre page peut l'avoir aussi.
    let ajout = pages.ajouter(&IdPage::jeux(), dossiers(&[r"D:\essai\Un"]));
    assert_eq!(arrives(ajout), 1);
}

#[test]
fn un_retrait_s_annule_a_son_rang() {
    let tous = [r"D:\a", r"D:\b", r"D:\c", r"D:\d", r"D:\e"];
    let depart = projets(&tous);
    let mut pages = depart.clone();
    let id = IdPage::projets();
    assert_eq!(pages.retirer(&id, &liste(&[r"D:\z"])), None);
    let retrait = pages.retirer(&id, &liste(&[r"d:\D", r"D:\b"])).unwrap();
    assert_eq!(des_projets(&pages), [r"D:\a", r"D:\c", r"D:\e"]);
    let rangs: Vec<usize> = retrait.elements.iter().map(|(rang, _)| *rang).collect();
    assert_eq!(rangs, [1, 3]);
    let retrait = GesteDePage::Retrait(retrait);
    assert_eq!(pages.defaire(retrait.clone()), Defait::Fait);
    assert_eq!(pages, depart);
    assert_eq!(pages.defaire(retrait.clone()), Defait::DejaFait);
    assert_eq!(pages, depart, "déjà revenus");
    // La page a perdu d'autres éléments depuis : ils reviennent au plus près.
    let mut pages = projets(&[r"D:\a"]);
    assert_eq!(pages.defaire(retrait), Defait::Fait);
    assert_eq!(des_projets(&pages), [r"D:\a", r"D:\b", r"D:\d"]);
}

#[test]
fn des_fiches_deplacees_ensemble_gardent_leur_ordre() {
    let tous = [r"D:\a", r"D:\b", r"D:\c", r"D:\d", r"D:\e"];
    let id = IdPage::projets();
    let deplacer = |pris: &[&str], vers| {
        let mut pages = projets(&tous);
        let change = pages.deplacer(&id, &liste(pris), vers);
        let ordre = des_projets(&pages);
        let ordre: String = ordre.iter().map(|c| &c[3..]).collect();
        assert_eq!(change.is_some(), ordre != "abcde");
        ordre
    };
    assert_eq!(deplacer(&[r"D:\d", r"D:\a"], 2), "badce");
    assert_eq!(deplacer(&[r"D:\a"], 5), "bcdea");
    assert_eq!(deplacer(&[r"D:\a"], 99), "bcdea");
    assert_eq!(deplacer(&[r"D:\e"], 0), "eabcd");
    // Déposée sur elle-même, ou juste après.
    assert_eq!(deplacer(&[r"D:\c"], 2), "abcde");
    assert_eq!(deplacer(&[r"D:\c"], 3), "abcde");
    assert_eq!(deplacer(&[r"D:\z"], 0), "abcde");
}

#[test]
fn un_parent_renomme_emmene_ses_elements_et_ctrl_z_les_ramene() {
    let mut depart = projets(&[r"D:\travail\site", r"D:\travail", r"D:\travailleur"]);
    let element = Element {
        nom: Some("Le jeu".into()),
        ..Element::nouveau(r"D:\travail\jeu\jeu.exe", false)
    };
    depart.ajouter(&IdPage::jeux(), [element.clone()]);
    let mut pages = depart.clone();
    assert!(suivre(&mut pages, &[(r"D:\travail", r"E:\neuf")]));
    assert_eq!(
        des_projets(&pages),
        [r"E:\neuf\site", r"E:\neuf", r"D:\travailleur"]
    );
    let suivi = Element {
        chemin: r"E:\neuf\jeu\jeu.exe".into(),
        ..element
    };
    assert_eq!(pages.page(&IdPage::jeux()).unwrap().elements, [suivi]);
    assert!(suivre(&mut pages, &[(r"E:\neuf", r"D:\travail")]));
    assert_eq!(pages, depart);
    assert!(!suivre(&mut pages, &[(r"D:\ailleurs", r"D:\z")]));
}

#[test]
fn deux_elements_arrives_au_meme_chemin_n_en_font_qu_un() {
    let mut pages = projets(&[r"D:\a\x", r"D:\c", r"D:\b\x"]);
    assert!(suivre(&mut pages, &[(r"D:\b\x", r"D:\a\X")]));
    assert_eq!(des_projets(&pages), [r"D:\a\x", r"D:\c"]);
    // Le nom donné au second ne se perd que si le premier en a un.
    let nomme = |nom: &str, chemin: &str| Element {
        nom: Some(nom.into()),
        ..Element::nouveau(chemin, true)
    };
    for (premier, attendu) in [
        (Element::nouveau(r"D:\a\x", true), "Second"),
        (nomme("Premier", r"D:\a\x"), "Premier"),
    ] {
        let mut pages = Pages::default();
        pages.ajouter(&IdPage::projets(), [premier, nomme("Second", r"D:\b\x")]);
        assert!(suivre(&mut pages, &[(r"D:\b\x", r"D:\a\X")]));
        let elements = &pages.page(&IdPage::projets()).unwrap().elements;
        assert_eq!(elements, &[nomme(attendu, r"D:\a\x")]);
    }
    // Échangés dans le même lot, ils restent deux.
    let mut pages = projets(&[r"D:\a", r"D:\b"]);
    let echange = [(r"D:\a", r"D:\b"), (r"D:\b", r"D:\a")];
    assert!(suivre(&mut pages, &echange));
    assert_eq!(des_projets(&pages), [r"D:\b", r"D:\a"]);
}

/// Un programme enregistre un fichier en écartant l'ancien, puis en renommant le neuf à sa place.
#[test]
fn un_fichier_enregistre_par_un_autre_programme_garde_son_element() {
    let mut pages = projets(&[r"D:\a\sous"]);
    let fichiers = [r"D:\a\texte.docx", r"D:\a\sous\note.txt"];
    pages.ajouter(
        &IdPage::projets(),
        fichiers.map(|f| Element::nouveau(f, false)),
    );
    let avant = pages.clone();
    let paires = |paires: &[(&str, &str)]| -> Vec<(PathBuf, PathBuf)> {
        paires.iter().map(|(a, b)| (a.into(), b.into())).collect()
    };
    let enregistre = paires(&[
        (r"D:\a\Texte.docx", r"D:\a\~WRL0001.tmp"),
        (r"D:\a\~WRD0000.tmp", r"D:\a\Texte.docx"),
    ]);
    // D'un bloc, ou en deux salves.
    assert!(!pages.suivre_de_vue(&enregistre, &[]));
    assert!(!enregistre.chunks(1).any(|p| pages.suivre_de_vue(p, &[])));
    assert_eq!(pages, avant);
    // Un dossier renommé ailleurs emmène ses fichiers.
    assert!(pages.suivre_de_vue(&paires(&[(r"D:\a\sous", r"D:\a\neuf")]), &[]));
    assert_eq!(
        des_projets(&pages),
        [r"D:\a\neuf", r"D:\a\texte.docx", r"D:\a\neuf\note.txt"]
    );
}

/// Un programme se met à jour : il écarte son dossier, puis met le neuf à sa place.
#[test]
fn un_dossier_remplace_par_un_autre_programme_garde_son_element() {
    let paires = |paires: &[(&str, &str)]| -> Vec<(PathBuf, PathBuf)> {
        paires.iter().map(|(a, b)| (a.into(), b.into())).collect()
    };
    let depart = [r"D:\app", r"D:\app\src"];
    let mut pages = projets(&depart);
    let remplace = paires(&[(r"D:\App", r"D:\app.old"), (r"D:\app.new", r"D:\app")]);
    assert!(!pages.suivre_de_vue(&remplace, &[]));
    assert_eq!(des_projets(&pages), depart);
    // Repris par un dossier créé, non déplacé.
    let ecarte = &remplace[..1];
    assert!(!pages.suivre_de_vue(ecarte, &[r"D:\app".into()]));
    assert_eq!(des_projets(&pages), depart);
    // Le nom n'est pas repris à la fin de la salve : l'élément suit le premier parti.
    let mut pages = projets(&depart);
    let repart = paires(&[
        (r"D:\app", r"D:\app.old"),
        (r"D:\app.new", r"D:\app"),
        (r"D:\app", r"D:\app.raté"),
    ]);
    assert!(pages.suivre_de_vue(&repart, &[]));
    assert_eq!(des_projets(&pages), [r"D:\app.old", r"D:\app.old\src"]);
    // Un parent renommé dans la même salve emmène l'élément resté en place.
    let mut pages = projets(&[r"D:\p\app"]);
    let avec_le_parent = paires(&[
        (r"D:\p\app", r"D:\p\app.old"),
        (r"D:\p\app.new", r"D:\p\app"),
        (r"D:\p", r"D:\q"),
    ]);
    assert!(pages.suivre_de_vue(&avec_le_parent, &[]));
    assert_eq!(des_projets(&pages), [r"D:\q\app"]);
    // Sa casse seule : il la suit.
    let mut pages = projets(&[r"D:\app"]);
    assert!(pages.suivre_de_vue(&paires(&[(r"D:\app", r"D:\App")]), &[]));
    assert_eq!(des_projets(&pages), [r"D:\App"]);
}

/// Dix mille fichiers déplacés : ce que coûtent les pages ne dépend que de leurs éléments.
#[test]
fn un_gros_lot_ne_se_parcourt_pas_pour_chaque_element() {
    let paires: Vec<_> = (0..10_000)
        .map(|i| (format!(r"D:\a\{i}").into(), format!(r"D:\b\{i}").into()))
        .collect();
    let suivis = Deplacements::de(paires);
    let noms: Vec<String> = (0..50).map(|i| format!(r"D:\a\{}", i * 100)).collect();
    let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
    let mut pages = projets(&noms);
    REPLIS.set(0);
    assert!(pages.suivre(&suivis));
    assert!(des_projets(&pages).iter().all(|c| c.starts_with(r"D:\b\")));
    let replis = REPLIS.get();
    // De chacun : son chemin, l'arrivée, la comparaison de ses trois composants, son doublon éventuel.
    assert!(replis <= 50 * 8, "{replis} pour 50 éléments");
}

#[test]
fn le_fichier_a_cette_forme() {
    let mut pages = projets(&[r"D:\essai"]);
    pages.creer("Photos", Picto::Photo, Couleur::Ciel);
    let casse = OsString::from_wide(&[0x44, 0x3A, 0x5C, 0xD800]);
    let element = Element {
        nom: Some("Cassé".into()),
        ..Element::nouveau(casse, false)
    };
    pages.ajouter(&IdPage::jeux(), [element]);
    let attendu = json!({
        "version": 3,
        "prochain": 2,
        "pages": [
            { "id": "projets", "nom": "Projets", "picto": "folder-kanban", "couleur": "mixage",
              "elements": [{ "chemin": r"D:\essai", "est_dossier": true }] },
            { "id": "jeux", "nom": "Jeux", "picto": "gamepad-2", "couleur": "jeux", "ordre": "nom",
              "elements": [{ "chemin": [0x44, 0x3A, 0x5C, 0xD800], "est_dossier": false, "nom": "Cassé" }] },
            { "id": "page-1", "nom": "Photos", "picto": "camera", "couleur": "ciel", "elements": [] },
        ],
    });
    assert_eq!(serde_json::to_value(&pages).unwrap(), attendu);
    let (relues, constat) = lu(&attendu.to_string());
    assert_eq!(relues, pages);
    assert!(matches!(constat, Constat::Bon));
}

#[test]
fn les_noms_enregistres_sont_uniques_et_se_relisent() {
    let mut libelles: Vec<&str> = Picto::TOUS.iter().map(|p| p.libelle()).collect();
    libelles.extend(Couleur::TOUS.iter().map(|c| c.libelle()));
    let distincts: HashSet<&str> = libelles.iter().copied().collect();
    assert_eq!(distincts.len(), Picto::TOUS.len() + Couleur::TOUS.len());
    assert!(libelles.iter().all(|l| l.starts_with(char::is_uppercase)));
    for picto in Picto::TOUS {
        assert_eq!(Picto::de(picto.nom()), Some(*picto));
    }
    for couleur in Couleur::TOUS {
        assert_eq!(Couleur::de(couleur.nom()), Some(*couleur));
    }
}

/// Le fichier de deux éléments, `change` par l'essai.
fn fichier(change: impl FnOnce(&mut Value)) -> String {
    let pages = projets(&[r"D:\un", r"D:\deux"]);
    let mut valeur = serde_json::to_value(&pages).unwrap();
    change(&mut valeur);
    valeur.to_string()
}

#[test]
fn un_champ_inconnu_ne_perd_rien() {
    let (pages, constat) = lu(&fichier(|v| {
        v["neuf"] = json!(1);
        v["pages"][0]["neuf"] = json!([1, 2]);
        v["pages"][0]["elements"][0]["jeu"] = json!({ "cache": true });
    }));
    assert_eq!(pages, projets(&[r"D:\un", r"D:\deux"]));
    assert!(matches!(constat, Constat::Bon));
}

#[test]
fn ce_qui_ne_se_lit_pas_se_perd_seul_et_se_compte() {
    for illisible in [
        json!(3),
        json!({}),
        json!({ "chemin": r"relatif\x", "est_dossier": true }),
        json!({ "chemin": 12, "est_dossier": true }),
        json!({ "chemin": r"D:\x", "est_dossier": "oui" }),
    ] {
        let (pages, constat) = lu(&fichier(|v| v["pages"][0]["elements"][0] = illisible));
        assert_eq!(des_projets(&pages), [r"D:\deux"]);
        assert!(matches!(constat, Constat::Pertes(1)), "{constat:?}");
    }
    // Une page dont un champ ne se lit pas garde ses éléments.
    for (champ, valeur) in [
        ("nom", json!(3)),
        ("nom", json!("  ")),
        ("picto", json!("inconnu")),
        ("couleur", Value::Null),
    ] {
        let (pages, constat) = lu(&fichier(|v| v["pages"][0][champ] = valeur));
        assert_eq!(pages, projets(&[r"D:\un", r"D:\deux"]));
        assert!(matches!(constat, Constat::Pertes(1)), "{constat:?}");
    }
    let (pages, constat) = lu(&fichier(|v| v["pages"][0] = json!("rien")));
    assert_eq!(pages.toutes(), [Page::jeux()]);
    assert!(matches!(constat, Constat::Pertes(1)), "{constat:?}");
    let (pages, constat) = lu(&fichier(|v| v["pages"][0]["elements"] = json!({})));
    assert_eq!(pages, Pages::default());
    assert!(matches!(constat, Constat::Pertes(1)), "{constat:?}");
}

#[test]
fn la_corbeille_et_les_recents_ne_sont_pas_des_pages() {
    let (pages, constat) = lu(&fichier(|v| {
        for id in ["corbeille", "recents"] {
            let mut copie = v["pages"][0].clone();
            copie["id"] = json!(id);
            v["pages"].as_array_mut().unwrap().push(copie);
        }
    }));
    assert!(matches!(constat, Constat::Bon));
    assert_eq!(IdPage::corbeille().lieu(), Some(LieuSansPage::Corbeille));
    assert_eq!(IdPage::recents().lieu(), Some(LieuSansPage::Recents));
    for lieu in [IdPage::corbeille(), IdPage::recents()] {
        assert!(lieu.est_un_lieu());
        assert!(pages.page(&lieu).is_none());
    }
    // Ce qui avait pris leur identifiant n'est pas perdu.
    let mut pages = pages;
    let lues = pages.toutes().len();
    assert_eq!(lues, Pages::default().toutes().len() + 2);
    let creee = pages.id_neuf();
    assert!(!creee.est_un_lieu());
    assert!(!IdPage::projets().est_un_lieu() && !IdPage::jeux().est_un_lieu());
}

#[test]
fn deux_pages_du_meme_identifiant_se_gardent_toutes_les_deux() {
    let (pages, constat) = lu(&fichier(|v| {
        let copie = v["pages"][0].clone();
        v["pages"].as_array_mut().unwrap().push(copie);
        v["pages"][1]["id"] = json!("page-7");
    }));
    assert!(matches!(constat, Constat::Bon));
    let ids: Vec<&str> = pages.toutes().iter().map(|p| p.id.0.as_str()).collect();
    assert_eq!(ids, ["projets", "page-7", "page-8"]);
    let copie = IdPage::creee(8);
    assert_eq!(chemins_de(&pages, &copie), [r"D:\un", r"D:\deux"]);
}

#[test]
fn un_numero_demesure_ne_bloque_pas_la_creation() {
    let (mut pages, _) = lu(&fichier(|v| {
        v["pages"][1]["id"] = json!(format!("page-{}", u64::MAX));
        v["prochain"] = json!(u64::MAX);
    }));
    let neuves: HashSet<IdPage> = (0..3)
        .map(|_| pages.creer("Une", Picto::Photo, Couleur::Ciel).unwrap())
        .collect();
    assert_eq!(neuves.len(), 3);
    assert_eq!(pages.toutes().len(), 5);
}

#[test]
fn un_fichier_plus_recent_se_dit_et_montre_ce_qui_se_lit() {
    let (pages, constat) = lu(&fichier(|v| {
        v["version"] = json!(4);
        v["pages"][0]["elements"][0] = json!({ "autre": "forme" });
    }));
    assert_eq!(des_projets(&pages), [r"D:\deux"]);
    assert!(matches!(constat, Constat::PlusRecent(4)), "{constat:?}");
    let (pages, constat) = lu(r#"{ "version": 9 }"#);
    assert_eq!(pages, Pages::default());
    assert!(matches!(constat, Constat::PlusRecent(9)), "{constat:?}");
}

/// Coupé à n'importe quel octet, même au milieu d'un caractère, le fichier part entier dans une copie, et
/// celles d'avant restent.
#[test]
fn un_fichier_coupe_a_chaque_octet_est_mis_de_cote() {
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("pages.json");
    let mut pages = projets(&[r"D:\été"]);
    pages.creer("Photos", Picto::Photo, Couleur::Ciel);
    ecrire_json(&chemin, &pages).unwrap();
    let entier = fs::read(&chemin).unwrap();
    for fin in 0..entier.len() {
        let (lues, constat) = analyser(&entier[..fin]);
        assert_eq!(lues, Pages::default(), "à {fin}");
        assert!(matches!(constat, Constat::Abime), "à {fin}");
    }
    // Sur le disque, quelques coupes : chaque copie y attend le disque.
    for fin in (0..entier.len()).step_by(entier.len() / 20) {
        let essai = tmp.path().join(format!("{fin}"));
        fs::create_dir(&essai).unwrap();
        let chemin = essai.join("pages.json");
        fs::write(essai.join("pages.json.bak"), "plus ancien").unwrap();
        fs::write(&chemin, &entier[..fin]).unwrap();
        let lecture = lire(&chemin);
        assert_eq!(lecture.pages, Pages::default(), "à {fin}");
        assert!(matches!(lecture.constat, Constat::Abime), "à {fin}");
        mettre_de_cote(&chemin).unwrap();
        let copie = |nom: &str| fs::read(essai.join(nom)).unwrap();
        assert_eq!(copie("pages.json.2.bak"), &entier[..fin], "à {fin}");
        assert_eq!(copie("pages.json.bak"), b"plus ancien", "à {fin}");
    }
    let lecture = lire(&chemin);
    assert_eq!(lecture.pages, pages);
    assert!(matches!(lecture.constat, Constat::Bon));
}

#[test]
fn une_page_se_trouve_par_son_nom() {
    let mut pages = Pages::default();
    let mut creer = |nom| pages.creer(nom, Picto::Livre, Couleur::Anis).unwrap();
    let (ete, accentuee) = (creer("Ete"), creer("Été"));
    let trouvee = |nom| pages.nommee(nom).map(|page| page.id.clone());
    assert_eq!(trouvee(" jeux "), Some(IdPage::jeux()));
    // Écrit de même d'abord, puis la première.
    assert_eq!(trouvee("Été"), Some(accentuee));
    assert_eq!(trouvee("éTé"), Some(ete));
    assert_eq!(trouvee("Jeu"), None);
    assert_eq!(trouvee("  "), None);
}

#[test]
fn un_fichier_tenu_n_est_ni_absent_ni_abime() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("pages.json");
    assert!(matches!(lire(&chemin).constat, Constat::Bon), "absent");
    ecrire_json(&chemin, &projets(&[r"D:\a"])).unwrap();
    let ouvrir = |chemin: &Path| {
        let mut options = fs::OpenOptions::new();
        options.read(true).share_mode(0).open(chemin).unwrap()
    };
    let tenu = ouvrir(&chemin);
    assert!(matches!(lire(&chemin).constat, Constat::Illisible(_)));
    drop(tenu);
    assert_eq!(lire(&chemin).pages, projets(&[r"D:\a"]));
}
