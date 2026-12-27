//! L'écriture des réglages, sur le fil de leur écrivain : relire les octets, y rejouer ce qui attend, vérifier que rien
//! n'a bougé, remplacer d'un coup (R2802).

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use recif_core::reglages::fichier::{self, Constat};
use recif_core::reglages::{Changement, Reglages};
use recif_core::stockage::{ecrire_atomique, lire_octets, mettre_de_cote};

use super::dossiers_suivis;

/// Un fichier qui bouge à chaque lecture se reprend, au plus, tant de fois.
const REPRISES: usize = 3;
/// Plus que la marque d'ordre des octets, que la limite ne compte pas.
const MARGE: u64 = 16;

/// Des changements et leur numéro, dans l'ordre des gestes.
type Numerotes = Vec<(u64, Changement)>;

/// Tout ce qui attend d'être écrit : d'une rafale, l'écrivain ne voit que la dernière.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct File {
    /// Dans l'ordre ; ceux que le fichier a refusés y restent.
    pub changements: Vec<(u64, Changement)>,
    /// Le numéro du dernier changement, écrit ou non.
    pub dernier: u64,
    /// L'empreinte du fichier mal écrit qu'un neuf doit remplacer : lui seul, tel que la page le montrait.
    pub neuf: Option<u64>,
    /// Combien de fois le fichier a été relu : ce qu'il refusait se retente.
    pub reprises: u64,
}

/// Ce que l'écrivain rapporte au fil de l'interface.
#[derive(Debug, PartialEq)]
pub enum Issue {
    Ecrits {
        /// Le numéro du dernier changement que le fichier a.
        jusqu_a: u64,
        /// Ceux d'avant qu'il n'a pas : leur clé ne sait pas se changer sans perte.
        refuses: Vec<u64>,
        /// Les clés que la main a corrigées, et dont le fichier dit autre chose que le geste qui attendait : lui est perdu.
        remplaces: Vec<&'static str>,
        /// Ce que vaut le fichier : ce que la main y a changé entre-temps y est aussi.
        lus: Box<(Reglages, Constat)>,
        /// Le nom que l'ancien fichier, mal écrit, a pris en laissant sa place.
        garde: Option<String>,
    },
    /// Mal écrit, ou d'un Récif plus récent, le fichier ne se réécrit pas : le retenter n'y changerait rien.
    Refuse(Constat),
    /// Windows refuse, malgré tous les essais.
    Panne,
}

/// Pourquoi rien ne s'est écrit.
#[derive(Debug)]
enum Refus {
    /// Ce que vaut le fichier, et ses octets.
    Fichier(Constat, Option<Vec<u8>>),
    Windows(io::Error),
}

impl From<io::Error> for Refus {
    fn from(e: io::Error) -> Self {
        Self::Windows(e)
    }
}

/// Ce qui s'est écrit.
#[derive(Debug)]
struct Ecrit {
    /// Les numéros de ceux qui restaient à faire.
    tentes: Vec<u64>,
    /// Ceux que leur clé refuse.
    refuses: Numerotes,
    /// Les octets qu'a maintenant le fichier.
    octets: Option<Vec<u8>>,
    /// La copie de l'ancien.
    copie: Option<PathBuf>,
}

pub struct Ouvrier {
    chemin: PathBuf,
    ecrits: u64,
    reprises: u64,
    /// Ceux que le fichier refuse, eux seuls (R2842) ou tous, mal écrit (R3060), et ce qui était écrit là où ils visent au
    /// premier refus : si cela change, la main l'a corrigé, et elle a le dernier mot.
    refuses: Vec<(u64, String)>,
}

impl Ouvrier {
    pub fn nouveau(chemin: PathBuf) -> Self {
        Self {
            chemin,
            ecrits: 0,
            reprises: 0,
            refuses: Vec::new(),
        }
    }

    /// Écrit ce que le fichier n'a pas encore ; `None` s'il a tout. En erreur, rien n'est écrit, et cela se retente.
    pub fn ecrire(&mut self, file: &File) -> io::Result<Option<Issue>> {
        // Un geste plus récent a pu en remplacer un.
        (self.refuses).retain(|(numero, _)| file.changements.iter().any(|(n, _)| n == numero));
        let neufs = file.changements.iter().any(|(n, _)| *n > self.ecrits);
        let a_reprendre = file.reprises > self.reprises && !self.refuses.is_empty();
        if !neufs && !a_reprendre && file.neuf.is_none() {
            return Ok(None);
        }
        let cible = cible_de(&self.chemin);
        let restent = |lus: Option<&[u8]>, remplace: bool| -> Numerotes {
            let reste = |(numero, changement): &&(u64, Changement)| {
                let refuse = self.refuses.iter().find(|(n, _)| n == numero);
                match refuse {
                    // Le fichier neuf commence avec tout ce qui attend.
                    Some(_) if remplace => true,
                    Some((_, empreinte)) => changement.empreinte(lus) == *empreinte,
                    None => *numero > self.ecrits,
                }
            };
            file.changements.iter().filter(reste).cloned().collect()
        };
        let ecrit = ecrire_sur(&cible, restent, file.neuf, lire_borne);
        let Ecrit {
            tentes,
            refuses,
            octets,
            copie,
        } = match ecrit {
            Ok(ecrit) => ecrit,
            Err(Refus::Fichier(constat, octets)) => {
                let octets = octets.as_deref().map(fichier::lisibles);
                for (numero, changement) in &file.changements {
                    if !self.refuses.iter().any(|(n, _)| n == numero) {
                        let empreinte = changement.empreinte(octets.as_deref());
                        self.refuses.push((*numero, empreinte));
                    }
                }
                return Ok(Some(Issue::Refuse(constat)));
            }
            Err(Refus::Windows(e)) => return Err(e),
        };
        let lus = fichier::lire(octets.as_deref());
        let remplaces = file.changements.iter().filter(|(numero, changement)| {
            let refuse = self.refuses.iter().any(|(n, _)| n == numero);
            refuse && !tentes.contains(numero) && change(changement, &lus.0)
        });
        let remplaces = remplaces.map(|(_, c)| c.cle()).collect();
        self.ecrits = file.dernier;
        self.reprises = file.reprises;
        let empreintes = refuses.iter().map(|(numero, changement)| {
            let empreinte = changement.empreinte(octets.as_deref());
            (*numero, empreinte)
        });
        self.refuses = empreintes.collect();
        Ok(Some(Issue::Ecrits {
            jusqu_a: file.dernier,
            refuses: refuses.into_iter().map(|(numero, _)| numero).collect(),
            remplaces,
            lus: Box::new(lus),
            garde: copie.and_then(|c| Some(c.file_name()?.to_string_lossy().into_owned())),
        }))
    }
}

/// Vrai si ce geste, qu'un dossier renommé n'a pas fait tout seul, donnerait autre chose que ces réglages.
fn change(geste: &Changement, reglages: &Reglages) -> bool {
    let mut voulus = reglages.clone();
    geste.appliquer(&mut voulus);
    dossiers_suivis(geste) == 0 && voulus != *reglages
}

/// Les octets de `chemin` ; de ce qui est trop gros pour être des réglages, juste assez pour le savoir.
pub fn lire_borne(chemin: &Path) -> io::Result<Option<Vec<u8>>> {
    let trop = fichier::TAILLE_MAX as u64 + MARGE;
    if fs::metadata(chemin).is_ok_and(|m| m.len() > trop) {
        let mut debut = Vec::new();
        fs::File::open(chemin)?.take(trop).read_to_end(&mut debut)?;
        return Ok(Some(debut));
    }
    lire_octets(chemin)
}

/// Le fichier où mène `chemin` : remplacer un lien le perdrait, et laisserait l'ancien fichier là où il mène.
fn cible_de(chemin: &Path) -> PathBuf {
    if let Ok(vrai) = fs::canonicalize(chemin) {
        return vrai;
    }
    // Un lien vers un fichier qui n'est pas encore là.
    match fs::read_link(chemin) {
        Ok(vers) => chemin.parent().unwrap_or(Path::new("")).join(vers),
        Err(_) => chemin.to_path_buf(),
    }
}

/// Rejoue sur `cible`, lue par `lire`, ce qui `restent` à faire de ces octets. Mal écrite, elle est mise de côté et
/// repart de rien si elle a l'empreinte `neuf` : `restent` l'apprend.
fn ecrire_sur(
    cible: &Path,
    restent: impl Fn(Option<&[u8]>, bool) -> Numerotes,
    neuf: Option<u64>,
    mut lire: impl FnMut(&Path) -> io::Result<Option<Vec<u8>>>,
) -> Result<Ecrit, Refus> {
    for _ in 0..REPRISES {
        let lus = lire(cible)?;
        let (_, constat) = fichier::lire(lus.as_deref());
        let remplace =
            matches!(constat, Constat::Abime { empreinte, .. } if neuf == Some(empreinte));
        if !remplace && matches!(constat, Constat::Abime { .. } | Constat::PlusRecent) {
            return Err(Refus::Fichier(constat, lus));
        }
        let depart = lus.as_deref().filter(|_| !remplace);
        let a_faire = restent(depart, remplace);
        let tentes = a_faire.iter().map(|(numero, _)| *numero).collect();
        let (refuses, voulus) = match rejouer(depart, a_faire) {
            Ok(rejoues) => rejoues,
            Err(constat) => return Err(Refus::Fichier(constat, lus)),
        };
        // Un aller et retour ne crée pas de fichier.
        let rien = lus.is_none() && fichier::lire(Some(&voulus)).0 == Reglages::default();
        if rien || lus.as_deref() == Some(&voulus[..]) {
            return Ok(Ecrit {
                tentes,
                refuses,
                octets: lus,
                copie: None,
            });
        }
        let copie = match remplace {
            true => mettre_de_cote(cible)?,
            false => None,
        };
        if lire(cible)? != lus {
            continue;
        }
        ecrire_atomique(cible, &voulus)?;
        return Ok(Ecrit {
            tentes,
            refuses,
            octets: Some(voulus),
            copie,
        });
    }
    Err(io::Error::other("le fichier change à chaque lecture").into())
}

/// Ces octets avec chaque changement que sa clé accepte, et les autres.
fn rejouer(octets: Option<&[u8]>, changements: Numerotes) -> Result<(Numerotes, Vec<u8>), Constat> {
    let mut refuses = Vec::new();
    let mut voulus = fichier::reecrire(octets, &[])?;
    for (numero, changement) in changements {
        match fichier::reecrire(Some(&voulus), std::slice::from_ref(&changement)) {
            Ok(apres) => voulus = apres,
            Err(Constat::Fausses(_)) => refuses.push((numero, changement)),
            Err(constat) => return Err(constat),
        }
    }
    Ok((refuses, voulus))
}

#[cfg(test)]
mod tests;
