//! Ce qu'un lieu distant permet : le nom qu'un hôte peut prendre, qui se juge ici avant de lui être demandé, et chez qui un fichier
//! choisi se lit sans un geste de plus.

use std::fmt;

use super::noms::depuis_la_saisie;
use super::{Hote, NomDistant};
use crate::noms::{ErreurNom, nom_saisi};

/// Au-delà, aucun système de fichiers courant ne prend un nom, en octets.
const OCTETS_MAX: usize = 255;

/// Chez qui l'aperçu lit le fichier choisi sans qu'on le demande.
#[derive(Clone, Copy, Debug)]
pub struct LitSeul {
    pub serveur: bool,
    pub telephone: bool,
}

/// Un serveur peut porter des fichiers qui ne doivent pas s'ouvrir d'une flèche du clavier (R2217).
pub const LIT_SEUL: LitSeul = LitSeul {
    serveur: false,
    telephone: true,
};

/// Pourquoi un nom tapé ne se demande pas à l'hôte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NomRefuse {
    Vide,
    /// `.` et `..` : le dossier lui-même, et celui d'au-dessus.
    Reserve,
    /// Avec un `/`.
    Impossible,
    TropLong,
    /// Un téléphone suit la règle de Windows.
    Windows(ErreurNom),
    /// Un signe invisible, que le stockage d'un téléphone refuse.
    Invisible,
}

impl fmt::Display for NomRefuse {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Vide => f.write_str("Un nom ne peut pas être vide."),
            Self::Reserve => {
                f.write_str("« . » et « .. » désignent déjà ce dossier et celui d'au-dessus.")
            }
            Self::Impossible => f.write_str("Un nom ne peut pas contenir « / »."),
            Self::TropLong => f.write_str("Ce nom est trop long."),
            Self::Windows(erreur) => erreur.fmt(f),
            Self::Invisible => f.write_str("Ce nom contient un signe invisible."),
        }
    }
}

/// Un nom que l'hôte peut prendre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NomJuge {
    pub nom: NomDistant,
    /// Vrai si Windows le refuserait : le serveur l'accepte, mais ce PC le changera en le copiant.
    pub etranger: bool,
}

/// Le nom que `saisie` donne à un élément de `hote`.
pub fn juger_la_saisie(hote: &Hote, saisie: &str) -> Result<NomJuge, NomRefuse> {
    let juge = match hote.est_un_telephone() {
        true => {
            let texte = nom_saisi(saisie).map_err(NomRefuse::Windows)?;
            let nom = depuis_la_saisie(&texte).ok_or_else(|| impossible(&texte))?;
            if le_telephone_refuse(&nom) {
                return Err(NomRefuse::Invisible);
            }
            NomJuge {
                nom,
                etranger: false,
            }
        }
        false => NomJuge {
            nom: depuis_la_saisie(saisie).ok_or_else(|| impossible(saisie))?,
            etranger: nom_saisi(saisie).ok().as_deref() != Some(saisie),
        },
    };
    match juge.nom.octets().len() > OCTETS_MAX {
        true => Err(NomRefuse::TropLong),
        false => Ok(juge),
    }
}

/// Pourquoi `saisie` n'est le nom de rien.
fn impossible(saisie: &str) -> NomRefuse {
    match saisie {
        "" => NomRefuse::Vide,
        "." | ".." => NomRefuse::Reserve,
        _ => NomRefuse::Impossible,
    }
}

/// Vrai pour un nom que Windows accepte, et que le stockage partagé d'un téléphone refuse.
pub fn le_telephone_refuse(nom: &NomDistant) -> bool {
    nom.octets().contains(&0x7f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distant::{Alias, Serie};

    #[test]
    fn chaque_hote_a_sa_regle() {
        let serveur = Hote::Serveur(Alias::new("alpha").unwrap());
        let telephone = Hote::Telephone(Serie::new("SERIE-1").unwrap());
        let juger = |hote, saisie: &str| {
            let juge = juger_la_saisie(hote, saisie).ok()?;
            Some((juge.nom.affiche(), juge.etranger))
        };
        for (saisie, la, ici) in [
            ("été.txt", Some(false), true),
            ("a:b", Some(true), false),
            ("CON", Some(true), false),
            ("fin.", Some(true), true),
            (r"a\b", Some(true), false),
            ("a/b", None, false),
            ("a\0b", None, false),
            ("", None, false),
            ("..", None, false),
            ("a\u{7f}", Some(false), false),
        ] {
            let attendu = la.map(|etranger| (saisie.to_owned(), etranger));
            let juge = juger(&serveur, saisie).map(|(_, etranger)| (saisie.to_owned(), etranger));
            assert_eq!(juge, attendu, "{saisie:?}");
            assert_eq!(juger(&telephone, saisie).is_some(), ici, "{saisie:?}");
        }
        assert_eq!(
            juger_la_saisie(&serveur, &"é".repeat(128)),
            Err(NomRefuse::TropLong)
        );
    }
}
