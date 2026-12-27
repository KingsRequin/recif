//! « Ajouter à la soundboard » : un son de ce PC part vers une autre appli, qui l'y ajoute (R2829, R2830). Facultatif : sans
//! elle, la ligne ne se montre pas.

use std::path::Path;

use super::Contexte;

/// Ce que Récif et cette appli connaissent tous deux comme des sons.
const EXTENSIONS: [&str; 10] = [
    "mp3", "wav", "m4a", "aac", "ogg", "oga", "flac", "wma", "aif", "aiff",
];
/// Le plus gros fichier qu'elle prend, en octets.
const TAILLE_MAX: u64 = 100 * 1024 * 1024;

/// Ce que vise la ligne « Ajouter à la soundboard » ; par défaut, rien, et elle ne se montre pas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SurUnSon {
    #[default]
    Aucun,
    /// Un son qu'elle prendrait.
    Bon,
    TropGros,
}

impl SurUnSon {
    /// Ce qu'est `fichier`, seul choisi, pour elle, installée. `taille` : la sienne, si elle est connue ; sinon, elle dira
    /// elle-même qu'il est trop gros. `a_ce_pc` : vrai si un chemin est sur un disque de ce PC, demandé pour un son
    /// seulement.
    pub fn de(fichier: &Path, taille: Option<u64>, a_ce_pc: impl FnOnce(&Path) -> bool) -> Self {
        // Elle ne lit que des noms en Unicode.
        let est_un_son = fichier.to_str().is_some()
            && (fichier.extension()).is_some_and(|e| {
                EXTENSIONS
                    .iter()
                    .any(|connue| e.eq_ignore_ascii_case(connue))
            });
        if !est_un_son || !a_ce_pc(fichier) {
            Self::Aucun
        } else if taille.is_some_and(|taille| taille > TAILLE_MAX) {
            Self::TropGros
        } else {
            Self::Bon
        }
    }
}

pub(super) fn se_montre(c: &Contexte) -> bool {
    c.son != SurUnSon::Aucun
}

/// Pourquoi, montrée, elle est éteinte.
pub(super) fn refus(c: &Contexte) -> Option<&'static str> {
    (c.son == SurUnSon::TropGros).then_some("La soundboard ne prend pas un son de plus de 100 Mo")
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use super::*;
    use crate::actions::{Action, CibleMenu, LigneMenu, Montre, disponible, lignes_du_menu};

    /// La ligne au clic droit d'un fichier seul choisi.
    fn ligne(son: SurUnSon, montre: Montre) -> Option<LigneMenu> {
        let c = Contexte {
            choisis: 1,
            son,
            montre,
            ..Contexte::default()
        };
        let lignes = lignes_du_menu(CibleMenu::Lignes, &c);
        let trouvee = (lignes.into_iter().flatten())
            .find(|ligne| ligne.action == Action::AjouterALaSoundboard);
        let active = disponible(Action::AjouterALaSoundboard, &c);
        assert_eq!(trouvee.as_ref().is_some_and(|ligne| ligne.active), active);
        trouvee
    }

    #[test]
    fn la_ligne_ne_se_montre_que_pour_un_son_local() {
        let sur = |chemin: &Path, local| SurUnSon::de(chemin, Some(12), |_| local);
        for extension in EXTENSIONS {
            for nom in [extension.to_owned(), extension.to_uppercase()] {
                let son = Path::new(r"D:\-Mes sons & co\a.b").with_extension(nom);
                assert_eq!(sur(&son, true), SurUnSon::Bon, "{son:?}");
                assert_eq!(sur(&son, false), SurUnSon::Aucun, "{son:?} d'un partage");
            }
        }
        for autre in [
            "mka", "mid", "opus", "mp4", "mpga", "als", "flp", "mp3 ", "txt", "",
        ] {
            let autre = Path::new(r"D:\a").with_extension(autre);
            let demander = |_: &Path| panic!("pas un son : son disque ne compte pas");
            assert_eq!(SurUnSon::de(&autre, Some(12), demander), SurUnSon::Aucun);
        }
        assert_eq!(sur(Path::new(r"D:\.mp3"), true), SurUnSon::Aucun);
        let mut casse: Vec<u16> = r"D:\a?.mp3".encode_utf16().collect();
        casse[4] = 0xD800;
        assert_eq!(
            sur(Path::new(&OsString::from_wide(&casse)), true),
            SurUnSon::Aucun
        );

        for montre in [
            Montre::Dossier,
            Montre::Partout,
            Montre::Page,
            Montre::Recents,
        ] {
            let ligne = ligne(SurUnSon::Bon, montre).expect("montrée");
            assert_eq!(
                (ligne.libelle.as_str(), ligne.active),
                ("Ajouter à la soundboard", true)
            );
            assert!(ligne.raccourci.texte().is_empty() && ligne.pourquoi.is_empty());
        }
        for montre in [Montre::Corbeille, Montre::Ailleurs, Montre::Docker] {
            assert!(ligne(SurUnSon::Bon, montre).is_none(), "{montre:?}");
        }
        assert!(ligne(SurUnSon::Aucun, Montre::Dossier).is_none());
    }

    #[test]
    fn trop_gros_dit_pourquoi() {
        let de = |taille| SurUnSon::de(Path::new(r"D:\a.wav"), taille, |_| true);
        assert_eq!(de(Some(100 * 1024 * 1024)), SurUnSon::Bon, "100 Mo passent");
        assert_eq!(de(None), SurUnSon::Bon, "elle le dira");
        let trop = de(Some(100 * 1024 * 1024 + 1));
        assert_eq!(trop, SurUnSon::TropGros);
        let ligne = ligne(trop, Montre::Dossier).expect("montrée, éteinte");
        assert!(!ligne.active);
        assert_eq!(
            ligne.pourquoi,
            "La soundboard ne prend pas un son de plus de 100 Mo"
        );
    }
}
