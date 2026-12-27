//! Agir sur des résultats : leur emplacement, leur menu, et ce que l'historique en rend.

use super::*;

/// « t » trouve partout `Été`, ce qu'il contient, `note.txt` et `tri.png`.
const FICHIERS: &str = r#"everything = true
fichiers = ["Été/", "Été/note.txt:20@60", "Été/toit.png:30@30", "note.txt:10@90", "tri.png:40", "zoo.pdf:5", "zoo.png:3"]
"#;
const CTRL_F: &str = r#"{ touche = "f", ctrl = true }"#;
const CTRL_MAJ_F: &str = r#"{ touche = "F", ctrl = true, maj = true }"#;
const T: &str = r#"{ saisie = "t" }"#;
/// Le champ laisse le clavier à la liste.
const TOIT: &str = r#"{ touche = "Bas" }, { choisir = 'Été\toit.png' }"#;
const SUPPR: &str = r#"{ touche = "Suppr" }"#;
const MAJ_SUPPR: &str = r#"{ touche = "Suppr", maj = true }"#;
const CTRL_ENTREE: &str = r#"{ touche = "Entree", ctrl = true }"#;
const ALT_GAUCHE: &str = r#"{ touche = "Gauche", alt = true }"#;
const ALT_DROITE: &str = r#"{ touche = "Droite", alt = true }"#;

fn rendre(gestes: &[&str]) -> (Image, String) {
    rendre_avec(FICHIERS, gestes)
}

fn rendre_avec(fichiers: &str, gestes: &[&str]) -> (Image, String) {
    let essai = Essai::nouveau();
    let contenu = format!("{fichiers}gestes = [{}]", gestes.join(", "));
    let scenario = essai.scenario_de("resultats", (640, 400), &contenu);
    let rendu = essai.rendre(&scenario, "resultats.png", &[]);
    rendu.reussi();
    (Image::lire(&rendu.image), rendu.journal)
}

/// Le champ, ses filtres et la liste ; sans les flèches de l'historique.
fn carte(image: &Image) -> Vec<u8> {
    image.zone(42, 390, 182, 630)
}

#[test]
fn ctrl_entree_mene_a_l_emplacement_et_alt_gauche_en_revient() {
    for cherche in [CTRL_F, CTRL_MAJ_F] {
        let debut = [cherche, T, TOIT];
        let apres = |suite: &[&str]| rendre(&[&debut, suite].concat());
        let resultats = apres(&[]).0;
        let la_bas = apres(&[CTRL_ENTREE]).0;
        assert!(carte(&la_bas) != carte(&resultats));
        let revenu = apres(&[CTRL_ENTREE, ALT_GAUCHE]).0;
        assert!(carte(&revenu) == carte(&resultats), "{cherche}");
        let reparti = apres(&[CTRL_ENTREE, ALT_GAUCHE, ALT_DROITE]).0;
        assert!(carte(&reparti) == carte(&la_bas), "{cherche}");
        // Revenu, le clavier est aux résultats : Suppr agit sur celui qui est choisi.
        let journal = apres(&[CTRL_ENTREE, ALT_GAUCHE, SUPPR]).1;
        assert_eq!(operations(&journal).len(), 1, "{cherche}");
    }
}

/// D'une recherche à une autre du même onglet, le champ montre chaque fois la sienne.
#[test]
fn chaque_recherche_rend_son_texte() {
    let ouvrir = r#"{ choisir = "Été" }, { touche = "Entree" }"#;
    let bas = r#"{ touche = "Bas" }"#;
    let debut = [CTRL_F, T, bas, ouvrir];
    let premiere = rendre(&[&debut[..], &[ALT_GAUCHE]].concat()).0;
    let entre = [CTRL_F, r#"{ saisie = "no" }"#, bas, ALT_GAUCHE];
    let revenue = rendre(&[&debut[..], &entre].concat()).0;
    assert!(carte(&revenue) == carte(&premiere));
}

/// Un résultat qui n'existe plus n'est la cible d'aucun geste ; là, il l'est de chacun.
#[test]
fn aucun_geste_ne_vise_un_resultat_disparu() {
    // La ligne voisine prend la place du disparu : aucun geste ne doit glisser sur elle.
    let fichiers = "everything = true\nfichiers = [\"tri.png:40\", \"tri.txt:12\"]\n";
    let rendre = |gestes: &[&str]| rendre_avec(fichiers, gestes);
    let cherche = [CTRL_MAJ_F, r#"{ saisie = "tri" }"#, r#"{ touche = "Bas" }"#];
    let traces = |journal: &str| {
        let traces = [
            "Opération fictive",
            "Lancement fictif",
            "Menu de Windows fictif",
            "Glisser fictif",
        ];
        let lignes = journal
            .lines()
            .filter(|l| traces.iter().any(|t| l.contains(t)));
        lignes.count()
    };
    // L'anneau du clavier se montre après une touche, pas après la souris.
    let (mut au_clavier, mut a_la_souris) = (Vec::new(), Vec::new());
    for geste in [
        SUPPR,
        r#"{ touche = "Entree" }"#,
        r#"{ touche = "Entree", alt = true }"#,
        r#"{ clic = [120.0, 178.0], bouton = "droit", maj = true }"#,
        r#"{ appui = [120.0, 178.0] }, { survol = [120.0, 200.0] }"#,
        r#"{ touche = "F2" }, { saisie = "neuf" }, { touche = "Entree" }"#,
        MAJ_SUPPR,
    ] {
        let confirme = r#"{ attendre = 500 }, { touche = "Tab" }, { touche = "Entree" }"#;
        // Le pointeur s'en va : la ligne qu'il survole ne distingue pas les images.
        let sortir = "{ relache = [320.0, 330.0] }, { survol = [320.0, 330.0] }";
        let suite: &[&str] = match geste {
            MAJ_SUPPR => &[sortir, confirme],
            _ => &[sortir],
        };
        let journal = rendre(&[&cherche[..], &[geste], suite].concat()).1;
        assert_eq!(traces(&journal), 1, "{geste}");
        let disparait = r#"{ disparait = "tri.png" }"#;
        let (image, journal) = rendre(&[&cherche[..], &[disparait, geste, sortir]].concat());
        assert_eq!(traces(&journal), 0, "{geste}");
        match geste.contains("touche") {
            true => au_clavier.push(image),
            false => a_la_souris.push(image),
        }
    }
    // Chacun laisse la même fenêtre, sans boîte ni menu : le voisin, que rien n'a choisi, et l'avis.
    for images in [au_clavier, a_la_souris] {
        assert!(images.iter().all(|image| carte(image) == carte(&images[0])));
    }
}

/// Le nom est pris dans le vrai dossier du résultat, que rien ne montre : le champ se rouvre.
#[test]
fn un_nom_deja_pris_rouvre_le_champ() {
    let renommer = |nom: &str| {
        let nom = format!(r#"{{ saisie = "{nom}" }}"#);
        let gestes = [
            CTRL_MAJ_F,
            r#"{ saisie = "tri" }"#,
            r#"{ touche = "Bas" }, { touche = "F2" }"#,
            &nom,
            r#"{ touche = "Entree" }"#,
        ];
        rendre(&gestes)
    };
    assert_eq!(operations(&renommer("libre").1).len(), 1);
    let (refuse, journal) = renommer("zoo");
    assert!(operations(&journal).is_empty());
    // Corrigé dans le champ rouvert, il part.
    let gestes = [
        CTRL_MAJ_F,
        r#"{ saisie = "tri" }"#,
        r#"{ touche = "Bas" }, { touche = "F2" }"#,
        r#"{ saisie = "zoo" }, { touche = "Entree" }"#,
        r#"{ saisie = "libre" }, { touche = "Entree" }"#,
    ];
    let (corrige, journal) = rendre(&gestes);
    assert_eq!(operations(&journal).len(), 1);
    assert!(carte(&refuse) != carte(&corrige));
}
