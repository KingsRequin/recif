//! Les options de l'essai de défilement (`essai`) : la vue du dossier, et la taille de ses miniatures.

use std::ffi::OsString;

use recif_core::vues::{GenreVue, MINI_AU_DEPART, MINI_MAX, MINI_MIN, Vue};

use super::valeur;

/// Ses options, lues telles quelles avant d'être vérifiées ; `--place` est avec celles de la fenêtre
/// d'essai.
#[derive(Default)]
pub(super) struct OptionsEssaiDefilement {
    pub(super) vue: Option<Option<OsString>>,
    pub(super) taille: Option<Option<OsString>>,
}

impl OptionsEssaiDefilement {
    /// La vue demandée ; `None` sans `--vue` : celle que l'état retient pour ce dossier.
    pub(super) fn vue(self) -> Result<Option<Vue>, String> {
        let genre = valeur("--vue", self.vue)?
            .map(|texte| match texte.to_lowercase().as_str() {
                "details" => Ok(GenreVue::Details),
                "miniatures" => Ok(GenreVue::Miniatures),
                "compacte" => Ok(GenreVue::Compacte),
                _ => Err(format!(
                    "--vue {texte} : details, miniatures ou compacte est attendu"
                )),
            })
            .transpose()?;
        let mini = valeur("--taille", self.taille)?
            .map(|texte| {
                (texte.parse().ok())
                    .filter(|mini| (MINI_MIN..=MINI_MAX).contains(mini))
                    .ok_or_else(|| {
                        format!("--taille {texte} : de {MINI_MIN} à {MINI_MAX} pixels attendus")
                    })
            })
            .transpose()?;
        if mini.is_some() && genre != Some(GenreVue::Miniatures) {
            return Err("--taille va avec --vue miniatures".into());
        }
        Ok(genre.map(|genre| Vue {
            genre,
            mini: mini.unwrap_or(MINI_AU_DEPART),
        }))
    }

    /// Celles données sans `--essai-defilement`.
    pub(super) fn orphelines(&self) -> impl Iterator<Item = &'static str> {
        [
            ("--vue", self.vue.is_some()),
            ("--taille", self.taille.is_some()),
        ]
        .into_iter()
        .filter_map(|(option, donnee)| donnee.then_some(option))
    }
}
