//! Ce que dit la barre d'état quand une action sur Docker a fini. Elle ne dit fait que ce qui s'est relu ainsi (R2661).

use recif_core::citation::{DEBUT, FIN, citer, minuscule};
use recif_core::distant::Alias;
use recif_core::distant::docker::{
    ActionDocker, Constat, Conteneur, GesteDocker, IdConteneur, PanneDocker,
};

use super::{en_liste, nom_court, nom_du_geste};
use crate::raccourcis::{self, phrase_de_docker};

/// Au-delà, une phrase de la barre d'état ne nomme plus.
const NOMS_MAX: usize = 2;

pub(super) struct Fin {
    pub(super) texte: String,
    /// Le conteneur dont les journaux peuvent dire pourquoi.
    pub(super) journaux: Option<IdConteneur>,
}

impl From<String> for Fin {
    fn from(texte: String) -> Self {
        Self {
            texte,
            journaux: None,
        }
    }
}

/// Ce qui est fait : d'un seul, puis de tout un projet.
fn fait(geste: GesteDocker) -> (&'static str, &'static str) {
    match geste {
        GesteDocker::Demarrer => ("est démarré", "tout est démarré"),
        GesteDocker::Arreter => ("est arrêté", "tout est arrêté"),
        GesteDocker::Redemarrer => ("a redémarré", "tout a redémarré"),
    }
}

/// Ce qui ne l'est pas : d'un seul, puis de plusieurs.
fn pas_fait(geste: GesteDocker) -> (&'static str, &'static str) {
    match geste {
        GesteDocker::Demarrer => ("n'a pas démarré", "n'ont pas démarré"),
        GesteDocker::Arreter => ("n'est pas arrêté", "ne sont pas arrêtés"),
        GesteDocker::Redemarrer => ("n'a pas redémarré", "n'ont pas redémarré"),
    }
}

/// Lancé avec `--rm`.
const EFFACE: &str = "et Docker l'a effacé";

/// Parti sans un refus, et pourtant pas en marche.
const NE_TOURNE_PAS: (&str, &str) = (
    "a démarré, mais ne tourne pas",
    "ont démarré, mais ne tournent pas",
);

impl Fin {
    pub(super) fn de(
        alias: &Alias,
        action: &ActionDocker,
        resultat: &Result<Constat, PanneDocker>,
    ) -> Self {
        let ou = format!("sur {DEBUT}{}{FIN}", alias.texte());
        let qui = match action.projet().filter(|_| action.entier()) {
            Some(projet) => citer(&nom_court(projet)),
            None => citer(&nom_court(&action.vises()[0].nom)),
        };
        let constat = match resultat {
            Ok(constat) if constat.fait => return Self::faite(&qui, &ou, action, constat).into(),
            Ok(constat) => constat,
            Err(PanneDocker::TropLong) => return toujours_en_cours(&qui, action, &ou).into(),
            // La seule panne après laquelle on sait que rien n'est parti.
            Err(PanneDocker::Lieu(panne)) => {
                return format!("{qui} : rien n'est fait. {}", panne.phrase()).into();
            }
            Err(panne) => {
                let vise = (!action.entier()).then(|| &action.vises()[0]);
                return Self {
                    texte: format!("{qui} : {}", minuscule(phrase_de_docker(*panne))),
                    journaux: vise
                        .filter(|_| *panne == PanneDocker::Autre)
                        .map(|c| c.id.clone()),
                };
            }
        };
        match constat.cause {
            Some(PanneDocker::TropLong) => toujours_en_cours(&qui, action, &ou).into(),
            // Rien ne dit que ceux qui n'y sont pas n'y seront pas.
            Some(panne @ PanneDocker::Incertaine) => {
                format!("{qui} : {}", phrase_de_docker(panne)).into()
            }
            Some(PanneDocker::AChange) => {
                format!("{qui} a changé entre-temps : rien n'est fait.").into()
            }
            Some(PanneDocker::Disparu) if !action.entier() => {
                PanneDocker::Disparu.phrase().to_owned().into()
            }
            cause => Self::manquee(&qui, action, constat, cause),
        }
    }

    fn faite(qui: &str, ou: &str, action: &ActionDocker, constat: &Constat) -> String {
        let (seul, tous) = fait(action.geste());
        let finis = constat.finis.len();
        if !action.entier() {
            return match finis {
                0 if constat.effaces > 0 => format!("{qui} {seul} {ou}, {EFFACE}."),
                0 => format!("{qui} {seul} {ou}."),
                _ => format!("{qui} a démarré {ou}, et a déjà fini · code 0."),
            };
        }
        let finis = match finis {
            0 => String::new(),
            1 => ", dont 1 déjà fini · code 0".to_owned(),
            n => format!(", dont {n} déjà finis · code 0"),
        };
        let ordre = match constat.ordre_sur {
            true => "",
            false => " L'ordre entre eux n'était pas sûr.",
        };
        let effaces = match constat.effaces {
            0 => String::new(),
            n => format!(", et Docker en a effacé {n}"),
        };
        format!("{qui} : {tous} {ou}{finis}{effaces}.{ordre}")
    }

    /// Tout n'est pas dans l'état voulu, ou rien ne permet de le dire.
    fn manquee(
        qui: &str,
        action: &ActionDocker,
        constat: &Constat,
        cause: Option<PanneDocker>,
    ) -> Self {
        let geste = action.geste();
        let restent = &constat.restent;
        let raison = cause.map(phrase_de_docker);
        if restent.is_empty() {
            return match raison {
                Some(raison) => format!("{qui} : {}", minuscule(raison)),
                None => format!("{qui} a changé pendant l'action : regarde la liste."),
            }
            .into();
        }
        let (un, plusieurs) = match (cause, geste) {
            (None, GesteDocker::Demarrer | GesteDocker::Redemarrer) => NE_TOURNE_PAS,
            _ => pas_fait(geste),
        };
        let verbe = if restent.len() == 1 { un } else { plusieurs };
        let noms = en_liste(restent.iter().map(|c: &Conteneur| c.nom.as_str()), NOMS_MAX);
        let mut texte = match action.entier() {
            true => format!("{qui} : {noms} {verbe}."),
            false if constat.effaces > 0 => format!("{qui} {verbe}, {EFFACE}."),
            false => format!("{qui} {verbe}."),
        };
        if let Some(raison) = raison {
            texte.push(' ');
            texte.push_str(raison);
        }
        let parlants = match cause {
            None => geste != GesteDocker::Arreter,
            Some(cause) => matches!(cause, PanneDocker::Autre | PanneDocker::PortPris),
        };
        let journaux = match &restent[..] {
            // Effacé, il n'en a plus.
            [seul] if parlants && constat.effaces == 0 => Some(seul.id.clone()),
            _ => None,
        };
        Self { texte, journaux }
    }
}

fn toujours_en_cours(qui: &str, action: &ActionDocker, ou: &str) -> String {
    let quoi = minuscule(nom_du_geste(action.geste()));
    let debut = format!("{qui} : {quoi} toujours en cours {ou}.");
    raccourcis::et_pour_actualiser(&debut, "voir.")
}

#[cfg(test)]
mod tests {
    use recif_core::citation::sans_delimiteurs;
    use recif_core::distant::Panne;

    use super::*;
    use crate::panneau::parc_d_essai;

    const ORDRE: &str = " L'ordre entre eux n'était pas sûr.";

    /// La phrase, et si elle propose les journaux.
    fn dite(action: &ActionDocker, resultat: Result<Constat, PanneDocker>) -> (String, bool) {
        let fin = Fin::de(&Alias::new("alpha").unwrap(), action, &resultat);
        (sans_delimiteurs(&fin.texte), fin.journaux.is_some())
    }

    /// Jamais « tout est arrêté » sans l'avoir relu ; et chaque fin a sa phrase.
    #[test]
    fn chaque_fin_a_sa_phrase() {
        // « boutique » : « taches » arrêté, « web » en marche.
        let parc = parc_d_essai();
        let id = |nom: &str| parc.conteneurs().find(|c| c.nom == nom).unwrap().id.clone();
        let projet = parc
            .viser_le_projet(GesteDocker::Arreter, "boutique")
            .unwrap();
        let web = parc.viser(GesteDocker::Arreter, &id("web")).unwrap();
        let taches = parc.viser(GesteDocker::Demarrer, &id("taches")).unwrap();
        let constat =
            |action: &ActionDocker, cause| Ok(action.constater(parc.clone(), cause, true));
        for (action, resultat, phrase, journaux) in [
            (
                &projet,
                constat(&projet, None),
                "« boutique » : « web » n'est pas arrêté.",
                false,
            ),
            (
                &projet,
                constat(&projet, Some(PanneDocker::Autre)),
                "« boutique » : « web » n'est pas arrêté. Docker a refusé.",
                true,
            ),
            (
                &web,
                constat(&web, Some(PanneDocker::Incertaine)),
                "« web » : Récif ne sait pas si c'est fait. F5 pour voir.",
                false,
            ),
            (
                &projet,
                constat(&projet, Some(PanneDocker::Incertaine)),
                "« boutique » : Récif ne sait pas si c'est fait. F5 pour voir.",
                false,
            ),
            (
                &web,
                Err(PanneDocker::Incertaine),
                "« web » : Récif ne sait pas si c'est fait. F5 pour voir.",
                false,
            ),
            (
                &web,
                Err(PanneDocker::Autre),
                "« web » : Docker a refusé.",
                true,
            ),
            (
                &projet,
                Err(PanneDocker::Autre),
                "« boutique » : Docker a refusé.",
                false,
            ),
            (
                &web,
                Err(Panne::Injoignable.into()),
                "« web » : rien n'est fait. ",
                false,
            ),
            (
                &web,
                Err(PanneDocker::TropLong),
                "« web » : arrêt toujours en cours sur alpha. F5 pour voir.",
                false,
            ),
            (
                &projet,
                constat(&projet, Some(PanneDocker::TropLong)),
                "« boutique » : arrêt toujours en cours sur alpha. F5 pour voir.",
                false,
            ),
            (
                &taches,
                constat(&taches, Some(PanneDocker::PortPris)),
                "« taches » n'a pas démarré. Un port de ce conteneur est déjà pris sur ce serveur.",
                true,
            ),
        ] {
            let attendu = match phrase.strip_suffix(' ') {
                Some(debut) => format!("{debut} {}", Panne::Injoignable.phrase()),
                None => phrase.to_owned(),
            };
            assert_eq!(dite(action, resultat), (attendu, journaux));
        }
        // Relu fait, dans un ordre incertain.
        let lancer = parc.viser(GesteDocker::Demarrer, &id("web")).unwrap();
        assert_eq!(
            dite(&lancer, constat(&lancer, None)).0,
            "« web » est démarré sur alpha."
        );
        let relais = parc
            .viser_le_projet(GesteDocker::Demarrer, "atelier")
            .unwrap();
        let faite = Ok(relais.constater(parc.clone(), None, false));
        assert_eq!(
            dite(&relais, faite).0,
            format!("« atelier » : tout est démarré sur alpha.{ORDRE}")
        );
        // Démarré, et déjà fini sans erreur.
        assert_eq!(
            dite(&taches, constat(&taches, None)).0,
            "« taches » a démarré sur alpha, et a déjà fini · code 0."
        );
        // Changé pendant l'action.
        let mut change = projet.constater(parc.clone(), None, true);
        (change.restent, change.change) = (Vec::new(), true);
        assert_eq!(
            dite(&projet, Ok(change)),
            (
                "« boutique » a changé pendant l'action : regarde la liste.".into(),
                false
            )
        );
    }
}
