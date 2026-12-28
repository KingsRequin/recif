//! Ce que l'aperçu lit d'un élément distant, et quand (R2217) : d'un serveur, rien sans un geste ; d'un téléphone, un
//! fichier choisi que l'aperçu sait montrer, image, texte ou son, sauf un gros.

use super::regles::LIT_SEUL;
use super::{EntreeDistante, Etat, Genre, Hote};
use crate::apercu::Genre as Lecteur;

/// Ce que gardent, ensemble, les copies que l'aperçu a fait venir ; un fichier plus gros ne vient pas.
pub const CACHE_MAX: u64 = 200 << 20;
/// Le plus gros fichier d'un téléphone qui vient sans qu'on le demande.
pub const SEUL_MAX: u64 = 20 << 20;

const SPECIAL: &str = "Une prise, un tube ou un périphérique : Récif ne le lit jamais.";
const ILLISIBLE: &str = "Ce lieu n'en dit rien de plus.";
const VIDE: &str = "Fichier vide.";
const TROP_GROS: &str = "Trop gros pour l'aperçu, qui s'arrête à 200 Mo.";
/// Windows irait chercher son icône, ou sa cible, là où il le dit.
const RACCOURCI: &str = "Un raccourci de Windows ne se lit pas d'ici.";
/// Office refuse un document marqué comme venu d'ailleurs, et la copie l'est.
const OFFICE: &str = "Office ne montre pas d'aperçu d'un document venu d'ailleurs.";
pub const LIEN_CASSE: &str = "Ce lien ne mène nulle part.";

/// Ce qui se lit d'un élément choisi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ALire {
    /// Rien, et rien à en dire : un dossier.
    Rien,
    /// Rien, et pourquoi.
    Jamais(&'static str),
    /// Où mène ce lien.
    Cible { seule: bool },
    /// Son contenu.
    Contenu { seul: bool, taille: u64 },
}

impl ALire {
    /// Vrai si la lecture part sans qu'on la demande.
    pub fn part_seule(self) -> bool {
        matches!(
            self,
            Self::Cible { seule: true } | Self::Contenu { seul: true, .. }
        )
    }
}

/// Vrai pour ce que l'aperçu montre à coup sûr, et qui vaut de le faire venir sans qu'on le demande.
fn se_montre_seul(lecteur: Lecteur) -> bool {
    use Lecteur::{Animation, Code, Image, Markdown, Son, Texte, Vectoriel};
    matches!(
        lecteur,
        Image | Animation | Vectoriel | Texte | Code | Markdown | Son
    )
}

/// Ce qui se lit de `element`, choisi chez `hote`. `lecteur` : ce que son nom, ou celui de sa cible, annonce ; `suivi` : l'état
/// de ce à quoi mène un lien déjà suivi, ou `None` au bout d'un lien cassé.
pub fn a_lire(
    hote: &Hote,
    element: &EntreeDistante,
    suivi: Option<Option<Etat>>,
    lecteur: Lecteur,
) -> ALire {
    let seul = match hote {
        Hote::Serveur(_) | Hote::Multimedia(_) => LIT_SEUL.serveur,
        Hote::Telephone(_) => LIT_SEUL.telephone,
    };
    let etat = match (element.etat.genre, suivi) {
        (Genre::Lien, None) => return ALire::Cible { seule: seul },
        (Genre::Lien, Some(None)) => return ALire::Jamais(LIEN_CASSE),
        (Genre::Lien, Some(Some(etat))) => etat,
        _ => element.etat,
    };
    match etat.genre {
        Genre::Dossier => ALire::Rien,
        Genre::Special => ALire::Jamais(SPECIAL),
        Genre::Illisible | Genre::Lien => ALire::Jamais(ILLISIBLE),
        Genre::Fichier if etat.taille == 0 => ALire::Jamais(VIDE),
        Genre::Fichier if lecteur == Lecteur::Raccourci => ALire::Jamais(RACCOURCI),
        Genre::Fichier if lecteur == Lecteur::Office => ALire::Jamais(OFFICE),
        Genre::Fichier if etat.taille > CACHE_MAX => ALire::Jamais(TROP_GROS),
        Genre::Fichier => ALire::Contenu {
            seul: seul && se_montre_seul(lecteur) && etat.taille <= SEUL_MAX,
            taille: etat.taille,
        },
    }
}

/// Les droits tels que `ls` les écrit : « rw-r--r-- ».
pub fn droits_lisibles(droits: u32) -> String {
    let lettre = |rang: u32| {
        let (mis, special) = (
            droits >> (8 - rang) & 1 == 1,
            droits >> (11 - rang / 3) & 1 == 1,
        );
        match (rang % 3, mis, special) {
            (0, true, _) => 'r',
            (1, true, _) => 'w',
            (2, true, false) => 'x',
            (2, vrai, true) => match (rang, vrai) {
                (8, true) => 't',
                (8, false) => 'T',
                (_, true) => 's',
                (_, false) => 'S',
            },
            _ => '-',
        }
    };
    (0..9).map(lettre).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distant::{Alias, NomDistant, Serie};

    fn element(genre: Genre, taille: u64) -> EntreeDistante {
        EntreeDistante {
            nom: NomDistant::new("a").unwrap(),
            etat: Etat {
                genre,
                taille,
                ..Etat::default()
            },
            cible: None,
        }
    }

    fn serveur() -> Hote {
        Hote::Serveur(Alias::new("alpha").unwrap())
    }

    fn telephone() -> Hote {
        Hote::Telephone(Serie::new("SERIE-1").unwrap())
    }

    #[test]
    fn rien_ne_part_seul_d_un_serveur() {
        for genre in [Genre::Fichier, Genre::Lien, Genre::Dossier, Genre::Special] {
            for lecteur in [Lecteur::Image, Lecteur::Texte, Lecteur::Video] {
                for suivi in [
                    None,
                    Some(None),
                    Some(Some(element(Genre::Fichier, 9).etat)),
                ] {
                    let lu = a_lire(&serveur(), &element(genre, 12), suivi, lecteur);
                    assert!(!lu.part_seule(), "{genre:?} {lecteur:?} : {lu:?}");
                }
            }
        }
        let texte = a_lire(
            &serveur(),
            &element(Genre::Fichier, 12),
            None,
            Lecteur::Texte,
        );
        assert_eq!(
            texte,
            ALire::Contenu {
                seul: false,
                taille: 12
            }
        );
    }

    #[test]
    fn un_telephone_lit_seul_ce_qui_est_petit_et_se_montre() {
        let lu = |taille, lecteur| {
            a_lire(
                &telephone(),
                &element(Genre::Fichier, taille),
                None,
                lecteur,
            )
        };
        let seul = |taille, lecteur| lu(taille, lecteur).part_seule();
        assert!(seul(SEUL_MAX, Lecteur::Image));
        assert!(!seul(SEUL_MAX + 1, Lecteur::Image));
        for lecteur in [
            Lecteur::Animation,
            Lecteur::Vectoriel,
            Lecteur::Texte,
            Lecteur::Code,
            Lecteur::Markdown,
            Lecteur::Son,
        ] {
            assert!(seul(12, lecteur), "{lecteur:?}");
        }
        for lecteur in [
            Lecteur::Video,
            Lecteur::Pdf,
            Lecteur::Archive,
            Lecteur::Police,
            Lecteur::Programme,
            Lecteur::Modele3d,
            Lecteur::Autre,
        ] {
            let sur_demande = ALire::Contenu {
                seul: false,
                taille: 12,
            };
            assert_eq!(lu(12, lecteur), sur_demande, "{lecteur:?}");
        }
        assert_eq!(lu(12, Lecteur::Office), ALire::Jamais(OFFICE));
        let taille = CACHE_MAX;
        assert_eq!(
            lu(taille, Lecteur::Video),
            ALire::Contenu {
                seul: false,
                taille
            }
        );
        assert_eq!(lu(taille + 1, Lecteur::Video), ALire::Jamais(TROP_GROS));
        assert_eq!(lu(0, Lecteur::Texte), ALire::Jamais(VIDE));
        assert_eq!(lu(12, Lecteur::Raccourci), ALire::Jamais(RACCOURCI));
    }

    #[test]
    fn un_lien_se_suit_puis_se_juge_par_ce_qu_il_vise() {
        let lien = element(Genre::Lien, 7);
        let lu = |suivi| a_lire(&telephone(), &lien, suivi, Lecteur::Image);
        assert_eq!(lu(None), ALire::Cible { seule: true });
        assert_eq!(lu(Some(None)), ALire::Jamais(LIEN_CASSE));
        let vise = |genre, taille| lu(Some(Some(element(genre, taille).etat)));
        assert_eq!(
            vise(Genre::Fichier, 30),
            ALire::Contenu {
                seul: true,
                taille: 30
            }
        );
        assert_eq!(vise(Genre::Dossier, 0), ALire::Rien);
        assert_eq!(vise(Genre::Special, 0), ALire::Jamais(SPECIAL));
    }

    #[test]
    fn les_droits_s_ecrivent_comme_ls() {
        for (droits, attendu) in [
            (0o644, "rw-r--r--"),
            (0o755, "rwxr-xr-x"),
            (0o000, "---------"),
            (0o4755, "rwsr-xr-x"),
            (0o4644, "rwSr--r--"),
            (0o2755, "rwxr-sr-x"),
            (0o1777, "rwxrwxrwt"),
            (0o1776, "rwxrwxrwT"),
        ] {
            assert_eq!(droits_lisibles(droits), attendu, "{droits:o}");
        }
    }
}
