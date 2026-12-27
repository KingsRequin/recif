//! Les messages du protocole SFTP, version 3 (R2204) : les écrire et les lire, sans rien ouvrir.
//!
//! Un paquet est une longueur sur quatre octets, puis son corps : un genre, le numéro de la demande, le reste. Tout ce qui
//! vient d'un serveur est hostile : chaque longueur se compare à ce qui est là avant de servir, et un nombre d'éléments
//! annoncé ne réserve aucune place. Le texte qu'un serveur joint à un refus se saute : il n'a pas de champ où entrer.

mod attributs;
mod debug;
mod lecteur;

use super::{Panne, Place};
pub use attributs::Attributs;
use lecteur::Lecteur;

/// Le plus long corps qui se prenne ; au-delà, la session se ferme.
pub const PAQUET_MAX: usize = 1 << 20;

/// La seule version que parle OpenSSH.
pub const VERSION: u32 = 3;

/// La plus longue poignée que le protocole permette.
const POIGNEE_MAX: usize = 256;

/// Un paquet qui n'est pas ce que dit le protocole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Illisible;

/// La longueur du corps qui suit ces quatre octets, si elle est permise.
pub fn longueur(entete: [u8; 4]) -> Result<usize, Illisible> {
    match u32::from_be_bytes(entete) as usize {
        longueur @ 1..=PAQUET_MAX => Ok(longueur),
        _ => Err(Illisible),
    }
}

/// Le numéro de la demande à laquelle répond ce corps.
pub fn numero(corps: &[u8]) -> Result<u32, Illisible> {
    let mut l = Lecteur(corps);
    l.octet()?;
    l.nombre()
}

/// Comment un fichier s'ouvre (`SSH_FXF_…`).
pub mod acces {
    pub const LIRE: u32 = 0x01;
    pub const ECRIRE: u32 = 0x02;
    pub const CREER: u32 = 0x08;
    /// Avec [`CREER`] : échoue si le nom existe.
    pub const NEUF: u32 = 0x20;
}

/// Les réponses sans contenu (`SSH_FX_…`).
pub mod statut {
    pub const FAIT: u32 = 0;
    pub const FIN: u32 = 1;
    pub const ABSENT: u32 = 2;
    pub const DROIT: u32 = 3;
    pub const ECHEC: u32 = 4;
    pub const MAUVAIS: u32 = 5;
    pub const INCONNU: u32 = 8;
}

/// Ce que dit un refus. OpenSSH y perd des causes : « absent » vaut aussi pour des liens sans fin, et pour un fichier pris
/// pour un dossier.
pub fn panne(statut: u32) -> Panne {
    match statut {
        statut::ABSENT => Panne::Introuvable,
        statut::DROIT => Panne::DroitRefuse,
        statut::INCONNU => Panne::NonPrisEnCharge,
        _ => Panne::Autre,
    }
}

/// De même, pour un geste qui change quelque chose : OpenSSH y dit « mauvais message » d'un nom que son disque ne prend pas.
pub fn panne_d_un_changement(statut: u32) -> Panne {
    match statut {
        statut::MAUVAIS => Panne::NomRefuse,
        _ => panne(statut),
    }
}

/// Les extensions d'OpenSSH dont Récif se sert.
pub mod extension {
    pub const LIMITES: &[u8] = b"limits@openssh.com";
    pub const PLACE: &[u8] = b"statvfs@openssh.com";
    /// Fait écrire un fichier ouvert sur le disque.
    pub const VIDER: &[u8] = b"fsync@openssh.com";
    /// Renomme en remplaçant d'un coup ce qui porte déjà le nom.
    pub const REMPLACER: &[u8] = b"posix-rename@openssh.com";
}

/// Ce qui se demande à un serveur.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Demande<'a> {
    Ouvrir {
        chemin: &'a [u8],
        /// Voir [`acces`].
        acces: u32,
        attributs: Attributs,
    },
    Fermer(&'a [u8]),
    Lire {
        poignee: &'a [u8],
        position: u64,
        taille: u32,
    },
    Ecrire {
        poignee: &'a [u8],
        position: u64,
        octets: &'a [u8],
    },
    /// L'état de l'élément lui-même, même d'un lien.
    Etat(&'a [u8]),
    /// L'état d'un fichier ouvert.
    EtatOuvert(&'a [u8]),
    /// Règle un fichier ouvert. `SETSTAT`, qui le ferait par son nom, n'est pas ici : il suivrait un lien mis à sa place.
    ReglerOuvert {
        poignee: &'a [u8],
        attributs: Attributs,
    },
    OuvrirDossier(&'a [u8]),
    LireDossier(&'a [u8]),
    Effacer(&'a [u8]),
    CreerDossier {
        chemin: &'a [u8],
        attributs: Attributs,
    },
    EffacerDossier(&'a [u8]),
    CheminReel(&'a [u8]),
    /// L'état de ce à quoi mène le chemin, tous les liens suivis.
    EtatSuivi(&'a [u8]),
    Renommer {
        de: &'a [u8],
        vers: &'a [u8],
    },
    Cible(&'a [u8]),
    /// Une demande hors du protocole, par son nom ; `reste` est déjà mis en forme (voir [`avec_des_textes`]).
    Etendue {
        nom: &'a [u8],
        reste: &'a [u8],
    },
}

impl<'a> Demande<'a> {
    /// Vrai si la réponse est une poignée, à refermer.
    pub fn ouvre(&self) -> bool {
        matches!(self, Self::Ouvrir { .. } | Self::OuvrirDossier(_))
    }

    /// Le paquet entier.
    pub fn ecrire(&self, numero: u32) -> Vec<u8> {
        let (genre, premier) = match *self {
            Self::Ouvrir { chemin, .. } => (3, chemin),
            Self::Fermer(poignee) => (4, poignee),
            Self::Lire { poignee, .. } => (5, poignee),
            Self::Ecrire { poignee, .. } => (6, poignee),
            Self::Etat(chemin) => (7, chemin),
            Self::EtatOuvert(poignee) => (8, poignee),
            Self::ReglerOuvert { poignee, .. } => (10, poignee),
            Self::OuvrirDossier(chemin) => (11, chemin),
            Self::LireDossier(poignee) => (12, poignee),
            Self::Effacer(chemin) => (13, chemin),
            Self::CreerDossier { chemin, .. } => (14, chemin),
            Self::EffacerDossier(chemin) => (15, chemin),
            Self::CheminReel(chemin) => (16, chemin),
            Self::EtatSuivi(chemin) => (17, chemin),
            Self::Renommer { de, .. } => (18, de),
            Self::Cible(chemin) => (19, chemin),
            Self::Etendue { nom, .. } => (200, nom),
        };
        paquet(genre, |corps| {
            nombre(corps, numero);
            texte(corps, premier);
            match *self {
                Self::Ouvrir {
                    acces, attributs, ..
                } => {
                    nombre(corps, acces);
                    attributs.ecrire(corps);
                }
                Self::Lire {
                    position, taille, ..
                } => {
                    corps.extend(position.to_be_bytes());
                    nombre(corps, taille);
                }
                Self::Ecrire {
                    position, octets, ..
                } => {
                    corps.extend(position.to_be_bytes());
                    texte(corps, octets);
                }
                Self::ReglerOuvert { attributs, .. } | Self::CreerDossier { attributs, .. } => {
                    attributs.ecrire(corps)
                }
                Self::Renommer { vers, .. } => texte(corps, vers),
                Self::Etendue { reste, .. } => corps.extend(reste),
                _ => {}
            }
        })
    }

    /// Le numéro et la demande que porte ce corps.
    pub fn lire(corps: &'a [u8]) -> Result<(u32, Self), Illisible> {
        let mut l = Lecteur(corps);
        let (genre, numero, premier) = (l.octet()?, l.nombre()?, l.texte()?);
        let demande = match genre {
            3 => Self::Ouvrir {
                chemin: premier,
                acces: l.nombre()?,
                attributs: l.attributs()?,
            },
            4 => Self::Fermer(premier),
            5 => Self::Lire {
                poignee: premier,
                position: l.grand()?,
                taille: l.nombre()?,
            },
            6 => Self::Ecrire {
                poignee: premier,
                position: l.grand()?,
                octets: l.texte()?,
            },
            7 => Self::Etat(premier),
            8 => Self::EtatOuvert(premier),
            10 => Self::ReglerOuvert {
                poignee: premier,
                attributs: l.attributs()?,
            },
            11 => Self::OuvrirDossier(premier),
            12 => Self::LireDossier(premier),
            13 => Self::Effacer(premier),
            14 => Self::CreerDossier {
                chemin: premier,
                attributs: l.attributs()?,
            },
            15 => Self::EffacerDossier(premier),
            16 => Self::CheminReel(premier),
            17 => Self::EtatSuivi(premier),
            18 => Self::Renommer {
                de: premier,
                vers: l.texte()?,
            },
            19 => Self::Cible(premier),
            200 => Self::Etendue {
                nom: premier,
                reste: l.0,
            },
            _ => return Err(Illisible),
        };
        Ok((numero, demande))
    }
}

/// Un élément d'un dossier, ou un chemin rendu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Nomme<'a> {
    pub nom: &'a [u8],
    pub attributs: Attributs,
}

/// Ce que répond un serveur.
#[derive(Clone, PartialEq, Eq)]
pub enum Reponse<'a> {
    /// Voir [`statut`]. Le texte qui l'accompagne n'est pas gardé.
    Statut(u32),
    Poignee(&'a [u8]),
    Donnees(&'a [u8]),
    Noms(Vec<Nomme<'a>>),
    Etat(Attributs),
    Etendue(&'a [u8]),
}

impl<'a> Reponse<'a> {
    pub fn ecrire(&self, numero: u32) -> Vec<u8> {
        let genre = match self {
            Self::Statut(_) => 101,
            Self::Poignee(_) => 102,
            Self::Donnees(_) => 103,
            Self::Noms(_) => 104,
            Self::Etat(_) => 105,
            Self::Etendue(_) => 201,
        };
        paquet(genre, |corps| {
            nombre(corps, numero);
            match self {
                Self::Statut(statut) => {
                    nombre(corps, *statut);
                    texte(corps, b"");
                    texte(corps, b"");
                }
                Self::Poignee(octets) | Self::Donnees(octets) => texte(corps, octets),
                Self::Noms(noms) => {
                    nombre(corps, noms.len() as u32);
                    for nomme in noms {
                        texte(corps, nomme.nom);
                        texte(corps, b"");
                        nomme.attributs.ecrire(corps);
                    }
                }
                Self::Etat(attributs) => attributs.ecrire(corps),
                Self::Etendue(octets) => corps.extend(*octets),
            }
        })
    }

    /// Le numéro de la demande, et sa réponse.
    pub fn lire(corps: &'a [u8]) -> Result<(u32, Self), Illisible> {
        let mut l = Lecteur(corps);
        let (genre, numero) = (l.octet()?, l.nombre()?);
        let reponse = match genre {
            101 => Self::Statut(l.nombre()?),
            102 => match l.texte()? {
                poignee if poignee.len() <= POIGNEE_MAX => Self::Poignee(poignee),
                _ => return Err(Illisible),
            },
            103 => Self::Donnees(l.texte()?),
            104 => {
                let annonces = l.nombre()?;
                let mut noms = Vec::new();
                for _ in 0..annonces {
                    let nom = l.texte()?;
                    // La ligne de `ls -l`, faite pour un humain.
                    l.texte()?;
                    let attributs = l.attributs()?;
                    noms.push(Nomme { nom, attributs });
                }
                Self::Noms(noms)
            }
            105 => Self::Etat(l.attributs()?),
            201 => Self::Etendue(l.0),
            _ => return Err(Illisible),
        };
        Ok((numero, reponse))
    }
}

/// Le premier paquet, de Récif.
pub fn bonjour() -> Vec<u8> {
    paquet(1, |corps| nombre(corps, VERSION))
}

/// Le premier paquet du serveur : sa version, et les extensions qu'il connaît.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accueil {
    pub version: u32,
    pub extensions: Vec<Vec<u8>>,
}

impl Accueil {
    pub fn ecrire(&self) -> Vec<u8> {
        paquet(2, |corps| {
            nombre(corps, self.version);
            for extension in &self.extensions {
                texte(corps, extension);
                texte(corps, b"1");
            }
        })
    }

    pub fn lire(corps: &[u8]) -> Result<Self, Illisible> {
        let mut l = Lecteur(corps);
        if l.octet()? != 2 {
            return Err(Illisible);
        }
        let version = l.nombre()?;
        let mut extensions = Vec::new();
        while !l.0.is_empty() {
            extensions.push(l.texte()?.to_vec());
            l.texte()?;
        }
        Ok(Self {
            version,
            extensions,
        })
    }

    pub fn connait(&self, extension: &[u8]) -> bool {
        self.extensions.iter().any(|e| e == extension)
    }
}

/// Le reste d'une demande étendue qui ne porte que des chemins, ou une poignée.
pub fn avec_des_textes(textes: &[&[u8]]) -> Vec<u8> {
    let mut reste = Vec::new();
    textes.iter().for_each(|t| texte(&mut reste, t));
    reste
}

/// L'inverse de [`avec_des_textes`].
pub fn les_textes(mut reste: &[u8]) -> Result<Vec<&[u8]>, Illisible> {
    let mut textes = Vec::new();
    while !reste.is_empty() {
        let mut l = Lecteur(reste);
        textes.push(l.texte()?);
        reste = l.0;
    }
    Ok(textes)
}

/// Ce que répond [`extension::LIMITES`] : le plus qu'une lecture, puis une écriture, puisse porter ; zéro : pas dit.
pub fn limites(reponse: &[u8]) -> Result<(u64, u64), Illisible> {
    let mut l = Lecteur(reponse);
    l.grand()?;
    Ok((l.grand()?, l.grand()?))
}

/// Ce que répond [`extension::PLACE`] : onze nombres, comme `statvfs`.
pub fn place(reponse: &[u8]) -> Result<Place, Illisible> {
    let mut l = Lecteur(reponse);
    l.grand()?;
    let (bloc, blocs) = (l.grand()?, l.grand()?);
    l.grand()?;
    // Ce qui reste au compte, sans la part gardée pour `root`.
    let libres = l.grand()?;
    Ok(Place {
        libre: libres.saturating_mul(bloc),
        total: blocs.saturating_mul(bloc),
    })
}

/// Le numéro du volume, dans cette même réponse.
pub fn volume(reponse: &[u8]) -> Result<u64, Illisible> {
    let mut l = Lecteur(reponse);
    for _ in 0..8 {
        l.grand()?;
    }
    l.grand()
}

/// Un paquet de ce genre, sa longueur devant.
fn paquet(genre: u8, remplir: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut paquet = vec![0, 0, 0, 0, genre];
    remplir(&mut paquet);
    let longueur = (paquet.len() - 4) as u32;
    paquet[..4].copy_from_slice(&longueur.to_be_bytes());
    paquet
}

fn nombre(corps: &mut Vec<u8>, nombre: u32) {
    corps.extend(nombre.to_be_bytes());
}

fn texte(corps: &mut Vec<u8>, octets: &[u8]) {
    nombre(corps, octets.len() as u32);
    corps.extend(octets);
}

#[cfg(test)]
mod regles;
#[cfg(test)]
mod tests;
