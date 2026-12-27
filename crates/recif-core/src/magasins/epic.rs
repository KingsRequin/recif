//! Epic : un fichier `.item` (du JSON) par installation, dans `Epic\EpicGamesLauncher\Data\Manifests`.

use serde_json::Value;

use super::chemins::{chemin_relatif, dossier_de_jeu, exe_du_dossier};
use super::{ArticleEpic, Jeu, Lancement, Magasin, Raison, TAILLE_MAX, champ, nom_lisible, texte};

/// Le jeu d'un fichier `.item`.
pub fn jeu(octets: &[u8]) -> Result<Jeu, Raison> {
    let texte = texte(octets, TAILLE_MAX)?;
    let manifeste: Value = serde_json::from_str(&texte).or(Err(Raison::Illisible))?;
    let lire = |nom: &str| manifeste.get(nom).and_then(Value::as_str);
    let exiger = |nom| champ(nom, lire(nom));

    let dossier = exiger("InstallLocation")?;
    let dossier = dossier_de_jeu(dossier).ok_or(Raison::Refuse("InstallLocation"))?;
    let espace = exiger("CatalogNamespace")?;
    let article = exiger("CatalogItemId")?;
    let application = exiger("AppName")?;
    if est_un_contenu(&manifeste, application) {
        return Err(Raison::Contenu);
    }
    if manifeste.get("bIsIncompleteInstall") == Some(&Value::Bool(true)) {
        return Err(Raison::PasInstalle);
    }
    let article =
        ArticleEpic::lire(espace, article, application).ok_or(Raison::Refuse("article"))?;
    Ok(Jeu {
        source: Magasin::Epic,
        id: article.to_string(),
        nom: nom_lisible(lire("DisplayName"), &dossier),
        programme: lire("LaunchExecutable")
            .and_then(chemin_relatif)
            .and_then(|programme| exe_du_dossier(dossier.join(programme), &dossier)),
        dossier,
        lancement: Lancement::Epic(article),
        // Aucun champ du manifeste ne le dit.
        a_mettre_a_jour: false,
    })
}

/// Vrai pour un contenu en plus : il partage le dossier de son jeu, et prendrait sa place. Un vrai jeu peut porter
/// `addons`, n'avoir aucun programme à lancer et nommer un autre jeu principal : `addons/launchable` tranche.
fn est_un_contenu(manifeste: &Value, application: &str) -> bool {
    let categories = manifeste.get("AppCategories").and_then(Value::as_array);
    let est_dans = |voulue: &str| {
        let mut categories = categories.into_iter().flatten().filter_map(Value::as_str);
        categories.any(|categorie| categorie.eq_ignore_ascii_case(voulue))
    };
    if est_dans("addons/launchable") {
        return false;
    }
    let rempli = |nom: &'static str| champ(nom, manifeste.get(nom).and_then(Value::as_str)).ok();
    let d_un_autre =
        rempli("MainGameAppName").is_some_and(|jeu| !jeu.eq_ignore_ascii_case(application));
    est_dans("addons") || d_un_autre && rempli("LaunchExecutable").is_none()
}

#[cfg(test)]
pub(super) mod tests;
