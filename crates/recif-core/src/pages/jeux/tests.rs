use serde_json::{Value, json};

use super::super::fichier::analyser;
use super::super::{Constat, Picto, Presence};
use super::*;
use crate::magasins::releve::{Jaquette, JeuTrouve, Trouvaille};
use crate::magasins::{Cible, NumeroSteam, Presence as Vue};
use crate::noms_suivis::Deplacements;

/// Un relevé de jeux inventés de Steam : leur numéro, leur nom et leur dossier.
pub(in crate::pages) fn releve(jeux: &[(&str, &str, &str)]) -> Releve {
    let jeux = jeux.iter().map(|&(id, nom, dossier)| JeuTrouve {
        jeu: Jeu {
            source: Magasin::Steam,
            id: id.into(),
            nom: nom.into(),
            dossier: dossier.into(),
            lancement: Lancement::Steam(NumeroSteam::lire(id).unwrap()),
            programme: None,
            a_mettre_a_jour: false,
        },
        presence: Vue::Presente,
        jaquette: Jaquette::Connue(None),
    });
    Releve::default().suivi_de(Trouvaille {
        jeux: jeux.collect(),
        heure: 1,
        ..Trouvaille::default()
    })
}

/// Trois jeux trouvés : « Aube », « Brume » et « Cime ».
pub(in crate::pages) fn trois() -> Releve {
    releve(&[
        ("30", "Aube", r"D:\S\Aube"),
        ("20", "Brume", r"D:\S\Brume"),
        ("10", "Cime", r"D:\S\Cime"),
    ])
}

/// Les noms montrés, un jeu masqué entre parenthèses.
pub(in crate::pages) fn montres(pages: &Pages, releve: &Releve) -> Vec<String> {
    let jeux = pages.jeux(releve).into_iter();
    jeux.map(|jeu| match jeu.reglages.masque {
        true => format!("({})", jeu.nom),
        false => jeu.nom,
    })
    .collect()
}

fn ajoute(chemin: &str) -> Element {
    Element::nouveau(chemin, true)
}

fn lu(valeur: &Value) -> (Pages, Constat) {
    analyser(valeur.to_string().as_bytes())
}

#[test]
fn un_jeu_trouve_se_montre_sans_entrer_dans_les_pages() {
    let pages = Pages::default();
    assert_eq!(montres(&pages, &trois()), ["Aube", "Brume", "Cime"]);
    assert_eq!(montres(&pages, &Releve::default()), [""; 0]);
    let jeu = &pages.jeux(&trois())[0];
    assert_eq!(jeu.chemin, Path::new(r"D:\S\Aube"));
    assert!(jeu.est_dossier);
    assert_eq!(pages, Pages::default());
}

#[test]
fn un_jeu_ajoute_et_trouve_n_a_qu_une_fiche() {
    let mut pages = Pages::default();
    pages.ajouter(&IdPage::jeux(), [ajoute(r"d:\s\BRUME"), ajoute(r"E:\Zone")]);
    let jeux = pages.jeux(&trois());
    let noms: Vec<&str> = jeux.iter().map(|jeu| jeu.nom.as_str()).collect();
    assert_eq!(noms, ["Aube", "Brume", "Cime", "Zone"]);
    assert!(jeux[1].releve.is_some() && jeux[3].releve.is_none());
    // Désinstallé, il reste : l'utilisateur l'a ajouté.
    assert_eq!(montres(&pages, &Releve::default()), ["BRUME", "Zone"]);
}

#[test]
fn un_jeu_desinstalle_quitte_la_page_et_retrouve_ses_reglages() {
    let mut pages = Pages::default();
    let aube = Path::new(r"D:\S\Aube");
    pages.nommer_un_jeu(&trois(), aube, "Mon aube").unwrap();
    assert_eq!(montres(&pages, &trois())[1], "Cime");
    let sans = releve(&[("20", "Brume", r"D:\S\Brume")]);
    assert_eq!(montres(&pages, &sans), ["Brume"]);
    // Revenu, dans un autre dossier.
    let ailleurs = releve(&[("30", "Aube", r"E:\T\Aube")]);
    let jeux = pages.jeux(&ailleurs);
    assert_eq!(jeux[0].nom, "Mon aube");
    assert_eq!(jeux[0].chemin, Path::new(r"E:\T\Aube"));
}

fn suivis(paires: &[(&str, &str)]) -> Vec<(PathBuf, PathBuf)> {
    paires.iter().map(|(a, b)| (a.into(), b.into())).collect()
}

/// Un jeu trouvé et un jeu ajouté, réglés de même ; aucun n'est au même endroit que ses fichiers.
fn deux_regles() -> Pages {
    let mut pages = Pages::default();
    let [mut trouve, mut a_la_main] = [r"D:\S\Aube", r"E:\Zone"].map(ajoute);
    trouve.jeu.trouve = Some(CleDeJeu {
        magasin: Magasin::Steam,
        id: "30".into(),
    });
    for element in [&mut trouve, &mut a_la_main] {
        element.jeu.programme = ProgrammeChoisi::lire(Path::new(r"D:\Outils\lanceur.exe"));
        element.jeu.sauvegardes = Some(r"D:\Parties\une".into());
        element.jeu.image = Some(r"D:\Images\une.png".into());
    }
    pages.ajouter(&IdPage::jeux(), [trouve, a_la_main]);
    pages
}

/// Le programme, les sauvegardes et l'image de chaque jeu.
fn fichiers_regles(pages: &Pages) -> Vec<[String; 3]> {
    let elements = &pages.page(&IdPage::jeux()).unwrap().elements;
    let texte = |chemin: Option<&Path>| chemin.unwrap().display().to_string();
    let jeux = elements.iter().map(|e| &e.jeu);
    jeux.map(|jeu| {
        [
            texte(jeu.programme.as_ref().map(ProgrammeChoisi::chemin)),
            texte(jeu.sauvegardes.as_deref()),
            texte(jeu.image.as_deref()),
        ]
    })
    .collect()
}

#[test]
fn les_fichiers_choisis_pour_un_jeu_suivent_leurs_deplacements() {
    let depart = [
        r"D:\Outils\lanceur.exe",
        r"D:\Parties\une",
        r"D:\Images\une.png",
    ];
    for (rang, ancien, nouveau, arrive) in [
        (0, r"D:\Outils", r"F:\Outils", r"F:\Outils\lanceur.exe"),
        (0, depart[0], r"D:\Outils\neuf.exe", r"D:\Outils\neuf.exe"),
        (1, r"D:\Parties", r"D:\Sauvées", r"D:\Sauvées\une"),
        (2, depart[2], r"F:\a.png", r"F:\a.png"),
        // Renommé en autre chose, il ne serait plus un programme.
        (0, depart[0], r"D:\Outils\lanceur.old", depart[0]),
    ] {
        let mut pages = deux_regles();
        let change = pages.suivre(&Deplacements::de(suivis(&[(ancien, nouveau)])));
        assert_eq!(change, arrive != depart[rang], "{nouveau}");
        let mut attendus = depart;
        attendus[rang] = arrive;
        assert_eq!(fichiers_regles(&pages), [attendus, attendus], "{nouveau}");
        let elements = &pages.page(&IdPage::jeux()).unwrap().elements;
        assert_eq!(elements[1].chemin, Path::new(r"E:\Zone"));
    }
}

/// Un lanceur se met à jour, un logiciel de dessin enregistre : l'ancien fichier part sous un autre nom.
#[test]
fn les_fichiers_choisis_ne_suivent_pas_celui_qu_un_autre_programme_ecarte() {
    let mut pages = deux_regles();
    let depart = pages.clone();
    let ecartes = suivis(&[
        (r"D:\Outils\lanceur.exe", r"D:\Outils\ancien.exe"),
        (r"D:\Images\une.png", r"D:\Images\une.png~"),
    ]);
    assert!(!pages.suivre_de_vue(&ecartes, &[]));
    assert_eq!(pages, depart);
    // Leur dossier renommé les emmène.
    let paires = suivis(&[(r"D:\Images", r"D:\Dessins"), (r"D:\Parties", r"D:\P")]);
    assert!(pages.suivre_de_vue(&paires, &[]));
    let attendus = [r"D:\Outils\lanceur.exe", r"D:\P\une", r"D:\Dessins\une.png"];
    assert_eq!(fichiers_regles(&pages), [attendus, attendus]);
}

/// Deux jeux arrivés au même dossier : les réglages du premier, complétés par ceux du second.
#[test]
fn deux_jeux_reunis_gardent_les_reglages_de_chacun() {
    let mut pages = Pages::default();
    let [mut premier, mut second] = [r"D:\a\Zone", r"D:\b\Zone"].map(ajoute);
    premier.jeu.image = Some(r"D:\une.png".into());
    second.nom = Some("Ma zone".into());
    second.jeu.image = Some(r"D:\deux.png".into());
    second.jeu.sauvegardes = Some(r"D:\Parties".into());
    second.jeu.programme = ProgrammeChoisi::lire(Path::new(r"D:\lanceur.exe"));
    pages.ajouter(&IdPage::jeux(), [premier, second]);
    let paires = suivis(&[(r"D:\a\Zone", r"E:\Zone"), (r"D:\b\Zone", r"E:\Zone")]);
    assert!(pages.suivre(&Deplacements::de(paires)));
    let elements = &pages.page(&IdPage::jeux()).unwrap().elements;
    assert_eq!(elements.len(), 1);
    assert_eq!(elements[0].nom.as_deref(), Some("Ma zone"));
    let attendus = [r"D:\lanceur.exe", r"D:\Parties", r"D:\une.png"];
    assert_eq!(fichiers_regles(&pages), [attendus]);
}

#[test]
fn les_noms_se_rangent_sans_regarder_la_casse_ni_les_chiffres_de_travers() {
    let jeux = releve(&[
        ("1", "zone 10", r"D:\1"),
        ("2", "Zone 9", r"D:\2"),
        ("3", "Élan", r"D:\3"),
    ]);
    assert_eq!(
        montres(&Pages::default(), &jeux),
        ["Élan", "Zone 9", "zone 10"]
    );
}

#[test]
fn un_jeu_se_montre_par_sa_meilleure_image() {
    let (jaquette, icone) = (
        |c: &str| ImageDeJeu::Jaquette(c.into()),
        |c: &str| ImageDeJeu::Icone(c.into()),
    );
    let mut trouve = Rapproche::d_un_releve(&trois().jeux[0]).jeu;
    assert_eq!(trouve.images(), []);
    let releve = trouve.releve.as_mut().unwrap();
    releve.jaquette = Some(r"C:\Magasin\10.jpg".into());
    releve.jeu.programme = Some(r"D:\S\Cime\cime.exe".into());
    let attendues = [jaquette(r"C:\Magasin\10.jpg"), icone(r"D:\S\Cime\cime.exe")];
    assert_eq!(trouve.images(), attendues);
    // Ce que l'utilisateur choisit passe devant.
    trouve.reglages.image = Some(r"E:\cime.png".into());
    trouve.reglages.programme = ProgrammeChoisi::lire(Path::new(r"D:\S\Cime\jeu.exe"));
    let attendues = [
        jaquette(r"E:\cime.png"),
        jaquette(r"C:\Magasin\10.jpg"),
        icone(r"D:\S\Cime\jeu.exe"),
        icone(r"D:\S\Cime\cime.exe"),
    ];
    assert_eq!(trouve.images(), attendues);
    // Un programme ajouté à la main a la sienne.
    let outil = Element::nouveau(r"E:\Outil\outil.exe", false);
    let outil = Rapproche::d_un_element(0, &outil, None).jeu;
    assert_eq!(outil.images(), [icone(r"E:\Outil\outil.exe")]);
}

#[test]
fn un_jeu_se_lance_par_son_magasin_sinon_par_son_programme() {
    let mut pages = Pages::default();
    let exe = Element::nouveau(r"E:\Outil\outil.exe", false);
    pages.ajouter(&IdPage::jeux(), [ajoute(r"E:\Zone"), exe]);
    let vide = Releve::default();
    let lancer = |pages: &Pages, releve: &Releve, nom: &str| {
        let jeux = pages.jeux(releve).into_iter();
        let jeu = { jeux }.find(|jeu| jeu.nom == nom).expect("le jeu");
        jeu.a_lancer()
    };
    assert_eq!(lancer(&pages, &vide, "Zone"), None);
    let programme = ProgrammeChoisi::lire(Path::new(r"E:\Zone\bin\zone.exe")).unwrap();
    let reglage = super::super::Reglage::Programme(Some(programme.clone()));
    let zone = Path::new(r"E:\Zone");
    pages.regler_un_jeu(&vide, zone, reglage).unwrap();
    assert_eq!(
        lancer(&pages, &vide, "Zone"),
        Some(ALancer::Programme(programme.clone()))
    );
    assert_eq!(
        programme.cible(),
        Cible::Programme {
            programme: r"E:\Zone\bin\zone.exe".into(),
            arguments: Vec::new(),
            dossier: r"E:\Zone\bin".into(),
        }
    );
    assert!(matches!(
        lancer(&pages, &vide, "outil.exe"),
        Some(ALancer::Programme(_))
    ));
    assert!(matches!(
        lancer(&pages, &trois(), "Aube"),
        Some(ALancer::Magasin(Lancement::Steam(_)))
    ));
    for refuse in [
        r"E:\Zone\zone.bat",
        r"E:\Zone\zone.cmd",
        r"zone.exe",
        r"E:\Zone",
        r"E:\Zone\zone.exe.lnk",
    ] {
        assert_eq!(ProgrammeChoisi::lire(Path::new(refuse)), None, "{refuse}");
    }
}

#[test]
fn ajouter_a_une_page_dit_les_jeux_que_jeux_montre() {
    let mut pages = Pages::default();
    let (aube, cime) = (PathBuf::from(r"d:\s\aube"), PathBuf::from(r"D:\S\Cime"));
    let jeux = |pages: &Pages, chemins: &[PathBuf]| pages.presences(chemins, &trois())[1];
    let les_deux = [aube, cime];
    let aube = &les_deux[..1];
    assert_eq!(jeux(&pages, &les_deux), Presence::Tous);
    pages.ecarter_des_jeux(&trois(), aube).unwrap();
    assert_eq!(jeux(&pages, &les_deux), Presence::Certains);
    assert_eq!(jeux(&pages, aube), Presence::Aucun);
    assert_eq!(pages.presences(&les_deux, &trois())[0], Presence::Aucun);
}

#[test]
fn un_releve_ne_recree_pas_la_page_supprimee() {
    let mut pages = Pages::default();
    pages.supprimer(&IdPage::jeux()).unwrap();
    assert!(pages.jeux(&trois()).is_empty());
}

/// Tout ce qui se règle d'un jeu, dans le fichier.
fn reglee() -> Value {
    json!({
        "version": 3,
        "prochain": 1,
        "pages": [
            { "id": "projets", "nom": "Projets", "picto": "folder-kanban", "couleur": "mixage", "elements": [] },
            { "id": "jeux", "nom": "Jeux", "picto": "gamepad-2", "couleur": "jeux", "ordre": "choisi",
              "elements": [
                { "chemin": r"D:\S\Cime", "est_dossier": true, "nom": "La cime",
                  "jeu": { "magasin": "steam", "id": "10", "masque": true,
                           "sauvegardes": r"C:\Parties\Cime", "image": r"C:\Images\cime.png" } },
                { "chemin": r"E:\Zone", "est_dossier": true,
                  "jeu": { "programme": r"E:\Zone\zone.exe" } },
                { "chemin": r"D:\S\Cime", "est_dossier": true },
              ] },
        ],
    })
}

#[test]
fn les_reglages_des_jeux_s_ecrivent_et_se_relisent() {
    let mut ancienne = reglee();
    ancienne["version"] = json!(2);
    let (pages, constat) = lu(&ancienne);
    assert!(matches!(constat, Constat::Bon), "{constat:?}");
    assert_eq!(serde_json::to_value(&pages).unwrap(), reglee());
    assert_eq!(pages.ordre_des_jeux(), OrdreDesFiches::Choisi);
    let elements = &pages.page(&IdPage::jeux()).unwrap().elements;
    let trouve = elements[0].jeu.trouve.as_ref().unwrap();
    assert_eq!((trouve.magasin, trouve.id.as_str()), (Magasin::Steam, "10"));
    assert!(elements[0].jeu.masque && !elements[1].jeu.masque);
}

/// Un Récif de la version 1 ne connaît aucun de ces champs : il lit les éléments, et ne réécrit rien (R1224).
#[test]
fn une_version_d_avant_se_relit_sans_perte_et_garde_son_ordre() {
    let ecrit = |chemins: &[&str]| {
        let elements = chemins.iter();
        let elements: Vec<Value> = elements
            .map(|c| json!({ "chemin": c, "est_dossier": true }))
            .collect();
        json!({ "version": 1, "prochain": 4, "pages": [
            { "id": "projets", "nom": "Mes projets", "picto": "camera", "couleur": "ciel",
              "elements": [{ "chemin": r"D:\Un", "est_dossier": true, "nom": "Premier" }] },
            { "id": "jeux", "nom": "Jeux", "picto": "gamepad-2", "couleur": "jeux", "elements": elements },
        ] })
    };
    let (pages, constat) = lu(&ecrit(&[r"D:\Zone", r"D:\Aube"]));
    assert!(matches!(constat, Constat::Bon), "{constat:?}");
    let projets = pages.page(&IdPage::projets()).unwrap();
    assert_eq!(
        (projets.nom.as_str(), projets.picto),
        ("Mes projets", Picto::Photo)
    );
    assert_eq!(projets.elements[0].nom.as_deref(), Some("Premier"));
    assert_eq!(montres(&pages, &Releve::default()), ["Zone", "Aube"]);
    let reecrit = serde_json::to_value(&pages).unwrap();
    assert_eq!(reecrit["version"], json!(3));
    assert_eq!(lu(&reecrit).0, pages);
    // Un seul jeu n'a pas d'ordre.
    let (seul, _) = lu(&ecrit(&[r"D:\Zone"]));
    assert_eq!(seul.ordre_des_jeux(), OrdreDesFiches::ParNom);
}

#[test]
fn un_reglage_illisible_se_perd_seul_et_se_compte() {
    for (champ, valeur) in [
        ("magasin", json!("inconnu")),
        ("magasin", json!(3)),
        ("id", json!(12)),
        ("masque", json!("oui")),
        ("sauvegardes", json!(r"relatif\x")),
        ("image", json!(3)),
        ("programme", json!(r"E:\Zone\zone.bat")),
    ] {
        let mut fichier = reglee();
        fichier["pages"][1]["elements"][0]["jeu"][champ] = valeur;
        fichier["pages"][1]["elements"][2]["chemin"] = json!(r"D:\Autre");
        let (pages, constat) = lu(&fichier);
        assert!(matches!(constat, Constat::Pertes(1)), "{champ} {constat:?}");
        let elements = &pages.page(&IdPage::jeux()).unwrap().elements;
        assert_eq!(elements.len(), 3, "{champ}");
        assert_eq!(elements[0].nom.as_deref(), Some("La cime"), "{champ}");
    }
    for (chemin, valeur) in [
        ("/pages/1/ordre", json!("taille")),
        ("/pages/1/elements/1/jeu", json!(3)),
    ] {
        let mut fichier = reglee();
        *fichier.pointer_mut(chemin).unwrap() = valeur;
        let (pages, constat) = lu(&fichier);
        assert!(
            matches!(constat, Constat::Pertes(1)),
            "{chemin} {constat:?}"
        );
        assert_eq!(pages.page(&IdPage::jeux()).unwrap().elements.len(), 3);
    }
}
