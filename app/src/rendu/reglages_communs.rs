//! Les réglages que partagent les rendus : des favoris et des rôles de disques inventés, les mêmes partout.

/// Une clé par ligne.
pub const COMMUNS: &str = include_str!("../../../outils/rendus/reglages/communs.toml");

/// `texte`, celui d'un scénario, précédé des réglages communs dont il ne parle pas ; tel quel s'il est mal écrit : c'est
/// alors ce que le scénario veut montrer.
pub fn completes(texte: &str) -> String {
    let Ok(siens) = texte.parse::<toml::Table>() else {
        return texte.to_owned();
    };
    let manque = |ligne: &&str| {
        let cle = ligne.split_once(" = ").map(|(cle, _)| cle);
        cle.is_some_and(|cle| !cle.starts_with('#') && !siens.contains_key(cle))
    };
    let communs = COMMUNS.lines().filter(manque);
    communs.chain([texte]).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use recif_core::reglages::fichier;

    use super::*;

    #[test]
    fn un_scenario_remplace_les_cles_qu_il_nomme() {
        let lire = |texte: &str| fichier::lire(Some(completes(texte).as_bytes())).0;
        let communs = lire("");
        assert_eq!(communs.favoris.last().unwrap().nom, "Projets");
        assert_eq!(communs.roles_disques[&'D'], "Projets");
        let siens = lire("favoris = []\n[roles_disques]\nD = 'Films'");
        assert!(siens.favoris.is_empty());
        assert_eq!(siens.roles_disques.len(), 1);
        assert_eq!(siens.dossier_demarrage, communs.dossier_demarrage);
        assert_eq!(completes("favoris = ["), "favoris = [");
    }
}
