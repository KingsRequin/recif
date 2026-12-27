//! La mesure des outils, `recif.exe --essai-outils <lot|archives|doublons|etiquettes>` : elle fabrique ses fichiers dans un
//! dossier temporaire à elle, y fait travailler le vrai moteur de l'outil, efface tout et sort. Ni fenêtre, ni corbeille,
//! ni presse-papiers. Le journal n'en reçoit que des nombres. `RECIF_MESURE_NOMBRE` change le nombre de fichiers, et rend
//! les gros fichiers petits ; `RECIF_MESURE_GROS` leur donne alors une taille, en Mo.

mod archives;
mod doublons;
mod etiquettes;
mod lot;

use std::error::Error;
use std::ffi::OsStr;
use std::fmt::Display;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use recif_sys::operations::{Annulation, Avancee, Bilan, Demande, Options};

use super::texte_ms;
use crate::exterieur::{self, Accords, Exterieur};
use crate::journal;

/// Chaque mesure se fait trois fois : la médiane écarte un passage dérangé.
const PASSES: usize = 3;
/// Le nombre de fichiers de chaque outil.
const NOMBRE: usize = 10_000;

type Rendu<T = ()> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outil {
    Lot,
    Archives,
    Doublons,
    Etiquettes,
}

impl Outil {
    pub fn nomme(nom: &OsStr) -> Option<Self> {
        Some(match nom.to_str()? {
            "lot" => Self::Lot,
            "archives" => Self::Archives,
            "doublons" => Self::Doublons,
            "etiquettes" => Self::Etiquettes,
            _ => return None,
        })
    }

    fn nom(self) -> &'static str {
        match self {
            Self::Lot => "lot",
            Self::Archives => "archives",
            Self::Doublons => "doublons",
            Self::Etiquettes => "etiquettes",
        }
    }
}

/// Mesure `outil` sur ce fil, sans boucle d'événements.
pub fn mesurer(outil: Outil) -> Rendu {
    exterieur::poser(Exterieur::Reel);
    let demande = |nom| std::env::var(nom).ok()?.parse::<usize>().ok();
    let nombre = demande("RECIF_MESURE_NOMBRE");
    let mut atelier = Atelier::nouveau(outil, nombre.unwrap_or(NOMBRE).max(20), nombre.is_none())?;
    atelier.gros = demande("RECIF_MESURE_GROS").map(|mo| (mo as u64) << 20);
    match outil {
        Outil::Lot => lot::mesurer(&atelier),
        Outil::Archives => archives::mesurer(&atelier),
        Outil::Doublons => doublons::mesurer(&atelier),
        Outil::Etiquettes => etiquettes::mesurer(&atelier),
    }
}

/// Le dossier de la mesure, effacé quand il est lâché.
struct Atelier {
    outil: Outil,
    racine: PathBuf,
    nombre: usize,
    /// À sa vraie taille : sinon, rien de gros ne s'écrit, et aucun autre programme ne se lance.
    entier: bool,
    /// La taille d'un gros fichier quand la mesure n'est pas entière.
    gros: Option<u64>,
}

impl Atelier {
    fn nouveau(outil: Outil, nombre: usize, entier: bool) -> io::Result<Self> {
        let nom = format!("recif-essai-outils-{}", std::process::id());
        let racine = std::env::temp_dir().join(nom);
        fs::create_dir(&racine)?;
        Ok(Self {
            outil,
            racine,
            nombre,
            entier,
            gros: None,
        })
    }

    fn dossier(&self, nom: &str) -> io::Result<PathBuf> {
        let dossier = self.racine.join(nom);
        fs::create_dir(&dossier)?;
        Ok(dossier)
    }

    fn dire(&self, quoi: impl Display) {
        journal::info(format_args!("ESSAI outils {} : {quoi}", self.outil.nom()));
    }

    /// Mène `demande` par le vrai moteur, jusqu'à sa fin. En erreur si tout n'est pas fait.
    fn faire(&self, demande: Demande) -> Rendu<Bilan> {
        let bilan = self.mener(demande, &Annulation::new(), |_| ())?;
        match bilan.erreurs.first() {
            // Une erreur nomme ses fichiers : ceux de la mesure.
            Some(erreur) => Err(erreur.clone().into()),
            None if bilan.faite.is_none() => Err("rien n'a été fait".into()),
            None => Ok(bilan),
        }
    }

    /// De même, arrêtée ou ratée comprise ; `suivre` reçoit la part faite, de 0 à 1.
    fn mener(
        &self,
        demande: Demande,
        annulation: &Annulation,
        mut suivre: impl FnMut(f64),
    ) -> Rendu<Bilan> {
        let (dire, entendre) = mpsc::channel();
        let options = Options {
            sans_fenetre: true,
            racine: Some(self.racine.clone()),
            ..Options::default()
        };
        let rappel = Box::new(move |avancee| drop(dire.send(avancee)));
        let annulation = annulation.clone();
        exterieur::avec(|e| e.operer(demande, options, Accords::default(), annulation, rappel))?;
        loop {
            match entendre.recv()? {
                Avancee::Progression { fait, total } => {
                    suivre(f64::from(fait) / f64::from(total.max(1)))
                }
                Avancee::Fin(bilan) => return Ok(*bilan),
            }
        }
    }
}

impl Drop for Atelier {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.racine) {
            journal::avertissement(format_args!(
                "ESSAI outils : le dossier fabriqué n'a pas pu être effacé des fichiers temporaires : {e}"
            ));
        }
    }
}

/// Le temps que prend `travail`, et ce qu'il rend.
fn chronometrer<T>(travail: impl FnOnce() -> T) -> (Duration, T) {
    let debut = Instant::now();
    let rendu = travail();
    (debut.elapsed(), rendu)
}

/// `passe`, faite [`PASSES`] fois avec son rang.
fn passes(passe: impl FnMut(usize) -> Rendu<Duration>) -> Rendu<Passes> {
    let mut durees = (0..PASSES).map(passe).collect::<Rendu<Vec<_>>>()?;
    durees.sort();
    Ok(Passes(durees))
}

/// Des durées, de la plus courte à la plus longue.
struct Passes(Vec<Duration>);

impl Passes {
    fn mediane(&self) -> Duration {
        self.0[self.0.len() / 2]
    }
}

/// « 12,3 ms (11,0 ms à 15,2 ms) ».
impl Display for Passes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [mediane, court, long] =
            [self.mediane(), self.0[0], self.0[self.0.len() - 1]].map(texte_ms);
        write!(f, "{mediane} ({court} à {long})")
    }
}

/// Écrit `nombre` fichiers dans `dossier`, cent par sous-dossier si `ranges` ; `contenu` reçoit le rang de chacun.
fn remplir(
    dossier: &Path,
    nombre: usize,
    ranges: bool,
    contenu: impl Fn(usize) -> Vec<u8>,
) -> io::Result<()> {
    for rang in 0..nombre {
        let ou = match ranges {
            true => dossier.join((rang / 100).to_string()),
            false => dossier.to_path_buf(),
        };
        if ranges && rang % 100 == 0 {
            fs::create_dir(&ou)?;
        }
        fs::write(ou.join(format!("element-{rang:06}.txt")), contenu(rang))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_mediane_ecarte_un_passage_derange() {
        let mut durees = [900, 10, 12].into_iter().map(Duration::from_millis);
        let passes = passes(|_| Ok(durees.next().unwrap())).unwrap();
        assert_eq!(passes.to_string(), "12,0 ms (10,0 ms à 900,0 ms)");
    }

    #[test]
    fn un_outil_se_nomme() {
        for outil in [
            Outil::Lot,
            Outil::Archives,
            Outil::Doublons,
            Outil::Etiquettes,
        ] {
            assert_eq!(Outil::nomme(OsStr::new(outil.nom())), Some(outil));
        }
        assert_eq!(Outil::nomme(OsStr::new("musique")), None);
    }
}
