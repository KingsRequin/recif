//! Les fiches d'une page : leurs textes se lisent, et leurs assistants visent la fiche sous le pointeur.

use super::*;
use crate::contraste::lc_du_texte;

/// À 1920 × 1030, la première fiche commence là ; la suivante est à 336 px à droite, ou à 104 px dessous.
const PREMIERE: (u32, u32) = (229, 95);
const PAS: (u32, u32) = (336, 104);
const LARGEUR: u32 = 328;

/// Trois rangs de la première rangée (survolée, choisie, au repos), trois de la suivante (introuvable, en
/// attente, coupée), et un fichier.
const FICHES: &str = r#"
fichiers = ["t/un/Cargo.toml:9", "t/deux/go.mod:9", "t/trois/index.html:9", "t/quatre/", "t/cinq/", "t/coupee/", "t/n.txt:9"]
pages = { projets = ["t/un/", "t/deux/", "t/trois/", "t/quatre/", "t/cinq/",
  "t/parti/", "\\\\nas\\partage\\muet/", "t/coupee/", "t/n.txt"], jeux = ["t/un/"] }
session = [{ rangees = [{ onglets = [{ page = "projets" }, "t"], actif = 1 }] }]
gestes = [{ choisir = "coupee" }, { touche = "x", ctrl = true }, { touche = "Tab", ctrl = true },
  { choisir = "t/deux" }, { survol = [400.0, 110.0] }, { attendre = 200 }]
"#;

/// Un seul assistant se nomme sur une fiche de cette largeur ; à deux, il ne reste que leurs pictogrammes.
const SEUL: &str = "assistants = [\"claude_code\"]\n";

#[test]
fn chaque_texte_d_une_page_se_lit() {
    chaque_texte_se_lit(SEUL, 75.0);
}

/// À deux, leurs pictogrammes. Ceux d'un élément en attente sont éteints : ce qu'elle dit est à côté.
#[test]
fn les_deux_assistants_d_une_fiche_se_voient() {
    chaque_texte_se_lit("", 60.0);
}

fn chaque_texte_se_lit(reglages: &str, des_assistants: f64) {
    let essai = Essai::nouveau();
    let scenario = essai.scenario_de("textes", LARGE, &format!("{reglages}{FICHES}"));
    for theme in ["sombre", "clair"] {
        // À 200 %, un trait couvre des pixels entiers : sa vraie couleur s'y mesure.
        let options = ["--theme", theme, "--echelle", "2"];
        let rendu = essai.rendre(&scenario, "textes.png", &options);
        rendu.reussi();
        let image = Image::lire(&rendu.image);
        let mesurer = |ou: &str, (gauche, haut, droite, bas): (u32, u32, u32, u32), voulu: f64| {
            let lu = lc_du_texte(&image, (gauche * 2, haut * 2, droite * 2, bas * 2));
            assert!(lu >= voulu, "{theme}, {ou} : Lc {lu:.1} pour {voulu}");
        };
        for (rang, etat) in [
            (0, "survolée"),
            (1, "choisie"),
            (2, "au repos"),
            (5, "introuvable"),
            (6, "en attente"),
            (7, "coupée"),
            (8, "un fichier"),
        ] {
            let (x, y) = (PREMIERE.0 + rang % 5 * PAS.0, PREMIERE.1 + rang / 5 * PAS.1);
            let droite = x + LARGEUR - 14;
            mesurer(
                &format!("{etat}, nom"),
                (x + 64, y + 12, droite, y + 32),
                75.0,
            );
            mesurer(
                &format!("{etat}, dossier"),
                (x + 64, y + 34, droite, y + 50),
                75.0,
            );
            mesurer(
                &format!("{etat}, ce qu'elle dit"),
                (x + 12, y + 68, x + 80, y + 88),
                75.0,
            );
            // Le texte seul du bouton, ou la taille d'un fichier ; rien pour un absent.
            let a_droite = (droite - 58, y + 68, droite, y + 88);
            if rang == 5 {
                let (gauche, haut, droite, bas) = a_droite;
                let vide = (gauche * 2, haut * 2, droite * 2, bas * 2);
                assert_eq!(
                    lc_du_texte(&image, vide),
                    0.0,
                    "{theme}, {etat} : un bouton"
                );
            } else if rang == 8 {
                mesurer(&format!("{etat}, à droite"), a_droite, 75.0);
            } else if rang != 6 || reglages == SEUL {
                mesurer(&format!("{etat}, à droite"), a_droite, des_assistants);
            }
            // Éteint, le pictogramme d'un absent ou d'un élément coupé ne se lit pas seul : le nom est à côté.
            if ![5, 7].contains(&rang) {
                mesurer(
                    &format!("{etat}, pictogramme"),
                    (x + 16, y + 16, x + 48, y + 48),
                    60.0,
                );
            }
        }
        for (quoi, zone) in [
            ("le titre", (16, 268, 60, 282)),
            ("la page ouverte", (42, 290, 120, 312)),
            ("son nombre", (180, 290, 200, 312)),
            ("une autre page", (42, 320, 120, 342)),
            ("son nombre à elle", (180, 320, 200, 342)),
        ] {
            mesurer(&format!("la barre, {quoi}"), zone, 75.0);
        }
        for (quoi, haut) in [("Projets", 293), ("Jeux", 323)] {
            mesurer(
                &format!("la tuile de {quoi}"),
                (17, haut, 31, haut + 14),
                60.0,
            );
        }
    }
}

/// Éteint, « Claude Code » prend sur une fiche choisie la couleur de ses autres textes.
#[test]
fn claude_code_eteint_se_lit_sur_une_fiche_choisie() {
    let essai = Essai::nouveau();
    let (x, y) = (PREMIERE.0 + PAS.0, PREMIERE.1 + PAS.1);
    let choisie = format!("{{ clic = [{}.0, {}.0] }}", x + 150, y + 20);
    let gestes = FICHES.replace(r#"{ choisir = "t/deux" }"#, &choisie);
    let scenario = essai.scenario_de("muette", LARGE, &format!("{SEUL}{gestes}"));
    for theme in ["sombre", "clair"] {
        let options = ["--theme", theme, "--echelle", "2"];
        let rendu = essai.rendre(&scenario, "muette.png", &options);
        rendu.reussi();
        let image = Image::lire(&rendu.image);
        for (ou, gauche, droite) in [
            ("son état", x + 12, x + 80),
            ("le bouton", x + LARGEUR - 72, x + LARGEUR - 14),
        ] {
            let zone = (gauche * 2, (y + 68) * 2, droite * 2, (y + 88) * 2);
            let lu = lc_du_texte(&image, zone);
            assert!(lu >= 75.0, "{theme}, {ou} : Lc {lu:.1}");
        }
    }
}

/// Une page de 200 projets, `p001` à `p200`, dans la plus petite fenêtre : une fiche par rangée.
fn deux_cents(essai: &Essai, gestes: &str) -> (Image, String) {
    let projets = (1..=200)
        .map(|n| format!("\"p{n:03}/\""))
        .collect::<Vec<_>>();
    let projets = projets.join(", ");
    let contenu = format!(
        "fichiers = [{projets}]\npages = {{ projets = [{projets}] }}\n\
         session = [{{ rangees = [{{ onglets = [{{ page = \"projets\" }}], actif = 0 }}] }}]\n\
         gestes = [{gestes}]"
    );
    let scenario = essai.scenario_de("cent", (640, 480), &contenu);
    let rendu = essai.rendre(&scenario, "cent.png", &[]);
    rendu.reussi();
    let debut = rendu.journal.rfind("Rendu de ").unwrap();
    (Image::lire(&rendu.image), rendu.journal[debut..].to_owned())
}

/// Chaque assistant lancé, et son dossier.
fn lances(journal: &str) -> Vec<(&str, &str)> {
    (journal.lines())
        .filter_map(|l| l.split_once("Lancement fictif, rien n'est lancé : "))
        .map(|(_, quoi)| quoi.split_once('(').unwrap())
        .map(|(nom, chemin)| {
            let chemin = chemin.trim_end_matches("\")");
            (nom, chemin.rsplit('\\').next().unwrap())
        })
        .collect()
}

#[test]
fn chaque_assistant_vise_la_fiche_sous_le_pointeur() {
    let essai = Essai::nouveau();
    // Dix fiches plus bas : la onzième est en haut de la liste.
    let defiler = "{ molette = [300.0, 300.0, -1040.0] }";
    let bouton = "[500.0, 173.0]";
    let clic = format!("{{ clic = {bouton} }}");
    let codex = "{ clic = [585.0, 173.0] }";
    let a = |gestes: &[&str]| deux_cents(&essai, &gestes.join(", "));
    let (cliquee, journal) = a(&[defiler, &clic]);
    assert_eq!(lances(&journal), [("ClaudeCode", "p011")]);
    // Rien d'autre n'a bougé : ni choix, ni ouverture.
    assert!(journal.contains("Onglet 1 (montré) : page Projets"));
    let (survolee, _) = a(&[defiler, &format!("{{ survol = {bouton} }}")]);
    assert!(
        cliquee.pixels == survolee.pixels,
        "la fiche a suivi le clic"
    );
    // Deux clics font deux demandes, et n'ouvrent toujours pas la fiche.
    for (bouton, nom) in [(&clic[..], "ClaudeCode"), (codex, "Codex")] {
        let (_, journal) = a(&[defiler, bouton, bouton]);
        assert_eq!(lances(&journal), [(nom, "p011"); 2]);
        assert!(journal.contains("Onglet 1 (montré) : page Projets"));
    }
    let (_, journal) = a(&[defiler, &clic, codex]);
    assert_eq!(
        lances(&journal),
        [("ClaudeCode", "p011"), ("Codex", "p011")]
    );
    assert!(journal.contains("Onglet 1 (montré) : page Projets"));
    // Une fiche au-dessus d'elle retirée : la suivante a pris sa place.
    let retirer = r#"{ choisir = "p002" }, { touche = "Suppr" }"#;
    let remonter = "{ molette = [300.0, 300.0, 9000.0] }";
    let (_, journal) = a(&[retirer, remonter, defiler, &clic]);
    assert_eq!(lances(&journal), [("ClaudeCode", "p012")]);
    // Filtrée, sous la rangée des filtres (40 px) : p150 est la première.
    let filtrer = r#"{ touche = "f", ctrl = true }, { saisie = "p15" }, { attendre = 300 }"#;
    let (_, journal) = a(&[defiler, filtrer, "{ clic = [585.0, 213.0] }"]);
    assert_eq!(lances(&journal), [("Codex", "p150")]);
}
