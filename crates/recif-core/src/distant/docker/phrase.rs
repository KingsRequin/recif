//! Ce que l'utilisateur lit d'un conteneur et de son serveur : l'état se dit en toutes lettres, sans compter sur la couleur.

use std::fmt;

use super::{Conteneur, Depuis, EtatDuConteneur, Parc, Sante, Unite};
use crate::format;

impl fmt::Display for Depuis {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self { nombre, unite } = *self;
        let pluriel = if nombre > 1 { "s" } else { "" };
        match unite {
            Unite::Secondes if nombre == 0 => f.write_str("moins d'une seconde"),
            Unite::Secondes => write!(f, "{nombre} s"),
            Unite::Minutes => write!(f, "{nombre} min"),
            Unite::Heures => write!(f, "{nombre} h"),
            Unite::Jours => write!(f, "{nombre} jour{pluriel}"),
            Unite::Semaines => write!(f, "{nombre} semaine{pluriel}"),
            Unite::Mois => write!(f, "{nombre} mois"),
            Unite::Ans => write!(f, "{nombre} an{pluriel}"),
        }
    }
}

impl Sante {
    fn phrase(self) -> &'static str {
        match self {
            Self::Demarre => "démarre",
            Self::Bonne => "en bonne santé",
            Self::Mauvaise => "en mauvaise santé",
        }
    }
}

impl Conteneur {
    /// « En marche · en bonne santé · depuis 12 h », « Arrêté depuis 3 semaines · code 0 ».
    pub fn etat_lisible(&self) -> String {
        let (etat, date) = match self.etat {
            EtatDuConteneur::JamaisDemarre => ("Jamais démarré", false),
            EtatDuConteneur::EnMarche => ("En marche", true),
            // Docker dit depuis quand il est démarré, pas depuis quand il attend.
            EtatDuConteneur::EnPause => ("En pause", false),
            EtatDuConteneur::EnBoucle => ("Redémarre en boucle", false),
            EtatDuConteneur::EnSuppression => ("En cours de suppression", false),
            EtatDuConteneur::Arrete => ("Arrêté", true),
            EtatDuConteneur::Mort => ("Mal supprimé", false),
            EtatDuConteneur::Inconnu => ("État inconnu", false),
        };
        let depuis = (self.depuis.filter(|_| date)).map(|depuis| format!("depuis {depuis}"));
        // La santé d'abord : une colonne étroite coupe la fin.
        let morceaux = match (self.sante, depuis) {
            (Some(sante), depuis) => [
                Some(etat.to_owned()),
                Some(sante.phrase().to_owned()),
                depuis,
            ],
            (None, Some(depuis)) => [Some(format!("{etat} {depuis}")), None, None],
            (None, None) => [Some(etat.to_owned()), None, None],
        };
        let code = self.code.map(|code| format!("code {code}"));
        morceaux
            .into_iter()
            .chain([code])
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

impl Parc {
    /// « 24 conteneurs, 21 en marche ».
    pub fn compte(&self) -> String {
        let en_marche = |c: &&Conteneur| c.etat == EtatDuConteneur::EnMarche;
        let en_marche = self.conteneurs().filter(en_marche).count();
        let nombre = self.conteneurs().count();
        let pluriel = if nombre > 1 { "s" } else { "" };
        let en_marche = match en_marche {
            0 => "aucun".to_owned(),
            n => format::nombre(n as u64),
        };
        let nombre = format::nombre(nombre as u64);
        format!("{nombre} conteneur{pluriel}, {en_marche} en marche")
    }
}
