use super::super::chemins::chemin_entier;
use super::super::{
    ArticleEpic, ContenuEa, Galaxy, Lancement, LogicielXbox, Numero, NumeroSteam, ProgrammeGog,
};
use super::fichier::analyser;
use super::*;

/// Un jeu de Steam, dans ce dossier.
fn de_steam(id: &str, dossier: &str) -> Jeu {
    Jeu {
        source: Magasin::Steam,
        id: id.into(),
        nom: format!("Phare {id}"),
        dossier: dossier.into(),
        lancement: Lancement::Steam(NumeroSteam::lire(id).unwrap()),
        programme: None,
        a_mettre_a_jour: false,
    }
}

fn trouve(jeu: Jeu, presence: Presence) -> JeuTrouve {
    JeuTrouve {
        jeu,
        presence,
        jaquette: Jaquette::Connue(None),
    }
}

/// Une recherche qui a tout su, et trouvé ces jeux.
fn complete(jeux: Vec<JeuTrouve>) -> Trouvaille {
    Trouvaille {
        jeux,
        heure: 1000,
        ..Trouvaille::default()
    }
}

fn dossiers(releve: &Releve) -> Vec<(&str, Presence)> {
    let jeux = releve.jeux.iter();
    jeux.map(|r| (r.jeu.dossier.to_str().unwrap(), r.presence))
        .collect()
}

/// Deux jeux présents, un sur `D:`, un sur `E:`.
fn d_avant() -> Releve {
    let mut un = trouve(de_steam("1", r"D:\S\steamapps\common\A"), Presente);
    un.jaquette = Jaquette::Connue(Some(r"C:\Steam\a.jpg".into()));
    let deux = trouve(de_steam("2", r"E:\S\steamapps\common\B"), Presente);
    Releve::default().suivi_de(complete(vec![un, deux]))
}

use Presence::{PasSue, Presente, Retenue};

#[test]
fn un_premier_releve_dit_ce_qui_est_la() {
    let releve = d_avant();
    assert!(releve.complet);
    assert_eq!(releve.heure, 1000);
    assert_eq!(
        dossiers(&releve),
        [
            (r"D:\S\steamapps\common\A", Presente),
            (r"E:\S\steamapps\common\B", Presente)
        ]
    );
    let jaquette = releve.jeux[0].jaquette.as_deref();
    assert_eq!(jaquette, Some(Path::new(r"C:\Steam\a.jpg")));
}

/// Le disque des jeux se tait : son magasin les nomme encore, ou n'a pas pu se lire.
#[test]
fn un_disque_muet_garde_ses_jeux_et_eux_seuls() {
    let avant = d_avant();
    let le_un = || trouve(de_steam("1", r"D:\S\steamapps\common\A"), PasSue);
    // Nommé, mais pas vérifié ; et `B`, parti d'un disque qui répond, s'en va.
    let releve = avant.suivi_de(complete(vec![le_un()]));
    assert_eq!(dossiers(&releve), [(r"D:\S\steamapps\common\A", Retenue)]);
    assert!(!releve.complet);
    // Même la bibliothèque n'a pas pu se lire.
    let releve = avant.suivi_de(Trouvaille {
        inconnus: vec![Inconnu {
            magasin: Magasin::Steam,
            sous: Some(r"d:\s".into()),
        }],
        ..complete(vec![])
    });
    assert_eq!(dossiers(&releve), [(r"D:\S\steamapps\common\A", Retenue)]);
    assert!(!releve.complet);
    // Retenu, il le reste tant que le disque se tait, puis redevient présent ou s'en va.
    let encore = releve.suivi_de(complete(vec![le_un()]));
    assert_eq!(dossiers(&encore), [(r"D:\S\steamapps\common\A", Retenue)]);
    let revenu = trouve(de_steam("1", r"D:\S\steamapps\common\A"), Presente);
    let revenu = encore.suivi_de(complete(vec![revenu]));
    assert_eq!(dossiers(&revenu), [(r"D:\S\steamapps\common\A", Presente)]);
    assert!(revenu.complet);
    assert!(encore.suivi_de(complete(vec![])).jeux.is_empty());
}

#[test]
fn un_magasin_muet_garde_tous_ses_jeux_mais_pas_ceux_d_un_autre() {
    let muet = |magasin| Trouvaille {
        inconnus: vec![Inconnu {
            magasin,
            sous: None,
        }],
        ..complete(vec![])
    };
    assert_eq!(d_avant().suivi_de(muet(Magasin::Steam)).jeux.len(), 2);
    assert_eq!(d_avant().suivi_de(muet(Magasin::Epic)).jeux.len(), 0);
}

/// Un magasin déclare des jeux qui ne sont plus là : le silence du disque ne les fait pas revenir.
#[test]
fn un_jeu_jamais_vu_n_est_pas_un_jeu_retenu() {
    let fantome = || trouve(de_steam("9", r"D:\Parti"), PasSue);
    let releve = d_avant().suivi_de(complete(vec![fantome()]));
    assert_eq!(dossiers(&releve), [(r"D:\Parti", PasSue)]);
    let releve = releve.suivi_de(complete(vec![fantome()]));
    assert_eq!(dossiers(&releve), [(r"D:\Parti", PasSue)]);
    // Le jeu a changé de dossier : le nouveau n'a jamais été vu.
    let ailleurs = trouve(de_steam("1", r"F:\Neuf"), PasSue);
    let releve = d_avant().suivi_de(complete(vec![ailleurs]));
    assert_eq!(dossiers(&releve), [(r"F:\Neuf", PasSue)]);
}

/// Un manifeste sur deux n'a pas pu se lire : on ne sait pas duquel, sauf pour le dossier qui a répondu.
#[test]
fn un_dossier_dit_absent_ne_se_retient_pas() {
    let releve = d_avant().suivi_de(Trouvaille {
        inconnus: vec![Inconnu {
            magasin: Magasin::Steam,
            sous: None,
        }],
        absents: vec![r"d:\s\STEAMAPPS\common\A".into()],
        ..complete(vec![])
    });
    assert_eq!(dossiers(&releve), [(r"E:\S\steamapps\common\B", Retenue)]);
}

#[test]
fn un_jeu_retenu_laisse_sa_place_a_son_nouvel_exemplaire() {
    let releve = d_avant().suivi_de(Trouvaille {
        inconnus: vec![Inconnu {
            magasin: Magasin::Steam,
            sous: Some(r"D:\".into()),
        }],
        ..complete(vec![trouve(de_steam("1", r"F:\Neuf"), Presente)])
    });
    assert_eq!(dossiers(&releve), [(r"F:\Neuf", Presente)]);
}

/// Ce que le magasin vient de dire d'un jeu ou d'un dossier l'emporte sur ce qu'on en retenait, même moins sûr.
#[test]
fn un_jeu_retenu_ne_passe_pas_devant_ce_que_son_magasin_redit() {
    let steam_en_partie = |redit| Trouvaille {
        inconnus: vec![Inconnu {
            magasin: Magasin::Steam,
            sous: None,
        }],
        ..complete(vec![redit])
    };
    // Installé ailleurs, sur un disque qui se tait.
    let ailleurs = steam_en_partie(trouve(de_steam("1", r"F:\Neuf"), PasSue));
    assert!(
        d_avant()
            .a_revoir(&ailleurs)
            .iter()
            .all(|jeu| jeu.id == "2")
    );
    let releve = d_avant().suivi_de(ailleurs);
    assert_eq!(
        dossiers(&releve),
        [(r"F:\Neuf", PasSue), (r"E:\S\steamapps\common\B", Retenue)]
    );
    // Un autre jeu, dans le même dossier.
    let autre = steam_en_partie(trouve(de_steam("9", r"D:\S\steamapps\common\A"), PasSue));
    let releve = d_avant().suivi_de(autre);
    let ids: Vec<&str> = releve.jeux.iter().map(|r| r.jeu.id.as_str()).collect();
    assert_eq!(ids, ["2", "9"]);
}

#[test]
fn une_jaquette_pas_sue_garde_la_precedente() {
    let relu = |jaquette| {
        let jeu = de_steam("1", r"D:\S\steamapps\common\A");
        let trouve = JeuTrouve {
            jaquette,
            ..trouve(jeu, Presente)
        };
        d_avant().suivi_de(complete(vec![trouve]))
    };
    let garde = relu(Jaquette::PasSue);
    assert_eq!(garde.jeux[0].jaquette, Some(r"C:\Steam\a.jpg".into()));
    assert!(!garde.complet);
    let partie = relu(Jaquette::Connue(None));
    assert_eq!(partie.jeux[0].jaquette, None);
}

/// Deux relevés des mêmes jeux sont égaux, quel que soit le disque qui a répondu le premier, même si un jeu est
/// dans deux dossiers, ou un dossier à deux jeux.
#[test]
fn l_ordre_d_arrivee_ne_compte_pas() {
    let places = [
        ("3", "3"),
        ("1", "1"),
        ("2", "2"),
        ("1", "Copie"),
        ("4", "2"),
    ];
    let jeux = || places.map(|(id, d)| trouve(de_steam(id, &format!(r"D:\J\{d}")), Presente));
    let endroit = Releve::default().suivi_de(complete(jeux().into_iter().collect()));
    let envers = Releve::default().suivi_de(complete(jeux().into_iter().rev().collect()));
    assert_eq!(endroit, envers);
}

/// Le premier magasin n'a pas pu redire le jeu, le second oui : son dossier est bien là.
#[test]
fn un_dossier_a_deux_magasins_a_la_meilleure_presence() {
    let dossier = r"D:\S\steamapps\common\A";
    let d_ubisoft = |presence| {
        let jeu = Jeu {
            source: Magasin::Ubisoft,
            lancement: Lancement::Ubisoft(Numero::lire("30").unwrap()),
            ..de_steam("30", r"d:\s\STEAMAPPS\common\A\")
        };
        trouve(jeu, presence)
    };
    let steam_muet = |jeux| Trouvaille {
        inconnus: vec![Inconnu {
            magasin: Magasin::Steam,
            sous: Some(r"D:\S".into()),
        }],
        ..complete(jeux)
    };
    let releve = d_avant().suivi_de(steam_muet(vec![d_ubisoft(Presente)]));
    assert_eq!(dossiers(&releve), [(dossier, Presente)]);
    assert_eq!(releve.jeux[0].jeu.source, Magasin::Steam);
    let releve = d_avant().suivi_de(steam_muet(vec![d_ubisoft(PasSue)]));
    assert_eq!(dossiers(&releve), [(dossier, Retenue)]);
}

/// Un fichier du magasin reste illisible : seuls leurs dossiers diront si ces jeux sont partis.
#[test]
fn un_jeu_que_son_magasin_ne_redit_pas_est_a_revoir() {
    let a_revoir = |trouvaille: &Trouvaille| {
        let jeux = d_avant().a_revoir(trouvaille).into_iter();
        jeux.map(|jeu| jeu.id).collect::<Vec<_>>()
    };
    assert!(a_revoir(&complete(vec![])).is_empty(), "ils sont partis");
    let mut trouvaille = complete(vec![]);
    trouvaille.inconnus.push(Inconnu {
        magasin: Magasin::Steam,
        sous: None,
    });
    assert_eq!(a_revoir(&trouvaille), ["1", "2"]);
    trouvaille.absents = vec![r"D:\S\steamapps\common\A".into()];
    assert_eq!(a_revoir(&trouvaille), ["2"]);
    let redit = trouve(de_steam("2", r"E:\S\steamapps\common\B"), PasSue);
    trouvaille.jeux = vec![redit];
    assert!(a_revoir(&trouvaille).is_empty(), "déjà demandé");
}

/// Un relevé où chaque façon de lancer paraît.
fn de_tous_les_magasins() -> Releve {
    let dossier = Path::new(r"D:\Jeux\Le Phare d'été™");
    let galaxy = r"C:\GOG\GalaxyClient.exe";
    let numero = Numero::lire("77").unwrap();
    let programme = dossier.join(r"bin\phare.exe");
    let programme = programme.to_str().unwrap();
    let lancements = [
        (
            Magasin::Steam,
            Lancement::Steam(NumeroSteam::lire("990010").unwrap()),
        ),
        (
            Magasin::Epic,
            Lancement::Epic(ArticleEpic::lire("0a1b", "2c-3d", "Corail.x").unwrap()),
        ),
        (
            Magasin::Xbox,
            Lancement::Xbox(LogicielXbox::lire("Studio.Le-Phare", "CN=Studio", "Jeu").unwrap()),
        ),
        (
            Magasin::Gog,
            Lancement::Gog(ProgrammeGog::lire(programme, dossier).unwrap()),
        ),
        (
            Magasin::Gog,
            Lancement::Galaxy(Galaxy::lire(galaxy, numero, dossier.to_str().unwrap()).unwrap()),
        ),
        (
            Magasin::Ea,
            Lancement::Ea(ContenuEa::lire("OFB-EAST:1234").unwrap()),
        ),
        (Magasin::Ubisoft, Lancement::Ubisoft(numero)),
    ];
    let jeux = lancements
        .into_iter()
        .zip([Presente, Retenue, PasSue].into_iter().cycle());
    let jeux = jeux
        .enumerate()
        .map(|(rang, ((source, lancement), presence))| JeuReleve {
            jeu: Jeu {
                source,
                id: lancement.id().unwrap_or_else(|| "40".into()),
                nom: "Le Phare d'été™ : « l'Île »".into(),
                dossier: dossier.into(),
                lancement,
                programme: (rang % 2 == 0).then(|| programme.into()),
                a_mettre_a_jour: rang % 3 == 0,
            },
            presence,
            jaquette: (rang == 0).then(|| r"C:\Steam\Phare é.jpg".into()),
        });
    Releve {
        jeux: jeux.collect(),
        complet: false,
        heure: 1_766_600_000,
    }
}

#[test]
fn un_releve_ecrit_se_relit() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("jeux.json");
    let releve = de_tous_les_magasins();
    crate::stockage::ecrire_json(&chemin, &releve).unwrap();
    assert_eq!(lire(&chemin), releve);
}

/// Le dossier d'un jeu de Xbox vient du disque, où un nom n'est pas toujours de l'Unicode.
#[cfg(windows)]
#[test]
fn un_dossier_au_nom_casse_se_relit() {
    use std::os::windows::ffi::OsStringExt;
    let unites = r"D:\Jeux\".encode_utf16().chain([0xD800, 0x41]);
    let casse = std::ffi::OsString::from_wide(&unites.collect::<Vec<u16>>());
    let mut releve = de_tous_les_magasins();
    releve.jeux.truncate(1);
    releve.jeux[0].jeu.programme = None;
    releve.jeux[0].jeu.dossier = casse.into();
    let texte = serde_json::to_vec(&releve).unwrap();
    assert_eq!(analyser(&texte), Some(releve));
}

/// Il se refait : rien n'est mis de côté.
#[test]
fn un_fichier_absent_ou_abime_est_un_releve_vide_sans_copie() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("jeux.json");
    assert_eq!(lire(&chemin), Releve::default());
    let entier = serde_json::to_string(&de_tous_les_magasins()).unwrap();
    let plus_recent = entier.replace("\"version\":1", "\"version\":2");
    assert_ne!(plus_recent, entier);
    let coupe = &entier[..entier.len() / 2];
    for abime in ["", "{}", "[1]", "\0\0\0", coupe, &plus_recent] {
        std::fs::write(&chemin, abime).unwrap();
        assert_eq!(lire(&chemin), Releve::default(), "{abime:.40}");
        let fichiers = std::fs::read_dir(dossier.path()).unwrap().count();
        assert_eq!(fichiers, 1);
        assert_eq!(std::fs::read_to_string(&chemin).unwrap(), abime);
    }
}

/// N'importe quel programme peut écrire ce fichier : un lancement s'y vérifie comme chez son magasin.
#[test]
fn un_jeu_douteux_du_fichier_s_ecarte_seul() {
    let entier = serde_json::to_string(&de_tous_les_magasins()).unwrap();
    let nombre = de_tous_les_magasins().jeux.len();
    for (ancien, hostile) in [
        ("\"990010\"", "\"9500000000000000000\""),
        ("\"990010\"", "\"99&x\""),
        ("\"2c-3d\"", "\"a?b\""),
        ("\"Studio.Le-Phare_", "\"Studio!Le-Phare_"),
        ("\"Studio.Le-Phare_", "\"Studio.Le-Phare_u"),
        ("GalaxyClient.exe", "autre.exe"),
        ("OFB-EAST:1234", "1&x=2"),
        // Le numéro d'un jeu de GOG lancé par son programme.
        ("\"id\":\"40\"", "\"id\":\"4x\""),
        ("\"id\":\"40\",", ""),
    ] {
        assert!(entier.contains(ancien), "{ancien}");
        let lu = analyser(entier.replacen(ancien, hostile, 1).as_bytes()).unwrap();
        assert_eq!(lu.jeux.len(), nombre - 1, "{hostile}");
    }
    for hostile in [
        r"D:\\Jeux\\..\\x",
        r"\\\\serveur\\p\\x",
        "x",
        r"\\\\?\\D:\\x",
    ] {
        let douteux = entier.replace(r"D:\\Jeux\\Le Phare d'été™", hostile);
        assert_ne!(douteux, entier);
        assert!(
            analyser(douteux.as_bytes()).unwrap().jeux.is_empty(),
            "{hostile}"
        );
    }
    assert!(chemin_entier(r"D:\Jeux\Le Phare d'été™").is_some());
}

/// Aucun jeu n'est à la racine d'un disque : la fiche parlerait du disque entier.
#[test]
fn la_racine_d_un_disque_n_est_pas_un_dossier_de_jeu() {
    let mut releve = de_tous_les_magasins();
    releve.jeux.truncate(2);
    releve.jeux[0].jeu.dossier = r"D:\".into();
    let lu = analyser(&serde_json::to_vec(&releve).unwrap()).unwrap();
    assert_eq!(lu.jeux.len(), 1);
}

/// Deux jeux au même identifiant n'en feraient plus qu'un : il vient de ce qui lance le jeu.
#[test]
fn l_identifiant_relu_est_celui_du_lancement() {
    let mut releve = de_tous_les_magasins();
    for releve in &mut releve.jeux {
        releve.jeu.id = "7".into();
    }
    let ids = |releve: &Releve| {
        let jeux = releve.jeux.iter().map(|r| r.jeu.id.clone());
        jeux.collect::<Vec<_>>()
    };
    let relu = analyser(&serde_json::to_vec(&releve).unwrap()).unwrap();
    let mut attendus = ids(&de_tous_les_magasins());
    attendus[3] = "7".into();
    assert_eq!(ids(&relu), attendus);
}
