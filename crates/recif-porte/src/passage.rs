//! Un objet rendu à l'Explorateur peut nous revenir : Windows appelle la porte tant que nos clés sont là. Le reconnaître
//! empêche une boucle sans fin, sans prendre pour elle quelqu'un qui rouvre le même dossier.

use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::ffi::OsStrExt;

/// Au-delà, l'objet qui revient est une nouvelle demande : un tour de boucle est bien plus court, même lent.
const RETOUR_MS: u64 = 60_000;
/// Autant de retours de suite sans que l'utilisateur ait rien touché : personne ne les demande.
const SEULS: u32 = 5;
/// La souris bouge peut-être pendant la boucle : autant de retours en tout, moins d'une minute après le précédent.
const TOURS: u32 = 40;

/// Un objet rendu : par quel moyen, et combien de fois il était déjà revenu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Passage {
    /// Le rang du moyen.
    pub rang: usize,
    /// Les retours de suite que personne n'a pu demander.
    pub seuls: u32,
    pub tours: u32,
}

/// Le même objet, de nouveau là.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retour {
    pub passage: Passage,
    /// Quelqu'un a touché la souris ou le clavier entre-temps : c'est peut-être une nouvelle demande.
    pub geste: bool,
}

impl Retour {
    /// Rien n'ouvre cet objet tant que nos clés sont là.
    pub fn sans_fin(&self) -> bool {
        self.passage.seuls >= SEULS || self.passage.tours >= TOURS
    }
}

/// Un passage, tel qu'il se retient d'une porte à l'autre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marque {
    pub passage: Passage,
    /// En millisecondes ([`recif_sys::signal::horloge`]).
    pub heure: u64,
}

impl Marque {
    pub fn ecrire(&self) -> String {
        let Passage { rang, seuls, tours } = self.passage;
        format!("{rang} {seuls} {tours} {}", self.heure)
    }

    pub fn lire(texte: &str) -> Option<Self> {
        let mut mots = texte.split_whitespace();
        Some(Self {
            passage: Passage {
                rang: mots.next()?.parse().ok()?,
                seuls: mots.next()?.parse().ok()?,
                tours: mots.next()?.parse().ok()?,
            },
            heure: mots.next()?.parse().ok()?,
        })
    }

    /// Faux trop longtemps après, ou si le PC a redémarré depuis une heure plus grande que celle d'à présent.
    pub fn fraiche(&self, maintenant: u64) -> bool {
        let age = maintenant.checked_sub(self.heure);
        age.is_some_and(|age| age < RETOUR_MS)
    }

    /// L'objet est de nouveau là. `dernier_geste` : l'heure du dernier geste de l'utilisateur ; `None` si la porte tient
    /// la marque de celle qui a rendu l'objet, ce qui prouve le retour.
    pub fn retour(&self, maintenant: u64, dernier_geste: Option<u64>) -> Option<Retour> {
        if !self.fraiche(maintenant) {
            return None;
        }
        let geste = dernier_geste.is_some_and(|geste| geste >= self.heure);
        let Passage { rang, seuls, tours } = self.passage;
        Some(Retour {
            passage: Passage {
                rang,
                seuls: if geste { 0 } else { seuls + 1 },
                tours: tours + 1,
            },
            geste,
        })
    }
}

/// De quoi reconnaître un objet sans l'écrire : le même dossier, avec ou sans sa barre finale, d'une casse ou d'une
/// autre, a la même.
pub fn empreinte(objet: Option<&OsStr>) -> String {
    let mut empreinte = DefaultHasher::new();
    if let Some(objet) = objet {
        let unites: Vec<u16> = objet.encode_wide().collect();
        let texte = String::from_utf16_lossy(&unites).to_lowercase();
        texte.trim_end_matches('\\').hash(&mut empreinte);
    }
    format!("{:016x}", empreinte.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSAGE: Passage = Passage {
        rang: 1,
        seuls: 2,
        tours: 7,
    };
    const MARQUE: Marque = Marque {
        passage: PASSAGE,
        heure: 100_000,
    };

    #[test]
    fn une_marque_se_relit() {
        assert_eq!(Marque::lire(&MARQUE.ecrire()), Some(MARQUE));
        for fausse in ["", "1 2 3", "a b c d", "-1 0 0 0"] {
            assert_eq!(Marque::lire(fausse), None, "{fausse}");
        }
    }

    #[test]
    fn un_retour_se_compte_et_un_geste_repart_de_zero() {
        let lent = MARQUE.heure + RETOUR_MS - 1;
        for maintenant in [MARQUE.heure, lent] {
            for (dernier_geste, seuls) in [
                (None, 3),
                (Some(MARQUE.heure - 1), 3),
                (Some(MARQUE.heure), 0),
            ] {
                let retour = MARQUE.retour(maintenant, dernier_geste).unwrap();
                assert_eq!(retour.geste, seuls == 0);
                let attendu = Passage {
                    seuls,
                    tours: 8,
                    ..PASSAGE
                };
                assert_eq!(retour.passage, attendu);
            }
        }
        // Une minute après, ou après un redémarrage : une nouvelle demande.
        for maintenant in [lent + 1, MARQUE.heure - 1] {
            assert_eq!(MARQUE.retour(maintenant, None), None);
        }
    }

    #[test]
    fn un_objet_se_reconnait_sous_ses_deux_formes() {
        let de = |nom: &str| empreinte(Some(OsStr::new(nom)));
        assert_eq!(de(r"C:\Été"), de(r"C:\ÉTÉ\"));
        assert_ne!(de(r"C:\Été"), de(r"C:\Été 2"));
        assert_ne!(de(r"C:\"), empreinte(None));
    }
}
