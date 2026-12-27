//! Où en est la mise à jour d'un scénario (`mise_a_jour`) : posé, jamais cherché.

use std::time::{Duration, UNIX_EPOCH};

use recif_pose::Panne;
use serde::Deserialize;

use super::recents::LE_JOUR_MS;
use crate::maj::{Etat, Version, Vue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EtatDuRendu {
    PasEncore,
    AJour,
    Cherche,
    Telecharge,
    Prete,
    Echange,
    Refusee,
    HorsLigne,
    SansEcriture,
    DisquePlein,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MiseAJourDuRendu {
    etat: EtatDuRendu,
    /// Celle qui se télécharge, est prête ou n'a pas démarré.
    #[serde(default = "version_par_defaut")]
    version: Version,
    /// La dernière recherche, tant de minutes avant 10 h UTC, le jour du rendu.
    minutes: Option<u32>,
    /// Ce qu'a donné « Redémarrer Récif », sans rien changer.
    reponse: Option<String>,
}

fn version_par_defaut() -> Version {
    "0.9.0".parse().expect("un numéro de version")
}

impl From<&MiseAJourDuRendu> for Vue {
    fn from(lue: &MiseAJourDuRendu) -> Self {
        let version = lue.version;
        let etat = match lue.etat {
            EtatDuRendu::PasEncore => Etat::PasEncore,
            EtatDuRendu::AJour => Etat::AJour,
            EtatDuRendu::Cherche => Etat::Cherche,
            EtatDuRendu::Telecharge => Etat::Telecharge(version),
            EtatDuRendu::Prete => Etat::Prete(version),
            EtatDuRendu::Echange => Etat::Echange(version),
            EtatDuRendu::Refusee => Etat::Refusee(version),
            EtatDuRendu::HorsLigne => Etat::HorsLigne,
            EtatDuRendu::SansEcriture => Etat::SansEcriture,
            EtatDuRendu::DisquePlein => Etat::Empechee(Panne::DisquePlein(0).en_clair().into()),
        };
        let derniere = lue.minutes.map(|minutes| {
            let ms = LE_JOUR_MS as u64 - u64::from(minutes) * 60_000;
            UNIX_EPOCH + Duration::from_millis(ms)
        });
        Self {
            etat,
            derniere,
            prete: None,
            reponse: lue.reponse.clone(),
        }
    }
}
