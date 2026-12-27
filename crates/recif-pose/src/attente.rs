//! Le bon moment pour échanger (R3002, R3003). Rien ne se demande à Windows ici : l'appli dit où elle en est.

use std::fmt;
use std::time::Duration;

/// Toutes les fenêtres cachées depuis ce temps, l'échange se fait seul.
pub const REPOS: Duration = Duration::from_secs(30 * 60);

/// Ce qui déclencherait l'échange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occasion {
    /// « Redémarrer Récif », cliqué ou à montrer allumé : les fenêtres reviendront telles quelles.
    Clic,
    /// Aucune fenêtre ne se voit, depuis ce temps.
    ToutCache(Duration),
    /// Une fenêtre se voit et personne n'a rien demandé.
    Rien,
}

/// Où en est Récif, relevé d'un seul coup sur le fil de l'interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Situation {
    pub occasion: Occasion,
    /// Une opération, même en attente, ou la lecture d'un collage (R126).
    pub operation: bool,
    /// Ce que Récif sait d'une copie d'ailleurs est en train de s'écrire.
    pub fiche_en_route: bool,
    /// La copie ouverte d'un fichier d'un serveur a changé, et n'y est pas renvoyée.
    pub a_renvoyer: bool,
    /// Des éléments coupés attendent d'être collés.
    pub coupes: bool,
    /// Un nom est en train de s'écrire.
    pub renommage: bool,
    /// Une boîte est ouverte ; un menu ne compte pas.
    pub boite: bool,
    /// Un jeu, ou une autre appli, occupe tout l'écran.
    pub plein_ecran: bool,
    /// La version qui tourne n'a pas encore fait ses preuves : la garder d'avant serait risqué.
    pub en_epreuve: bool,
}

/// Ce qu'on attend pour échanger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attente {
    Operation,
    Fiche,
    Renommage,
    Boite,
    Renvoi,
    Coupes,
    Epreuve,
    PleinEcran,
    /// Que les fenêtres soient cachées depuis [`REPOS`], ou qu'on clique.
    Repos,
}

/// Pourquoi « Redémarrer Récif » est éteint.
impl fmt::Display for Attente {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Operation => "Une opération est en cours",
            Self::Fiche => "Un fichier d'ailleurs s'enregistre",
            Self::Renommage => "Un nom est en train de s'écrire",
            Self::Boite => "Une boîte est ouverte",
            Self::Renvoi => "Un fichier modifié attend d'être renvoyé sur son serveur",
            Self::Coupes => "Des éléments coupés attendent d'être collés",
            Self::Epreuve => "Récif vient d'être mis à jour",
            Self::PleinEcran => "Une appli occupe tout l'écran",
            Self::Repos => "Récif attend que ses fenêtres soient fermées",
        })
    }
}

/// L'échange peut se faire maintenant ; sinon, la première chose à attendre. Au clic, seul ce qui se perdrait sous les yeux
/// retient : une copie à renvoyer se retrouve au redémarrage, et des éléments coupés se recoupent.
pub fn peut_se_faire(situation: &Situation) -> Result<(), Attente> {
    let clic = situation.occasion == Occasion::Clic;
    let retient = [
        (situation.operation, Attente::Operation),
        (situation.fiche_en_route, Attente::Fiche),
        (situation.renommage, Attente::Renommage),
        (situation.boite, Attente::Boite),
        (situation.en_epreuve, Attente::Epreuve),
        (situation.a_renvoyer && !clic, Attente::Renvoi),
        (situation.coupes && !clic, Attente::Coupes),
        (situation.plein_ecran && !clic, Attente::PleinEcran),
    ];
    if let Some((_, attente)) = retient.into_iter().find(|(retient, _)| *retient) {
        return Err(attente);
    }
    match situation.occasion {
        Occasion::Clic => Ok(()),
        Occasion::ToutCache(depuis) if depuis >= REPOS => Ok(()),
        Occasion::ToutCache(_) | Occasion::Rien => Err(Attente::Repos),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRE: Situation = Situation {
        occasion: Occasion::Clic,
        operation: false,
        fiche_en_route: false,
        a_renvoyer: false,
        coupes: false,
        renommage: false,
        boite: false,
        plein_ecran: false,
        en_epreuve: false,
    };
    const CACHE: Situation = Situation {
        occasion: Occasion::ToutCache(REPOS),
        ..LIBRE
    };

    #[test]
    fn jamais_pendant_une_operation() {
        for occasion in [
            Occasion::Clic,
            Occasion::ToutCache(REPOS * 100),
            Occasion::Rien,
        ] {
            let operation = true;
            let situation = Situation {
                occasion,
                operation,
                ..LIBRE
            };
            assert_eq!(peut_se_faire(&situation), Err(Attente::Operation));
        }
    }

    #[test]
    fn cache_depuis_une_demi_heure_il_se_fait_seul() {
        assert_eq!(peut_se_faire(&CACHE), Ok(()));
        for occasion in [
            Occasion::ToutCache(REPOS - Duration::from_millis(1)),
            Occasion::Rien,
        ] {
            assert_eq!(
                peut_se_faire(&Situation { occasion, ..LIBRE }),
                Err(Attente::Repos)
            );
        }
    }

    #[test]
    fn chaque_chose_retient_et_se_dit() {
        type Pose = fn(&mut Situation);
        let toujours: [(Pose, Attente); 5] = [
            (|s| s.operation = true, Attente::Operation),
            (|s| s.fiche_en_route = true, Attente::Fiche),
            (|s| s.renommage = true, Attente::Renommage),
            (|s| s.boite = true, Attente::Boite),
            (|s| s.en_epreuve = true, Attente::Epreuve),
        ];
        let seul: [(Pose, Attente); 3] = [
            (|s| s.a_renvoyer = true, Attente::Renvoi),
            (|s| s.coupes = true, Attente::Coupes),
            (|s| s.plein_ecran = true, Attente::PleinEcran),
        ];
        let essayer = |mut situation: Situation, poser: Pose| {
            poser(&mut situation);
            peut_se_faire(&situation)
        };
        for (poser, attente) in toujours {
            assert_eq!(essayer(LIBRE, poser), Err(attente));
            assert_eq!(essayer(CACHE, poser), Err(attente));
        }
        for (poser, attente) in seul {
            assert_eq!(essayer(LIBRE, poser), Ok(()), "au clic : {attente:?}");
            assert_eq!(essayer(CACHE, poser), Err(attente));
        }
    }
}
