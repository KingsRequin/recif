//! Ce que vaut `reglages.toml` quand il ne va pas (R2803, R2804), en tête de chaque rubrique.

use recif_core::reglages::fichier::Constat;
use recif_ui::{LigneDeReglage, SorteDeLigne};

use super::lignes::{gestes, ligne};
use super::{Acte, raccourcis};
use crate::exterieur::Programme;
use crate::liaison::Liaison;
use crate::reglages;

pub(super) const CLE: &str = "avis";

const OUVRIR: (&str, &str) = ("Ouvrir reglages.toml", "");
const REPARTIR: (&str, &str) = ("Repartir d'un fichier neuf", "");

pub(super) fn avis() -> Option<LigneDeReglage> {
    let mal_ecrit = matches!(reglages::constat(), Constat::Abime { .. });
    let (libelle, detail) = match reglages::constat() {
        Constat::Fausses(cles) => {
            // Déjà à une autre commande, une touche se comprend, et celle d'origine ne revient pas.
            let lus = cles.iter().map(|cle| raccourcis::deja_prise(cle).ok_or(cle));
            let (prises, cles): (Vec<_>, Vec<_>) = lus.partition(Result::is_ok);
            let prises: Vec<String> = prises.into_iter().flatten().collect();
            let cles: Vec<&str> = (cles.into_iter().filter_map(Result::err))
                .map(String::as_str)
                .collect();
            let vaut = match cles.len() {
                1 => "celle d'origine vaut",
                _ => "celles d'origine valent",
            };
            let valent = format!("« {} » : {vaut} en attendant.", cles.join(" », « "));
            let titre = match (cles.len(), prises.len()) {
                (0, 1) => "Un raccourci de reglages.toml est déjà pris",
                (0, _) => "Des raccourcis de reglages.toml sont déjà pris",
                (1, 0) => "Une valeur de reglages.toml ne se comprend pas",
                (_, 0) => "Des valeurs de reglages.toml ne se comprennent pas",
                _ => "Des valeurs de reglages.toml ne vont pas",
            };
            let phrases = (!cles.is_empty()).then_some(valent);
            let phrases: Vec<_> = phrases.into_iter().chain(prises).collect();
            (titre, phrases.join(" "))
        }
        Constat::Abime { ligne, .. } => (
            "Le fichier reglages.toml est mal écrit",
            format!(
                "Ligne {ligne}. Tant qu'il n'est pas corrigé, tes changements ne valent que jusqu'à l'arrêt de Récif. Un fichier neuf remet tous les réglages d'origine ; celui-ci est gardé à côté, en « .bak »."
            ),
        ),
        Constat::PlusRecent => (
            "Le fichier reglages.toml vient d'un Récif plus récent",
            "Il ne se réécrit pas : tes changements ne valent que jusqu'à l'arrêt de Récif."
                .to_owned(),
        ),
        Constat::Illisible => (
            "Windows ne laisse pas lire reglages.toml",
            "Ce qui valait vaut toujours. Rouvre cette page pour réessayer.".to_owned(),
        ),
        Constat::Bon | Constat::Absent if reglages::en_panne() => (
            "Un changement ne s'est pas écrit dans reglages.toml",
            "Il vaut quand même. Le fichier est peut-être en lecture seule, ou tenu par une autre appli ; rouvre cette page pour réessayer."
                .to_owned(),
        ),
        Constat::Bon | Constat::Absent => return None,
    };
    Some(LigneDeReglage {
        detail: detail.into(),
        gestes: gestes(match mal_ecrit {
            true => &[OUVRIR, REPARTIR],
            false => &[OUVRIR],
        }),
        ..ligne(SorteDeLigne::Avis, CLE, "triangle-alert", libelle)
    })
}

pub(super) fn agir(liaison: &mut Liaison, acte: Acte) {
    match acte {
        Acte::Faire(0) => {
            if let Some(fichier) = reglages::chemin() {
                liaison.lancer_programme(Programme::OuvrirTexte(fichier));
            }
        }
        Acte::Faire(_) => reglages::repartir_d_un_fichier_neuf(),
        _ => {}
    }
}
