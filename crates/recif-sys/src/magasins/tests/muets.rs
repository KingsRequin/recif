//! Des disques qui se taisent, et des fichiers qui ne se lisent pas : rien n'en part, et rien d'autre ne l'attend.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Instant;

use recif_core::magasins::releve::{Inconnu, Releve};
use recif_core::magasins::{Magasin, Presence};

use super::super::registre::Partie;
use super::super::{Cause, Ecart, Resultat};
use super::banc::{Banc, GARDE_FOU, PANIQUE};
use super::jeux;
use crate::essais::jonction;

use Presence::{PasSue, Presente, Retenue};

/// Deux bibliothèques, un jeu d'Ubisoft sur `d`, et un jeu de `c` qui est un lien vers `z`.
fn deux_disques() -> Banc {
    let mut banc = Banc::nouveau();
    banc.steam(&["c", "d"]);
    banc.jeu_de_steam("c", "10", "Phare");
    banc.jeu_de_steam("d", "20", "Rivage");
    banc.manifeste("c", "11", "Lie");
    banc.dossier("z/Lie");
    jonction(
        &banc.chemin("c/Steam/steamapps/common/Lie"),
        &banc.chemin("z/Lie"),
    );
    banc.ubisoft("30", "Marée haute", "d/Ubi/Maree");
    banc.dossier("d/Ubi/Maree");
    banc
}

#[test]
fn un_disque_muet_ne_retient_que_ses_jeux() {
    let banc = deux_disques();
    let avant = Releve::default().suivi_de(banc.chercher().trouvaille);
    assert!(avant.complet);
    assert_eq!(avant.jeux.len(), 4);
    banc.faire_taire("d");
    let resultat = banc.chercher();
    // Le registre nomme encore celui d'Ubisoft ; ceux de la bibliothèque, plus rien.
    assert_eq!(
        jeux(&resultat),
        [
            ("Jeu 10", Presente),
            ("Jeu 11", Presente),
            ("Marée haute", PasSue)
        ]
    );
    let inconnus = [
        (Magasin::Steam, "d/Steam/steamapps/common"),
        (Magasin::Xbox, "d"),
    ];
    let mut lus = resultat.trouvaille.inconnus.clone();
    lus.sort_by_key(|inconnu| inconnu.magasin);
    let attendus = inconnus.map(|(magasin, sous)| Inconnu {
        magasin,
        sous: Some(banc.chemin(sous)),
    });
    assert_eq!(lus, attendus);
    let releve = avant.suivi_de(resultat.trouvaille);
    let presences = releve.jeux.iter().map(|r| (r.jeu.nom.as_str(), r.presence));
    assert_eq!(
        presences.collect::<Vec<_>>(),
        [
            ("Jeu 10", Presente),
            ("Jeu 11", Presente),
            ("Jeu 20", Retenue),
            ("Marée haute", Retenue),
        ]
    );
    assert!(!releve.complet);
}

/// Un disque dort : les jeux des autres se montrent sans l'attendre, puis les siens arrivent.
#[test]
fn un_disque_qui_dort_ne_retient_pas_les_autres() {
    let banc = deux_disques();
    let entier = banc.chercher();
    banc.faire_taire("d");
    let mut premiers = Vec::new();
    let dernier = banc.chercher_apres(&Releve::default(), |premier| {
        premiers.push(premier);
        banc.lacher();
    });
    let [premier] = premiers.as_slice() else {
        panic!("{} premiers résultats", premiers.len());
    };
    assert_eq!(
        jeux(premier),
        [
            ("Jeu 10", Presente),
            ("Jeu 11", Presente),
            ("Marée haute", PasSue)
        ]
    );
    // Rien n'est encore perdu : le journal n'a rien à dire.
    assert_eq!(premier.ecarts, []);
    let du_disque = |i: &Inconnu| i.sous.as_ref().unwrap().starts_with(banc.chemin("d"));
    let inconnus = &premier.trouvaille.inconnus;
    assert!(inconnus.len() == 2 && inconnus.iter().all(du_disque));
    let releve = |resultat: &Resultat| {
        let releve = Releve::default().suivi_de(resultat.trouvaille.clone());
        (releve.jeux, releve.complet)
    };
    assert_eq!(releve(&dernier), releve(&entier));
    // Quand tous répondent, il n'y a qu'un résultat.
    banc.chercher_apres(&Releve::default(), |_| panic!("aucun disque ne tarde"));
}

/// Un manifeste reste illisible, et le jeu qu'il décrivait n'est plus là : son dossier seul le dit.
#[test]
fn un_jeu_retenu_s_en_va_avec_son_dossier() {
    let banc = deux_disques();
    let mut releve = Releve::default().suivi_de(banc.chercher().trouvaille);
    banc.refuser("d/Steam/steamapps/appmanifest_20.acf", 32);
    let mut chercher = || {
        let resultat = banc.chercher_apres(&releve, |_| {});
        releve = releve.suivi_de(resultat.trouvaille);
        let jeux = releve.jeux.iter();
        jeux.map(|r| (r.jeu.id.clone(), r.presence))
            .collect::<Vec<_>>()
    };
    let retenu = ("20".to_owned(), Retenue);
    assert!(chercher().contains(&retenu));
    std::fs::remove_dir(banc.chemin("d/Steam/steamapps/common/Rivage")).unwrap();
    let restent = chercher();
    assert_eq!(restent.len(), 3, "{restent:?}");
    assert!(restent.iter().all(|(id, _)| id != "20"));
}

/// Le temps de la recherche est passé : revoir un dossier ferait dire muet un disque qui répond.
#[test]
fn rien_ne_se_revoit_apres_la_fin_du_temps() {
    let mut banc = deux_disques();
    let avant = Releve::default().suivi_de(banc.chercher().trouvaille);
    banc.refuser("d/Steam/steamapps/appmanifest_20.acf", 32);
    std::fs::remove_dir(banc.chemin("d/Steam/steamapps/common/Rivage")).unwrap();
    let retenu = |resultat: Resultat| {
        let releve = avant.suivi_de(resultat.trouvaille);
        releve.jeux.iter().any(|r| r.jeu.id == "20")
    };
    banc.temps_passe = true;
    assert!(retenu(banc.chercher_apres(&avant, |_| {})), "pas revu");
    banc.temps_passe = false;
    assert!(!retenu(banc.chercher_apres(&avant, |_| {})));
}

/// Une lecture qui panique répond aussitôt, et le fil de son disque continue.
#[test]
fn une_lecture_qui_panique_ne_perd_que_la_sienne() {
    let banc = deux_disques();
    banc.refuser("d/Steam/steamapps", PANIQUE);
    let resultat = banc.chercher_apres(&Releve::default(), |_| panic!("rien ne tarde"));
    assert_eq!(
        jeux(&resultat),
        [
            ("Jeu 10", Presente),
            ("Jeu 11", Presente),
            ("Marée haute", Presente)
        ]
    );
    let panique = Ecart {
        magasin: Magasin::Steam,
        cause: Cause::Panique,
    };
    assert_eq!(resultat.ecarts, [panique]);
    assert_eq!(resultat.trouvaille.inconnus.len(), 1);
}

/// Un lien vers un disque muet ne bloque pas le disque où il est.
#[test]
fn un_lien_vers_un_disque_muet_ne_retient_que_son_jeu() {
    let banc = deux_disques();
    banc.faire_taire("z");
    assert_eq!(
        jeux(&banc.chercher()),
        [
            ("Jeu 10", Presente),
            ("Jeu 11", PasSue),
            ("Jeu 20", Presente),
            ("Marée haute", Presente),
        ]
    );
}

/// Un fil par recherche s'ajouterait aux autres, tous retenus par Windows.
#[test]
fn un_disque_reste_muet_n_est_plus_interroge_puis_revient() {
    let banc = deux_disques();
    banc.faire_taire("d");
    let premiere = banc.chercher();
    assert_eq!(banc.retenues(), 1);
    for _ in 0..5 {
        assert_eq!(jeux(&banc.chercher()), jeux(&premiere));
    }
    assert_eq!(banc.retenues(), 1);
    banc.reveiller();
    // Ce qu'on demandait encore au disque à son réveil ne se lit plus pour personne.
    assert_eq!(banc.retenues(), 1);
    assert_eq!(banc.chercher().trouvaille.jeux.len(), 4);
}

/// Le dossier de Steam est sur un disque muet : rien ne dit que ses jeux, ni leurs images, sont partis.
#[test]
fn steam_muet_garde_tous_ses_jeux() {
    let mut banc = deux_disques();
    let steam = banc.texte("z/Steam");
    let cle = r"Software\Valve\Steam";
    banc.cle(Partie::Utilisateur, cle, &[("SteamPath", &steam)]);
    banc.faire_taire("z");
    let resultat = banc.chercher();
    assert_eq!(jeux(&resultat), [("Marée haute", Presente)]);
    let tous = Inconnu {
        magasin: Magasin::Steam,
        sous: None,
    };
    assert!(resultat.trouvaille.inconnus.contains(&tous));
}

/// Un manifeste est un lien : il se lit sur le disque de sa cible, qui seul peut le retenir.
#[test]
fn un_manifeste_lie_se_lit_chez_sa_cible() {
    let banc = deux_disques();
    for (id, disque) in [("40", "d"), ("41", "z")] {
        let manifeste = format!("c/Steam/steamapps/appmanifest_{id}.acf");
        banc.jeu_de_steam("c", id, &format!("Lie{id}"));
        let cible = format!("{disque}/{id}.acf");
        banc.fichier(&cible, std::fs::read(banc.chemin(&manifeste)).unwrap());
        // Ce qu'un lien a lui-même ne se lit pas.
        banc.fichier(&manifeste, "lien");
        banc.lier(&manifeste, &cible);
    }
    let resultat = banc.chercher();
    assert_eq!(resultat.ecarts, []);
    assert_eq!(resultat.trouvaille.jeux.len(), 6);
    banc.faire_taire("z");
    let resultat = banc.chercher();
    assert_eq!(
        jeux(&resultat),
        [
            ("Jeu 10", Presente),
            ("Jeu 11", PasSue),
            ("Jeu 20", Presente),
            ("Jeu 40", Presente),
            ("Marée haute", Presente),
        ]
    );
    let perdu = Inconnu {
        magasin: Magasin::Steam,
        sous: Some(banc.chemin("c/Steam/steamapps/common")),
    };
    assert!(resultat.trouvaille.inconnus.contains(&perdu));
}

/// Le chemin entier est le lien : rien ne s'ajoute à sa cible.
#[test]
fn un_fichier_lie_s_ouvre() {
    let banc = Banc::nouveau();
    let description = "c/XboxGames/Ecume/Content/MicrosoftGame.config";
    banc.fichier(description, "lien");
    banc.fichier("d/ecume.config", Banc::description_xbox("Ecume"));
    banc.lier(description, "d/ecume.config");
    let resultat = banc.chercher();
    assert_eq!(resultat.ecarts, []);
    assert_eq!(jeux(&resultat), [("Ecume", Presente)]);
}

/// Ouvre ce fichier pour lui seul. Un antivirus peut le tenir encore, tout juste écrit.
fn tenir(fichier: &Path) -> File {
    let debut = Instant::now();
    loop {
        match OpenOptions::new().read(true).share_mode(0).open(fichier) {
            Ok(tenu) => return tenu,
            Err(e) => assert!(debut.elapsed() < GARDE_FOU, "{e}"),
        }
        std::thread::yield_now();
    }
}

/// Steam récrit son manifeste, un antivirus le tient : le jeu n'est pas parti pour autant.
#[test]
fn un_fichier_tenu_par_un_autre_programme_garde_ses_jeux() {
    let banc = deux_disques();
    let avant = Releve::default().suivi_de(banc.chercher().trouvaille);
    let verrou = tenir(&banc.chemin("d/Steam/steamapps/appmanifest_20.acf"));
    let resultat = banc.chercher();
    drop(verrou);
    let violation = Ecart {
        magasin: Magasin::Steam,
        cause: Cause::Windows(32),
    };
    assert_eq!(resultat.ecarts, [violation]);
    let releve = avant.suivi_de(resultat.trouvaille);
    let du_disque = releve.jeux.iter().find(|r| r.jeu.id == "20").unwrap();
    assert_eq!(du_disque.presence, Retenue);
    assert_eq!(releve.jeux.len(), 4);
}
