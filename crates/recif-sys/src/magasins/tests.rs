//! Des magasins inventés. Aucun essai d'ici ne lit les vrais : voir `reels.rs`.

mod banc;
mod jaquettes;
mod muets;
mod reels;

use std::fs;

use recif_core::magasins::releve::Releve;
use recif_core::magasins::{Magasin, Presence, Raison, TAILLE_MAX};

use super::registre::Partie;
use super::{Cause, Ecart, Resultat};
use crate::essais::jonction;
use banc::{Banc, DESINSTALLER};

/// Le nom et la présence de chaque jeu, rangés.
fn jeux(resultat: &Resultat) -> Vec<(&str, Presence)> {
    let trouves = resultat.trouvaille.jeux.iter();
    let mut jeux: Vec<_> = trouves.map(|t| (t.jeu.nom.as_str(), t.presence)).collect();
    jeux.sort();
    jeux
}

use Presence::Presente;

#[test]
fn les_six_magasins() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c", "d"]);
    banc.jeu_de_steam("c", "10", "Phare");
    banc.jeu_de_steam("d", "20", "Rivage");
    banc.dossier("d/Epic/Corail");
    banc.epic("Corail Bleu", "d/Epic/Corail");
    banc.fichier(
        "d/XboxGames/Ecume/Content/MicrosoftGame.config",
        Banc::description_xbox("Ecume"),
    );
    // Un dossier qui n'est pas un jeu.
    banc.dossier("d/XboxGames/GameSave");
    banc.ubisoft("30", "Marée haute", "d/Ubi/MAREE");
    banc.dossier("d/Ubi/MAREE");
    let gog = banc.texte("d/GOG/Dune");
    banc.fichier("d/GOG/Dune/dune.exe", "");
    banc.cle(
        Partie::Machine32,
        r"SOFTWARE\GOG.com\Games\40",
        &[
            ("gameName", "Dune"),
            ("path", &gog),
            ("exe", &format!(r"{gog}\dune.exe")),
        ],
    );
    let ea = banc.texte("d/EA/Galet");
    banc.fichier(
        "d/EA/Galet/__Installer/installerdata.xml",
        "<a><contentIDs><contentID>50</contentID></contentIDs></a>",
    );
    banc.cle(
        Partie::Machine64,
        &format!(r"{DESINSTALLER}\{{galet}}"),
        &[
            ("DisplayName", "Galet"),
            ("Publisher", "Electronic Arts"),
            ("InstallLocation", &ea),
            ("DisplayIcon", &format!(r"{ea}\galet.exe,0")),
        ],
    );
    // L'appli d'EA elle-même, qui ne dit pas de dossier, n'est pas un jeu écarté.
    banc.cle(
        Partie::Machine32,
        &format!(r"{DESINSTALLER}\{{appli}}"),
        &[("Publisher", "Electronic Arts")],
    );
    let resultat = banc.chercher();
    assert_eq!(
        jeux(&resultat),
        [
            ("Corail Bleu", Presente),
            ("Dune", Presente),
            ("Ecume", Presente),
            ("Galet", Presente),
            ("Jeu 10", Presente),
            ("Jeu 20", Presente),
            ("Marée haute", Presente),
        ]
    );
    assert_eq!(resultat.ecarts, []);
    assert_eq!(resultat.trouvaille.inconnus, []);
    let programmes = resultat
        .trouvaille
        .jeux
        .iter()
        .filter_map(|t| t.jeu.programme.as_ref());
    assert_eq!(programmes.count(), 4);
}

#[test]
fn des_magasins_absents_ne_disent_rien() {
    let resultat = Banc::nouveau().chercher();
    assert_eq!(resultat, Resultat::default());
    assert!(Releve::default().suivi_de(resultat.trouvaille).complet);
}

/// Steam laisse sa clé, son dossier n'est plus là ; ou seul l'installeur 32 bits a écrit la sienne.
#[test]
fn steam_se_trouve_par_l_une_ou_l_autre_cle() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c"]);
    banc.jeu_de_steam("c", "10", "Phare");
    let steam = banc.texte("c/Steam");
    let machine = r"SOFTWARE\Valve\Steam";
    banc.cle(
        Partie::Utilisateur,
        r"Software\Valve\Steam",
        &[("SteamPath", "")],
    );
    banc.cle(Partie::Machine32, machine, &[("InstallPath", &steam)]);
    assert_eq!(jeux(&banc.chercher()), [("Jeu 10", Presente)]);
    fs::remove_dir_all(banc.chemin("c/Steam")).unwrap();
    assert_eq!(banc.chercher(), Resultat::default());
}

#[test]
fn un_jeu_dont_le_dossier_manque_n_en_est_pas_un() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c"]);
    banc.jeu_de_steam("c", "10", "Phare");
    banc.manifeste("c", "11", "Parti");
    // Un fichier n'est pas un dossier.
    banc.manifeste("c", "12", "Fichier");
    banc.fichier("c/Steam/steamapps/common/Fichier", "x");
    banc.ubisoft("30", "Parti Ailleurs", "d/Ubi/Parti");
    banc.dossier("d/Ubi/Parti");
    banc.ubisoft("31", "Disque Debranche", "x/Ubi/Jeu");
    let resultat = banc.chercher();
    assert_eq!(
        jeux(&resultat),
        [("Jeu 10", Presente), ("Parti Ailleurs", Presente)]
    );
    let mut absents = resultat.trouvaille.absents.clone();
    absents.sort();
    let attendus = [
        "c/Steam/steamapps/common/Fichier",
        "c/Steam/steamapps/common/Parti",
        "x/Ubi/Jeu",
    ];
    assert_eq!(absents, attendus.map(|relatif| banc.chemin(relatif)));
    assert_eq!(resultat.trouvaille.inconnus, []);
}

/// Déplacé d'un disque à l'autre, un jeu peut garder ses deux manifestes : le périmé ne fait pas taire l'autre.
#[test]
fn un_dossier_absent_ne_prend_la_place_de_personne() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c", "d"]);
    banc.manifeste("c", "10", "Phare");
    banc.jeu_de_steam("d", "10", "Phare");
    let releve = Releve::default().suivi_de(banc.chercher().trouvaille);
    let dossiers: Vec<_> = releve.jeux.iter().map(|r| r.jeu.dossier.clone()).collect();
    assert_eq!(dossiers, [banc.chemin("d/Steam/steamapps/common/Phare")]);
}

/// Le cas de Xbox : Windows dit le dossier là, mais c'est un lien dont la cible n'existe plus.
#[test]
fn un_lien_vers_une_cible_absente_n_est_pas_un_jeu() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c"]);
    for (id, lien, cible) in [("10", "Rompu", "d/Partie"), ("11", "Suivi", "d/Vraie")] {
        banc.jeu_de_steam("c", id, "Autre");
        banc.manifeste("c", id, lien);
        banc.dossier(cible);
        jonction(
            &banc.chemin(&format!("c/Steam/steamapps/common/{lien}")),
            &banc.chemin(cible),
        );
    }
    banc.fichier(
        "d/Contenu/MicrosoftGame.config",
        Banc::description_xbox("Ecume"),
    );
    banc.dossier("d/XboxGames/Ecume");
    jonction(
        &banc.chemin("d/XboxGames/Ecume/Content"),
        &banc.chemin("d/Contenu"),
    );
    assert_eq!(
        jeux(&banc.chercher()),
        [
            ("Ecume", Presente),
            ("Jeu 10", Presente),
            ("Jeu 11", Presente)
        ]
    );
    fs::remove_dir(banc.chemin("d/Partie")).unwrap();
    fs::remove_dir_all(banc.chemin("d/Contenu")).unwrap();
    let resultat = banc.chercher();
    assert_eq!(jeux(&resultat), [("Jeu 11", Presente)]);
    assert_eq!(resultat.trouvaille.inconnus, []);
}

/// Windows la refuse au bout de 63 liens.
#[test]
fn une_boucle_de_liens_n_est_pas_un_jeu() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c"]);
    banc.manifeste("c", "10", "A");
    banc.dossier("c/Steam/steamapps/common");
    let (a, b) = ("c/Steam/steamapps/common/A", "d/B");
    banc.dossier("d");
    jonction(&banc.chemin(a), &banc.chemin(b));
    jonction(&banc.chemin(b), &banc.chemin(a));
    let resultat = banc.chercher();
    assert_eq!(jeux(&resultat), []);
    assert_eq!(resultat.trouvaille.absents, [banc.chemin(a)]);
}

#[test]
fn un_disque_du_reseau_n_a_pas_de_jeux_de_xbox() {
    let banc = Banc::nouveau();
    let description = Banc::description_xbox("Ecume");
    banc.fichier(
        "reseau/XboxGames/Ecume/Content/MicrosoftGame.config",
        description,
    );
    assert_eq!(banc.chercher(), Resultat::default());
}

#[test]
fn un_fichier_abime_n_ecarte_que_lui() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c"]);
    banc.jeu_de_steam("c", "10", "Phare");
    banc.fichier("c/Steam/steamapps/appmanifest_11.acf", "\"AppState\" {");
    let manifestes = "c/ProgramData/Epic/EpicGamesLauncher/Data/Manifests";
    banc.fichier(
        &format!("{manifestes}/gros.item"),
        vec![b' '; TAILLE_MAX * 3],
    );
    banc.fichier(&format!("{manifestes}/lisez-moi.txt"), "x");
    banc.dossier("d/Epic/Corail");
    banc.epic("Corail", "d/Epic/Corail");
    let mut resultat = banc.chercher();
    assert_eq!(
        jeux(&resultat),
        [("Corail", Presente), ("Jeu 10", Presente)]
    );
    resultat.ecarts.sort_by_key(|ecart| ecart.magasin);
    let raison = |magasin, raison| Ecart {
        magasin,
        cause: Cause::Raison(raison),
    };
    assert_eq!(
        resultat.ecarts,
        [
            raison(Magasin::Steam, Raison::Illisible),
            raison(Magasin::Epic, Raison::TropGros),
        ]
    );
    assert_eq!(resultat.trouvaille.inconnus, []);
}

/// Un même magasin dit deux jeux dans un dossier : un seul se montrera, et l'écart se dit une fois. Deux magasins
/// qui se le partagent, ou un dossier absent, n'ont rien d'anormal.
#[test]
fn deux_jeux_d_un_magasin_dans_un_dossier_font_un_ecart() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c"]);
    let phare = "c/Steam/steamapps/common/Phare";
    banc.jeu_de_steam("c", "10", "Phare");
    banc.ubisoft("30", "Marée haute", phare);
    banc.ubisoft("31", "Ecume", "d/Parti");
    banc.ubisoft("32", "Dune", "d/Parti");
    assert_eq!(banc.chercher().ecarts, []);

    banc.manifeste("c", "11", "phare");
    banc.manifeste("c", "12", "Phare");
    let resultat = banc.chercher();
    let ecart = Ecart {
        magasin: Magasin::Steam,
        cause: Cause::Raison(Raison::MemeDossier),
    };
    assert_eq!(resultat.ecarts, [ecart]);
    let releve = Releve::default().suivi_de(resultat.trouvaille);
    assert_eq!(releve.jeux.len(), 1);
}

/// Une clé refusée n'est pas une clé absente : ses jeux restent, et le journal le dit, une fois par magasin.
#[test]
fn une_cle_refusee_garde_les_jeux_de_son_magasin() {
    let mut banc = Banc::nouveau();
    banc.steam(&["c"]);
    banc.jeu_de_steam("c", "10", "Phare");
    banc.ubisoft("30", "Marée haute", "d/Ubi/Maree");
    banc.dossier("d/Ubi/Maree");
    let avant = Releve::default().suivi_de(banc.chercher().trouvaille);
    assert_eq!(avant.jeux.len(), 2);
    let refusees = [
        (Partie::Utilisateur, r"SOFTWARE\Valve\Steam"),
        (Partie::Machine32, r"SOFTWARE\Ubisoft\Launcher\Installs"),
        (Partie::Machine32, r"SOFTWARE\GOG.com\Games\40"),
        (Partie::Machine64, DESINSTALLER),
    ];
    banc.cle(Partie::Machine32, r"SOFTWARE\GOG.com\Games\40", &[]);
    for (partie, cle) in refusees {
        banc.refuser_la_cle(partie, cle);
    }
    let resultat = banc.chercher();
    let refus = |magasin| Ecart {
        magasin,
        cause: Cause::Windows(5),
    };
    let attendus = [Magasin::Steam, Magasin::Gog, Magasin::Ea, Magasin::Ubisoft].map(refus);
    let des_refus = resultat.ecarts.iter().filter(|e| attendus.contains(e));
    assert_eq!(des_refus.count(), 4, "{:?}", resultat.ecarts);
    let releve = avant.suivi_de(resultat.trouvaille);
    let presences = releve.jeux.iter().map(|r| r.presence);
    assert_eq!(presences.collect::<Vec<_>>(), [Presence::Retenue; 2]);
}

#[test]
fn un_ecart_se_dit_sans_nommer_de_jeu() {
    let dit = |cause| {
        let magasin = Magasin::Epic;
        Ecart { magasin, cause }.to_string()
    };
    assert_eq!(dit(Cause::Muet), "Epic Games : le disque ne répond pas");
    assert_eq!(dit(Cause::Windows(32)), "Epic Games : erreur Windows 32");
    assert_eq!(
        dit(Cause::Raison(Raison::Illisible)),
        "Epic Games : fichier illisible"
    );
}
