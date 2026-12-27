//! Le nom de l'instance unique, et celui de ses fichiers : sous un autre nom (`RECIF_INSTANCE`), un
//! Récif d'essai a son état et son journal, et ne touche pas à ceux de l'installé (R726).

/// Le nom de l'instance : mutex `Local\Recif-recif`, fenêtre de messages `Recif-recif`.
pub const NOM: &str = "recif";
/// La variable d'environnement qui donne à l'instance un autre nom : les essais de
/// `app/tests/essai_fenetre.rs` ont la leur, et ne parlent jamais à l'instance installée (R326).
const VARIABLE_NOM: &str = "RECIF_INSTANCE";

/// Le nom de l'instance unique : [`NOM`], ou celui que donne [`VARIABLE_NOM`] (R326).
pub fn nom_de_l_instance() -> String {
    nom_d_instance(std::env::var(VARIABLE_NOM).ok())
}

/// Le nom de l'instance d'après la valeur de [`VARIABLE_NOM`] : vide ou absente, [`NOM`].
fn nom_d_instance(variable: Option<String>) -> String {
    variable
        .filter(|nom| !nom.is_empty())
        .unwrap_or_else(|| NOM.to_owned())
}

/// L'état de l'instance `nom`, dans `%APPDATA%\Recif`.
pub fn fichier_de_l_etat(nom: &str) -> String {
    fichier_json("etat", nom)
}

/// Les réglages de l'instance `nom`, dans `%APPDATA%\Recif`.
pub fn fichier_des_reglages(nom: &str) -> String {
    match nom {
        NOM => "reglages.toml".to_owned(),
        autre => format!("reglages-{}.toml", sur(autre)),
    }
}

/// Les pages de l'instance `nom`, dans `%APPDATA%\Recif`.
pub fn fichier_des_pages(nom: &str) -> String {
    fichier_json("pages", nom)
}

/// Les étiquettes de l'instance `nom`, dans `%APPDATA%\Recif`.
pub fn fichier_des_etiquettes(nom: &str) -> String {
    fichier_json("etiquettes", nom)
}

/// Le dernier relevé des jeux de l'instance `nom`, dans `%APPDATA%\Recif`.
pub fn fichier_des_jeux(nom: &str) -> String {
    fichier_json("jeux", nom)
}

/// L'historique de l'instance `nom`, dans `%APPDATA%\Recif`.
pub fn fichier_des_recents(nom: &str) -> String {
    fichier_json("recents", nom)
}

/// Les archives en cours de l'instance `nom`, dans `%APPDATA%\Recif` : il n'existe que s'il y en a.
pub fn fichier_des_archives(nom: &str) -> String {
    fichier_json("archives", nom)
}

/// Les renommages en lot en route de l'instance `nom`, dans `%APPDATA%\Recif` : il n'existe que s'il y en a.
pub fn fichier_des_lots(nom: &str) -> String {
    fichier_json("lots", nom)
}

/// Le dossier des copies ouvertes de l'instance `nom`, dans `%LOCALAPPDATA%\Recif`.
pub fn dossier_des_copies(nom: &str) -> String {
    dossier("ailleurs", nom)
}

/// Celui des fichiers d'ailleurs que son aperçu a fait venir, à côté.
pub fn dossier_des_apercus(nom: &str) -> String {
    dossier("apercus", nom)
}

/// Celui de sa mise à jour, à côté.
pub fn dossier_de_la_mise_a_jour(nom: &str) -> String {
    dossier("maj", nom)
}

fn dossier(quoi: &str, nom: &str) -> String {
    match nom {
        NOM => quoi.to_owned(),
        autre => format!("{quoi}-{}", sur(autre)),
    }
}

fn fichier_json(quoi: &str, nom: &str) -> String {
    match nom {
        NOM => format!("{quoi}.json"),
        autre => format!("{quoi}-{}.json", sur(autre)),
    }
}

/// Le journal de l'instance `nom`, dans `%APPDATA%\Recif`.
pub fn fichier_du_journal(nom: &str) -> String {
    match nom {
        NOM => "recif.log".to_owned(),
        autre => format!("recif-instance-{}.log", sur(autre)),
    }
}

/// `nom`, tel qu'il entre dans un nom de fichier : tout ce qui n'est ni minuscule sans accent, ni
/// chiffre, ni tiret s'écrit `%XX`. Deux noms donnent deux textes, même sans la casse, que Windows
/// ignore pour les fichiers et pas pour les mutex.
fn sur(nom: &str) -> String {
    let octet = |o: u8| match o {
        b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' => char::from(o).to_string(),
        _ => format!("%{o:02X}"),
    };
    nom.bytes().map(octet).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn l_instance_change_de_nom_par_sa_variable() {
        // Sans elle, ou vide, c'est l'instance installée.
        assert_eq!(nom_d_instance(None), "recif");
        assert_eq!(nom_d_instance(Some(String::new())), "recif");
        assert_eq!(
            nom_d_instance(Some("essai-fenetre-12".into())),
            "essai-fenetre-12"
        );
    }

    #[test]
    fn l_instance_normale_garde_ses_fichiers() {
        assert_eq!(fichier_de_l_etat(NOM), "etat.json");
        assert_eq!(fichier_des_pages(NOM), "pages.json");
        assert_eq!(fichier_des_etiquettes(NOM), "etiquettes.json");
        assert_eq!(fichier_des_jeux(NOM), "jeux.json");
        assert_eq!(fichier_des_recents(NOM), "recents.json");
        assert_eq!(fichier_des_archives(NOM), "archives.json");
        assert_eq!(fichier_des_lots(NOM), "lots.json");
        assert_eq!(fichier_du_journal(NOM), "recif.log");
    }

    #[test]
    fn une_autre_instance_a_les_siens() {
        assert_eq!(fichier_de_l_etat("essai-12"), "etat-essai-12.json");
        assert_eq!(fichier_des_pages("essai-12"), "pages-essai-12.json");
        assert_eq!(
            fichier_des_etiquettes("essai-12"),
            "etiquettes-essai-12.json"
        );
        assert_eq!(fichier_des_jeux("essai-12"), "jeux-essai-12.json");
        assert_eq!(fichier_des_recents("essai-12"), "recents-essai-12.json");
        assert_eq!(fichier_des_archives("essai-12"), "archives-essai-12.json");
        assert_eq!(fichier_des_lots("essai-12"), "lots-essai-12.json");
        assert_eq!(
            fichier_du_journal("essai-12"),
            "recif-instance-essai-12.log"
        );
        // Celui de l'essai de fluidité, `recif-essai.log`, reste à lui.
        assert_eq!(fichier_du_journal("essai"), "recif-instance-essai.log");
    }

    #[test]
    fn une_instance_nommee_a_son_fichier() {
        assert_eq!(fichier_des_reglages(NOM), "reglages.toml");
        assert_eq!(fichier_des_reglages("essai-12"), "reglages-essai-12.toml");
        assert_eq!(fichier_des_reglages("Essai"), "reglages-%45ssai.toml");
    }

    #[test]
    fn son_nom_est_rendu_sur_et_deux_noms_font_deux_fichiers() {
        assert_eq!(fichier_de_l_etat(r"..\a:b"), "etat-%2E%2E%5Ca%3Ab.json");
        // Windows ne distingue pas la casse des fichiers, mais celle des mutex.
        let noms = ["a", "A", "%41", "é", "É", "a b", "a_b", "Recif", " "];
        let fichiers: HashSet<_> = noms
            .iter()
            .map(|n| fichier_de_l_etat(n).to_lowercase())
            .collect();
        assert_eq!(fichiers.len(), noms.len(), "{fichiers:?}");
        let sur = |c: char| c.is_ascii_alphanumeric() || "-_.%".contains(c);
        assert!(fichiers.iter().all(|f| f.chars().all(sur)), "{fichiers:?}");
    }
}
