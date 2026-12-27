//! Ce que valent les réglages que l'utilisateur n'a pas touchés (R3020) : les mêmes sur tous les PC. Le dossier de départ et les
//! favoris sont ses dossiers de Windows, où qu'ils soient ; ses disques n'ont que le nom que Windows leur donne.

use std::sync::OnceLock;

use super::Favori;

/// Les dossiers que Windows tient pour chaque utilisateur. Déplacés (par OneDrive, ou sur un autre disque), lui seul dit où
/// ils sont.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DossierDeWindows {
    Profil,
    Bureau,
    Telechargements,
    Documents,
    Images,
    Musique,
}

/// Les favoris, dans l'ordre : le dossier, son nom, son pictogramme, et où il est tant que rien n'a été demandé à Windows.
const FAVORIS: [(DossierDeWindows, &str, &str, &str); 5] = [
    (
        DossierDeWindows::Bureau,
        "Bureau",
        "monitor",
        r"%USERPROFILE%\Desktop",
    ),
    (
        DossierDeWindows::Telechargements,
        "Téléchargements",
        "download",
        r"%USERPROFILE%\Downloads",
    ),
    (
        DossierDeWindows::Documents,
        "Documents",
        "file-text",
        r"%USERPROFILE%\Documents",
    ),
    (
        DossierDeWindows::Images,
        "Images",
        "image",
        r"%USERPROFILE%\Pictures",
    ),
    (
        DossierDeWindows::Musique,
        "Musique",
        "audio-lines",
        r"%USERPROFILE%\Music",
    ),
];
const PROFIL: &str = "%USERPROFILE%";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Dossiers {
    pub depart: String,
    pub favoris: Vec<Favori>,
}

static DE_CE_PC: OnceLock<Dossiers> = OnceLock::new();

impl Dossiers {
    /// Ceux que `ou` donne. Un dossier que Windows ne donne pas n'est pas un favori.
    fn d_apres(ou: impl Fn(DossierDeWindows) -> Option<String>) -> Self {
        let favori = |(dossier, nom, picto, _): (_, &str, &str, _)| {
            Some(Favori::new(nom, &ou(dossier)?, picto))
        };
        Self {
            depart: ou(DossierDeWindows::Profil).unwrap_or_else(|| PROFIL.into()),
            favoris: FAVORIS.into_iter().filter_map(favori).collect(),
        }
    }

    /// Ceux de ce PC ; sans qu'il ait été interrogé (un essai, le rendu hors écran), ceux d'un profil ordinaire.
    pub(super) fn actuels() -> Self {
        DE_CE_PC.get().cloned().unwrap_or_else(|| {
            Self::d_apres(|voulu| {
                let sien = FAVORIS.iter().find(|(dossier, ..)| *dossier == voulu);
                Some(sien.map_or(PROFIL, |(.., chemin)| chemin).into())
            })
        })
    }
}

/// Retient où sont les dossiers de l'utilisateur, d'après `ou`. À faire avant de lire ses réglages : la première réponse vaut
/// jusqu'à la fin.
pub fn retenir_les_dossiers(ou: impl Fn(DossierDeWindows) -> Option<String>) {
    DE_CE_PC.get_or_init(|| Dossiers::d_apres(ou));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reglages::Reglages;
    use crate::reglages::fichier;

    fn favoris(r: &Reglages) -> Vec<(&str, &str, &str)> {
        (r.favoris.iter())
            .map(|f| (f.nom.as_str(), f.chemin.as_str(), f.picto.as_str()))
            .collect()
    }

    #[test]
    fn aucun_lecteur_ecrit_en_dur_dans_les_valeurs_d_origine() {
        let r = Reglages::default();
        let chemins = favoris(&r).into_iter().map(|(_, chemin, _)| chemin);
        for chemin in chemins.chain([r.dossier_demarrage.as_str()]) {
            assert!(chemin.starts_with("%USERPROFILE%"), "{chemin}");
        }
        assert!(r.roles_disques.is_empty() && r.couleurs_disques.is_empty());
        assert_eq!(fichier::lire(None).0, r);
        // Ni dans le code : un lecteur s'écrit d'une lettre, de « : » et d'une barre.
        let code = include_str!("origine.rs");
        let code = code.split("#[cfg(test)]").next().unwrap();
        assert!(!code.contains(r":\"));
    }

    #[test]
    fn les_favoris_d_origine_sont_ceux_de_windows() {
        assert_eq!(
            favoris(&Reglages::default()),
            [
                ("Bureau", r"%USERPROFILE%\Desktop", "monitor"),
                ("Téléchargements", r"%USERPROFILE%\Downloads", "download"),
                ("Documents", r"%USERPROFILE%\Documents", "file-text"),
                ("Images", r"%USERPROFILE%\Pictures", "image"),
                ("Musique", r"%USERPROFILE%\Music", "audio-lines"),
            ]
        );
    }

    #[test]
    fn windows_dit_ou_ils_sont_et_sans_reponse_pas_de_favori() {
        let dossiers = Dossiers::d_apres(|dossier| {
            Some(match dossier {
                DossierDeWindows::Profil => r"C:\Users\Moi".into(),
                DossierDeWindows::Bureau => r"C:\Users\Moi\OneDrive\Bureau".into(),
                DossierDeWindows::Musique => r"F:\Sons".into(),
                DossierDeWindows::Images => return None,
                autre => format!(r"C:\Users\Moi\{autre:?}"),
            })
        });
        assert_eq!(dossiers.depart, r"C:\Users\Moi");
        let montres: Vec<_> = (dossiers.favoris.iter())
            .map(|f| (f.nom.as_str(), f.chemin.as_str()))
            .collect();
        assert_eq!(
            montres,
            [
                ("Bureau", r"C:\Users\Moi\OneDrive\Bureau"),
                ("Téléchargements", r"C:\Users\Moi\Telechargements"),
                ("Documents", r"C:\Users\Moi\Documents"),
                ("Musique", r"F:\Sons"),
            ]
        );
        let muet = Dossiers::d_apres(|_| None);
        assert_eq!((muet.depart.as_str(), muet.favoris.len()), (PROFIL, 0));
    }
}
