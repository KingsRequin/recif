//! Le choix de l'utilisateur, page de réglages de Récif : quelle entrée se montre.

use recif_core::assistants::Assistant;

/// Dans le doute (un registre qui ne se lit pas), l'entrée se montre : la porte dira ce qui ne va pas.
pub fn montre(assistant: Assistant) -> bool {
    #[cfg(test)]
    if let Some(montre) = crate::essais::choix_de_l_essai(assistant) {
        return montre;
    }
    let registre = recif_lien::reglages::registre();
    registre.is_none_or(|registre| {
        let reglages = recif_lien::reglages::Reglages(&registre);
        reglages.montre(assistant).unwrap_or(true)
    })
}
