//! La rubrique « À propos » : la version, où en est la mise à jour (`crate::maj`), et ce dont Récif est fait.

use std::time::{SystemTime, UNIX_EPOCH};

use recif_sys::temps::date_locale_de_ms;
use recif_ui::{GesteDeReglage, LigneDeReglage, SorteDeLigne};

use super::Acte;
use super::lignes::{gestes, ligne, titre};
use crate::exterieur::{self, Programme};
use crate::jour;
use crate::liaison::{Liaison, mise_a_jour};
use crate::maj::{self, Demande, Etat, Vue};

const VERSION: &str = "version";
const CHERCHER: &str = "chercher";
const NOUVEAUTES: &str = "nouveautes";
const SLINT: &str = "slint";
const CODE: &str = "code";
const LICENCES: &str = "licences";

const OUVRIR: &str = "Ouvrir";

/// Où en est la mise à jour, en une phrase.
fn dit(etat: &Etat) -> String {
    match etat {
        Etat::Eteinte => "Ce Récif ne se met pas à jour tout seul".into(),
        Etat::PasEncore => "Récif cherchera bientôt une nouvelle version".into(),
        Etat::AJour => "Récif est à jour".into(),
        Etat::Cherche => "Récif cherche une nouvelle version…".into(),
        Etat::Telecharge(version) => format!("La version {version} se télécharge…"),
        Etat::Prete(version) => {
            format!("La version {version} est prête. Tes fenêtres reviendront telles quelles")
        }
        Etat::Echange(version) => format!("La version {version} s'installe…"),
        Etat::Refusee(version) => {
            format!("La version {version} n'a pas démarré ; Récif est revenu à la précédente")
        }
        Etat::HorsLigne => "Pas de réseau : Récif n'a pas pu chercher. Il réessaiera".into(),
        Etat::SansEcriture => {
            "Récif ne peut pas écrire dans son dossier : télécharge toi-même la nouvelle version"
                .into()
        }
        Etat::Manquee(version) => format!(
            "La version {version} n'a pas été installée. Récif cherchera de nouveau d'ici demain"
        ),
        Etat::Empechee(quoi) => format!("La mise à jour n'a pas marché : {quoi}. Récif réessaiera"),
    }
}

/// « aujourd'hui à 14:32 », « le 08/12 à 09:05 ».
fn quand(moment: SystemTime) -> String {
    let ms = moment
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let date = date_locale_de_ms(ms as i64);
    let jour = jour::aujourd_hui();
    let du_jour = (date.annee, date.mois, date.jour) == (jour.annee, jour.mois, jour.jour);
    let jour = match du_jour {
        true => "aujourd'hui".to_owned(),
        false => format!("le {:02}/{:02}", date.jour, date.mois),
    };
    format!("{jour} à {:02}:{:02}", date.heure, date.minute)
}

fn de_la_version(vue: &Vue) -> LigneDeReglage {
    let detail = dit(&vue.etat);
    let ligne = LigneDeReglage {
        detail: detail.into(),
        ..ligne(
            SorteDeLigne::Info,
            VERSION,
            "info",
            format!("Récif {}", maj::actuelle()),
        )
    };
    match vue.etat {
        Etat::Prete(_) | Etat::Echange(_) => {
            let prete = mise_a_jour::prete();
            let refus = prete.map(|prete| prete.refus).unwrap_or_default();
            let geste = GesteDeReglage {
                libelle: "Redémarrer Récif".into(),
                refus: refus.as_str().into(),
                ..GesteDeReglage::default()
            };
            // Ce qui retient maintenant d'abord ; sinon, ce qu'a donné le dernier clic.
            let note = match &vue.reponse {
                Some(reponse) if refus.is_empty() => reponse.clone(),
                _ => refus,
            };
            LigneDeReglage {
                note: note.into(),
                gestes: [geste].as_slice().into(),
                ..ligne
            }
        }
        Etat::SansEcriture => LigneDeReglage {
            gestes: gestes(&[("Ouvrir la page", "")]),
            ..ligne
        },
        _ => ligne,
    }
}

fn de_la_recherche(vue: &Vue) -> LigneDeReglage {
    let occupee = match vue.etat {
        Etat::Cherche | Etat::Telecharge(_) => "Récif cherche déjà",
        Etat::Echange(_) => "La nouvelle version s'installe",
        _ => "",
    };
    let detail = match vue.derniere {
        Some(moment) => format!("Dernière recherche : {}", quand(moment)),
        None => "Récif cherche tout seul, deux fois par jour".into(),
    };
    let geste = GesteDeReglage {
        libelle: "Chercher maintenant".into(),
        refus: occupee.into(),
        ..GesteDeReglage::default()
    };
    LigneDeReglage {
        detail: detail.into(),
        gestes: [geste].as_slice().into(),
        ..ligne(
            SorteDeLigne::Info,
            CHERCHER,
            "rotate-cw",
            "Nouvelles versions",
        )
    }
}

fn avec_un_bouton(cle: &str, picto: &str, nom: &str, detail: &str, bouton: &str) -> LigneDeReglage {
    LigneDeReglage {
        detail: detail.into(),
        gestes: gestes(&[(bouton, "")]),
        ..ligne(SorteDeLigne::Info, cle, picto, nom)
    }
}

pub(super) fn lignes() -> Vec<LigneDeReglage> {
    let vue = maj::vue();
    let mut lignes = vec![de_la_version(&vue)];
    if vue.etat != Etat::Eteinte {
        lignes.push(de_la_recherche(&vue));
    }
    lignes.push(avec_un_bouton(
        NOUVEAUTES,
        "file-text",
        "Nouveautés",
        "Ce que cette version a changé",
        OUVRIR,
    ));
    lignes.push(titre("titre.fait-avec", "Fait avec"));
    lignes.push(ligne(SorteDeLigne::Slint, SLINT, "", "Slint"));
    lignes.push(avec_un_bouton(
        CODE,
        "code",
        "Le code de Récif",
        &maj::depot(),
        OUVRIR,
    ));
    let licence = "Récif est libre et gratuit (licence MIT)";
    lignes.push(match exterieur::avec(|e| e.licences()) {
        Some(_) => avec_un_bouton(LICENCES, "book-open", "Licences", licence, "Lire"),
        None => LigneDeReglage {
            detail: licence.into(),
            ..ligne(SorteDeLigne::Info, LICENCES, "book-open", "Licences")
        },
    });
    lignes
}

pub(super) fn agir(liaison: &mut Liaison, cle: &str, acte: Acte) {
    if !matches!(acte, Acte::Faire(_)) {
        return;
    }
    let ouvrir = |liaison: &mut Liaison, adresse| {
        liaison.lancer_programme(Programme::Adresse(adresse));
    };
    match cle {
        VERSION if maj::vue().etat == Etat::SansEcriture => ouvrir(liaison, maj::page()),
        VERSION => mise_a_jour::redemarrer(liaison.numero),
        CHERCHER => exterieur::avec(|e| e.mettre_a_jour(Demande::Chercher)),
        NOUVEAUTES => ouvrir(liaison, maj::nouveautes(maj::actuelle())),
        CODE => ouvrir(liaison, format!("https://{}", maj::depot())),
        LICENCES => {
            if let Some(texte) = exterieur::avec(|e| e.licences()) {
                liaison.lire_les_licences(texte);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use recif_core::groupes::Jour;
    use recif_pose::Panne;
    use recif_pose::manifeste::Refus;

    use super::*;

    /// Midi, UTC : le même jour partout, ou presque.
    const LE_10_DECEMBRE_2026: Duration = Duration::from_secs(1_796_904_000);

    #[test]
    fn la_derniere_recherche_se_dit_simplement() {
        jour::fixer(Jour {
            annee: 2026,
            mois: 12,
            jour: 10,
        });
        let moment = UNIX_EPOCH + LE_10_DECEMBRE_2026;
        let dit = quand(moment);
        assert!(dit.starts_with("aujourd'hui à "), "{dit}");
        let avant_hier = quand(moment - Duration::from_secs(2 * 86_400));
        assert!(avant_hier.starts_with("le 08/12 à "), "{avant_hier}");
    }

    #[test]
    fn chaque_etat_se_dit_en_une_phrase_sans_point() {
        let version: maj::Version = "0.4.0".parse().unwrap();
        for etat in [
            Etat::Eteinte,
            Etat::PasEncore,
            Etat::AJour,
            Etat::Cherche,
            Etat::Telecharge(version),
            Etat::Prete(version),
            Etat::Echange(version),
            Etat::Refusee(version),
            Etat::HorsLigne,
            Etat::SansEcriture,
            Etat::Manquee(version),
        ]
        .into_iter()
        .chain(
            [
                Panne::DisquePlein(1),
                Panne::Absent,
                Panne::Disque("Accès refusé. (os error 5)".into()),
                Panne::Refusee(Refus::Signature),
            ]
            .map(|panne| Etat::Empechee(panne.en_clair().into())),
        ) {
            let dit = dit(&etat);
            assert!(!dit.is_empty() && !dit.ends_with('.'), "{dit}");
            assert!(dit.chars().count() <= 110, "{dit}");
        }
    }
}
