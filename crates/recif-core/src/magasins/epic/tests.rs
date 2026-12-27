use serde_json::{Value, json};

use super::super::tests::{tronque_partout, utf16};
use super::super::{ArticleEpic, Lancement, Magasin, TAILLE_MAX};
use super::*;

pub(in super::super) const MANIFESTE: &str = r#"{
	"FormatVersion": 0,
	"bIsIncompleteInstall": false,
	"LaunchExecutable": "Rivage/Binaries/Rivage.exe",
	"AppCategories": [ "public", "games", "applications" ],
	"DisplayName": "Rivage 3 — Édition d'été",
	"InstallLocation": "D:\\Jeux\\Epic/Rivage",
	"CatalogNamespace": "0a1b2c",
	"CatalogItemId": "3d4e5f",
	"AppName": "Corail",
	"MainGameAppName": "Corail"
}
"#;

/// Le manifeste où ces champs ont ces valeurs ; `Null` ôte le champ.
fn avec(champs: Value) -> Result<Jeu, Raison> {
    let mut manifeste: Value = serde_json::from_str(MANIFESTE).unwrap();
    let objet = manifeste.as_object_mut().unwrap();
    for (champ, valeur) in champs.as_object().unwrap() {
        if valeur.is_null() {
            objet.remove(champ);
        } else {
            objet.insert(champ.clone(), valeur.clone());
        }
    }
    jeu(manifeste.to_string().as_bytes())
}

#[test]
fn un_jeu_installe() {
    let article = ArticleEpic::lire("0a1b2c", "3d4e5f", "Corail").unwrap();
    assert_eq!(
        jeu(MANIFESTE.as_bytes()),
        Ok(Jeu {
            source: Magasin::Epic,
            id: "0a1b2c:3d4e5f:Corail".into(),
            nom: "Rivage 3 — Édition d'été".into(),
            dossier: r"D:\Jeux\Epic\Rivage".into(),
            lancement: Lancement::Epic(article),
            programme: Some(r"D:\Jeux\Epic\Rivage\Rivage\Binaries\Rivage.exe".into()),
            a_mettre_a_jour: false,
        })
    );
}

/// Un contenu en plus partage le dossier de son jeu, et le ferait passer pour lui. Mais un jeu bien réel porte
/// `addons` avec `addons/launchable`, sans programme à lancer et sous un autre nom de jeu principal.
#[test]
fn un_contenu_en_plus_s_ecarte_sauf_s_il_se_lance() {
    let contenu = Err(Raison::Contenu);
    assert_eq!(
        avec(json!({ "AppCategories": ["public", "addons"] })),
        contenu
    );
    assert_eq!(avec(json!({ "AppCategories": ["Addons"] })), contenu);
    let lancable = json!({
        "AppCategories": ["addons", "addons/launchable"],
        "LaunchExecutable": "",
        "MainGameAppName": "Autre",
    });
    assert!(avec(lancable).is_ok());
    // Rien à lancer, et d'un autre jeu.
    let cache = json!({
        "AppCategories": ["hidden"], "LaunchExecutable": "", "MainGameAppName": "Autre",
    });
    assert_eq!(avec(cache), contenu);
    // L'un sans l'autre ne suffit pas.
    assert!(avec(json!({ "LaunchExecutable": "" })).is_ok());
    assert!(avec(json!({ "MainGameAppName": "Autre" })).is_ok());
}

/// Il ne sert qu'à l'icône : douteux, il manque, et le jeu reste.
#[test]
fn un_programme_douteux_laisse_le_jeu_sans_icone() {
    for programme in ["", r"..\autre.exe", r"C:\Windows\autre.exe", "lance.bat"] {
        let lu = avec(json!({ "LaunchExecutable": programme })).unwrap();
        assert_eq!(lu.programme, None, "{programme}");
    }
}

#[test]
fn une_installation_inachevee_s_ecarte() {
    let lu = avec(json!({ "bIsIncompleteInstall": true }));
    assert_eq!(lu, Err(Raison::PasInstalle));
}

#[test]
fn un_champ_absent_ou_refuse() {
    for champ in [
        "InstallLocation",
        "CatalogNamespace",
        "CatalogItemId",
        "AppName",
    ] {
        for vide in [Value::Null, json!(""), json!(12), json!(["x"])] {
            assert_eq!(avec(json!({ champ: vide })), Err(Raison::Manque(champ)));
        }
    }
    for champ in ["CatalogNamespace", "CatalogItemId", "AppName"] {
        for hostile in [
            "a b",
            "a\"",
            "a&action=install",
            "a/b",
            "a%3Ab",
            "a:b",
            "a\nb",
        ] {
            let lu = avec(json!({ champ: hostile }));
            assert_eq!(lu, Err(Raison::Refuse("article")), "{champ} {hostile}");
        }
    }
    for hostile in [
        "Rivage",
        r"D:\Jeux\..\Windows",
        r"\\serveur\Rivage",
        r"\\?\D:\Rivage",
        "D:/",
    ] {
        let lu = avec(json!({ "InstallLocation": hostile }));
        assert_eq!(lu, Err(Raison::Refuse("InstallLocation")), "{hostile}");
    }
    // Le reste peut manquer, ou changer de forme.
    let minimal = json!({
        "DisplayName": null, "AppCategories": null, "LaunchExecutable": null,
        "MainGameAppName": null, "bIsIncompleteInstall": "non", "Inconnu": { "a": [1, null] },
    });
    assert_eq!(avec(minimal).unwrap().nom, "Rivage");
}

#[test]
fn un_fichier_abime_n_est_pas_un_jeu() {
    let profond = "[".repeat(200_000);
    for texte in ["", "[]", "null", "{", "\0\0", &profond] {
        assert!(jeu(texte.as_bytes()).is_err(), "{texte:.20}");
    }
    let gros = " ".repeat(TAILLE_MAX + 1);
    assert_eq!(jeu(gros.as_bytes()), Err(Raison::TropGros));
}

#[test]
fn un_manifeste_coupe_n_importe_ou() {
    tronque_partout(MANIFESTE.as_bytes(), jeu);
    tronque_partout(&utf16(MANIFESTE), jeu);
    let avec_bom = [b"\xEF\xBB\xBF", MANIFESTE.as_bytes()].concat();
    tronque_partout(&avec_bom, jeu);
}
