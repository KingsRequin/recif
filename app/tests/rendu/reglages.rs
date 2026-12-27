//! La clé `reglages` d'un scénario : lue comme un `reglages.toml`, jamais écrite.

use super::*;

/// Une vraie fenêtre lirait celui-ci.
const DE_L_UTILISATEUR: &str = "# à moi\nvoir_caches = false\n";

#[test]
fn un_rendu_n_ecrit_rien() {
    let essai = Essai::nouveau();
    let recif = essai.dossier.path().join("donnees").join("Recif");
    let vrai = recif.join("reglages.toml");
    std::fs::create_dir_all(&recif).unwrap();
    std::fs::write(&vrai, DE_L_UTILISATEUR).unwrap();
    // Le même nom pour les trois : le dossier d'essai le porte, et l'image le montre.
    let rendre = |reglages: &str| {
        let contenu = format!("origine = true\n{reglages}{PHOTOS_ET_NOTES}gestes = [{DEPLIER}]");
        let scenario = essai.scenario("reglages", &contenu);
        let rendu = essai.rendre(&scenario, "reglages.png", &[]);
        rendu.reussi();
        assert_eq!(std::fs::read_to_string(&vrai).unwrap(), DE_L_UTILISATEUR);
        let noms = std::fs::read_dir(&recif).unwrap();
        let noms = noms.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut autres: Vec<_> = noms.filter(|n| !n.ends_with(".log")).collect();
        autres.sort();
        assert_eq!(autres, ["reglages.toml"]);
        Image::lire(&rendu.image)
    };
    let sans = rendre("");
    // Une valeur fausse n'emporte pas les autres.
    let avec = rendre(
        "reglages = \"\"\"\ntheme = 'mauve'\n[[favoris]]\nnom = 'Neuf'\nchemin = 'D:/neuf'\n\"\"\"\n",
    );
    assert!(sans.pixels != avec.pixels, "ses favoris se montrent");
    let abime = rendre("reglages = \"theme = \"\n");
    assert!(sans.pixels == abime.pixels, "tout est d'origine");
}
