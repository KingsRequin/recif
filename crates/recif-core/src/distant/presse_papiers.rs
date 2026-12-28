//! Des éléments d'un lieu distant sur le presse-papiers de Windows : le format privé de Récif (R2221). Un autre programme peut
//! écrire dedans ce qu'il veut : tout s'y relit comme venu d'un inconnu, et rien de ce qu'il dit ne se fait sans l'hôte.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{Genre, LieuDistant, Multimedia, NomDistant, OctetsEcrits};

/// Celle de ce qui s'écrit ici. Une autre ne se lit pas : ce qu'elle voudrait dire n'est pas connu.
const VERSION: u32 = 1;
/// Ce qu'une liste montre au plus.
const AU_PLUS: usize = 100_000;
/// Au-delà, ce n'est pas Récif qui a écrit.
pub const OCTETS_AU_PLUS: usize = 64 << 20;

/// Des éléments copiés, ou coupés, dans un dossier distant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Poses {
    pub de: LieuDistant,
    pub elements: Vec<(NomDistant, Genre)>,
    /// Tout ce que montrait une liste qui n'était pas entière.
    pub incomplets: bool,
    pub coupes: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ecrits {
    version: u32,
    de: LieuDistant,
    elements: Vec<(OctetsEcrits, u8)>,
    incomplets: bool,
    coupes: bool,
}

const GENRES: [Genre; 5] = [
    Genre::Fichier,
    Genre::Dossier,
    Genre::Lien,
    Genre::Special,
    Genre::Illisible,
];

impl Poses {
    /// `None` s'il y en a trop pour un presse-papiers.
    pub fn ecrire(&self) -> Option<Vec<u8>> {
        let elements = self.elements.iter().map(|(nom, genre)| {
            let rang = GENRES.iter().position(|g| g == genre).unwrap_or_default();
            (OctetsEcrits::de(nom.octets().to_vec()), rang as u8)
        });
        let ecrits = Ecrits {
            version: VERSION,
            de: self.de.clone(),
            elements: elements.collect(),
            incomplets: self.incomplets,
            coupes: self.coupes,
        };
        let octets = serde_json::to_vec(&ecrits).ok()?;
        (octets.len() <= OCTETS_AU_PLUS && self.elements.len() <= AU_PLUS).then_some(octets)
    }

    /// Ce que disent ces octets ; `None` si Récif, dans cette version, n'a pas pu les écrire. Windows arrondit la taille d'un bloc :
    /// des zéros peuvent suivre.
    pub fn lire(octets: &[u8]) -> Option<Self> {
        let fin = octets.iter().rposition(|octet| *octet != 0)? + 1;
        if fin > OCTETS_AU_PLUS {
            return None;
        }
        let ecrits: Ecrits = serde_json::from_slice(&octets[..fin]).ok()?;
        let combien = ecrits.elements.len();
        if ecrits.version != VERSION || combien == 0 || combien > AU_PLUS {
            return None;
        }
        let multimedia = ecrits.de.hote.est_multimedia();
        if multimedia && ecrits.coupes {
            return None;
        }
        let elements = ecrits.elements.into_iter().map(|(nom, genre)| {
            let nom = NomDistant::new(nom.octets())?;
            if multimedia && !Multimedia::chemin_valide(nom.octets()) {
                return None;
            }
            Some((nom, *GENRES.get(usize::from(genre))?))
        });
        let elements = elements.collect::<Option<Vec<_>>>()?;
        let distincts: HashSet<_> = elements.iter().map(|(nom, _)| nom).collect();
        (distincts.len() == combien).then_some(Self {
            de: ecrits.de,
            elements,
            incomplets: ecrits.incomplets,
            coupes: ecrits.coupes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Alias, CheminDistant, Hote, Serie};
    use super::*;

    fn poses(hote: Hote) -> Poses {
        let noms = [&b"a.txt"[..], b"src", br"a\b", b"\xff", "é".as_bytes()];
        Poses {
            de: LieuDistant {
                hote,
                chemin: CheminDistant::new("/srv/app").unwrap(),
            },
            elements: (noms.into_iter().zip(GENRES))
                .map(|(nom, genre)| (NomDistant::new(nom).unwrap(), genre))
                .collect(),
            incomplets: true,
            coupes: false,
        }
    }

    #[test]
    fn ce_qui_s_ecrit_se_relit_au_signe_pres() {
        for hote in [
            Hote::Serveur(Alias::new("alpha").unwrap()),
            Hote::Telephone(Serie::new("SERIE 1").unwrap()),
        ] {
            let poses = poses(hote);
            let mut octets = poses.ecrire().unwrap();
            assert!(Poses::lire(&octets).as_ref() == Some(&poses));
            // La taille d'un bloc de Windows s'arrondit.
            octets.extend([0; 13]);
            assert!(Poses::lire(&octets) == Some(poses));
        }
    }

    #[test]
    fn sur_un_serveur_multimedia_seule_la_copie_de_noms_windows_se_relit() {
        let mut p = poses(Hote::Multimedia(Multimedia::new("Maison").unwrap()));
        assert!(Poses::lire(&p.ecrire().unwrap()).is_none());
        p.elements.truncate(2);
        assert_eq!(Poses::lire(&p.ecrire().unwrap()).as_ref(), Some(&p));
        p.coupes = true;
        assert!(Poses::lire(&p.ecrire().unwrap()).is_none());
    }

    /// N'importe quel programme peut écrire ce format.
    #[test]
    fn ce_que_recif_n_a_pas_pu_ecrire_ne_se_lit_pas() {
        let element = r#"["a.txt",0]"#;
        let ecrit = |version: u32, de: &str, elements: &str, fin: &str| {
            format!(
                r#"{{"version":{version},"de":{de},"elements":[{elements}],"incomplets":false,"coupes":false{fin}}}"#
            )
        };
        let de = r#"{"serveur":"alpha","chemin":"/srv"}"#;
        assert!(Poses::lire(ecrit(1, de, element, "").as_bytes()).is_some());
        for (quoi, faux) in [
            ("une autre version", ecrit(2, de, element, "")),
            ("rien", ecrit(1, de, "", "")),
            ("un champ de plus", ecrit(1, de, element, r#","ordre":1"#)),
            ("un nom qui remonte", ecrit(1, de, r#"["..",0]"#, "")),
            ("un nom qui descend", ecrit(1, de, r#"["a/b",0]"#, "")),
            ("un nom vide", ecrit(1, de, r#"["",0]"#, "")),
            ("un genre inconnu", ecrit(1, de, r#"["a",9]"#, "")),
            (
                "deux fois le même",
                ecrit(1, de, &format!("{element},{element}"), ""),
            ),
            (
                "une option pour ssh",
                ecrit(
                    1,
                    r#"{"serveur":"-oProxyCommand=x","chemin":"/srv"}"#,
                    element,
                    "",
                ),
            ),
            (
                "un chemin relatif",
                ecrit(1, r#"{"serveur":"alpha","chemin":"srv"}"#, element, ""),
            ),
            (
                "deux hôtes",
                ecrit(
                    1,
                    r#"{"serveur":"a","telephone":"b","chemin":"/srv"}"#,
                    element,
                    "",
                ),
            ),
            ("autre chose", "bonjour".to_owned()),
            ("des zéros", "\0\0".to_owned()),
            ("un vide", String::new()),
        ] {
            assert!(Poses::lire(faux.as_bytes()).is_none(), "{quoi}");
        }
    }
}
