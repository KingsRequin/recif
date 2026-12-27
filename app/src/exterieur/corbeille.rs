//! La corbeille, telle que l'appli l'atteint. Le garde-fou de `recif_sys` ne vaut que pour les essais, et
//! le rendu hors écran tourne dans l'exe ordinaire : c'est ici, et ici seulement, que la vraie corbeille
//! s'ouvre (un essai le vérifie). Le fictif a la sienne, dans un dossier qu'on lui donne.
//!
//! Chaque appel touche le disque ou le shell, et peut attendre : toujours d'un ouvrier.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use recif_core::corbeille::{DOSSIER, Fiche, Jete, fiche_de};
use recif_sys::corbeille::{self, Accueil, Bilan, Orphelins, PasDAccueil, Racine};
use recif_sys::surveillance::{Changement, Surveillant};

use super::Exterieur;
use super::muet::FeuVert;

/// La corbeille du fil, à emporter sur un ouvrier.
#[derive(Debug, Clone)]
pub enum Corbeille {
    DeWindows,
    Fausse(Arc<FausseCorbeille>),
}

impl Exterieur {
    pub fn corbeille(&self) -> Corbeille {
        match self {
            Exterieur::Reel => Corbeille::DeWindows,
            Exterieur::Fictif(fictif) => Corbeille::Fausse(Arc::clone(&fictif.fausse_corbeille)),
        }
    }
}

impl Corbeille {
    /// Voir [`corbeille::possibles`].
    pub fn possibles(&self) -> io::Result<Vec<Racine>> {
        match self {
            Self::DeWindows => corbeille::possibles(),
            Self::Fausse(fausse) => {
                let etat = fausse.etat();
                if etat.sans_racines {
                    return Err(io::Error::other("utilisateur inconnu (essai)"));
                }
                Ok(etat.racines.clone())
            }
        }
    }

    /// Voir [`corbeille::accueil`]. Dans le fictif, seul un disque posé a une corbeille.
    pub fn accueil(&self, dossier: &Path) -> Result<Accueil, PasDAccueil> {
        match self {
            Self::DeWindows => corbeille::accueil(dossier),
            Self::Fausse(fausse) => fausse.accueil(dossier),
        }
    }

    /// Voir [`corbeille::presence`]. Un disque muet du fictif attend qu'il réponde.
    pub fn presence(&self, racine: &Racine) -> io::Result<bool> {
        match self {
            Self::DeWindows => corbeille::presence(racine),
            Self::Fausse(fausse) => {
                fausse.attendre(racine);
                if fausse.etat().debranches.contains(&racine.volume) {
                    return Err(io::ErrorKind::NotFound.into());
                }
                Ok(racine.dossier.is_dir())
            }
        }
    }

    /// La prochaine réponse de `recues`, ou rien si les disques `attendus` n'ont pas répondu avant `limite`. Le
    /// fictif sait lesquels se taisent : rien n'y dépend du temps.
    pub fn attendre_une_reponse<T>(
        &self,
        recues: &Receiver<T>,
        attendus: &[Racine],
        limite: Instant,
    ) -> Option<T> {
        match self {
            Self::DeWindows => {
                let reste = limite.saturating_duration_since(Instant::now());
                recues.recv_timeout(reste).ok()
            }
            Self::Fausse(fausse) => {
                let muets = |etat: &Etat| {
                    let mut attendus = attendus.iter();
                    attendus.all(|racine| etat.muettes.contains_key(&racine.volume))
                };
                if muets(&fausse.etat()) {
                    return None;
                }
                recues.recv().ok()
            }
        }
    }

    /// Voir [`corbeille::surveiller`].
    pub fn surveiller(
        &self,
        racine: &Racine,
        rappel: Box<dyn Fn(Vec<Changement>) + Send>,
    ) -> io::Result<Surveillant> {
        corbeille::surveiller(racine, rappel)
    }

    /// Voir [`corbeille::surveiller_la_naissance`]. Celles du fictif ont un dossier à elles.
    pub fn surveiller_la_naissance(
        &self,
        racine: &Racine,
        rappel: Box<dyn Fn(Vec<Changement>) + Send>,
    ) -> io::Result<Surveillant> {
        let mut racine = racine.clone();
        if let Self::Fausse(_) = self
            && let Some(ou) = racine.dossier.ancestors().nth(2)
        {
            racine.volume = ou.to_path_buf();
        }
        corbeille::surveiller_la_naissance(&racine, rappel)
    }

    /// Voir [`corbeille::lire`]. Un disque muet du fictif attend qu'il réponde.
    pub fn lire(
        &self,
        racine: &Racine,
        lot: impl FnMut(Vec<Jete>) -> bool,
    ) -> io::Result<Orphelins> {
        if let Self::Fausse(fausse) = self {
            fausse.attendre(racine);
        }
        corbeille::lire(racine, lot)
    }

    /// Voir [`corbeille::bilan`].
    pub fn bilan(&self, volume: &Path) -> io::Result<Bilan> {
        match self {
            Self::DeWindows => corbeille::bilan(volume),
            Self::Fausse(fausse) => fausse.bilan(volume),
        }
    }

    /// Voir [`corbeille::vider`].
    pub fn vider(&self, volume: &Path) -> io::Result<()> {
        match self {
            Self::DeWindows => corbeille::vider(volume),
            Self::Fausse(fausse) => fausse.vider(volume),
        }
    }
}

/// Une corbeille inventée : de vrais fichiers, dans le dossier temporaire d'un essai ou d'un rendu.
#[derive(Debug, Default)]
pub struct FausseCorbeille(Mutex<Etat>);

#[derive(Debug, Default)]
struct Etat {
    racines: Vec<Racine>,
    /// Combien d'éléments y ont été jetés : le nom du suivant.
    jetes: usize,
    muettes: HashMap<PathBuf, Arc<FeuVert>>,
    debranches: Vec<PathBuf>,
    sans_racines: bool,
    vidages: Vec<PathBuf>,
    /// Les volumes que Windows ne vide qu'à moitié, puis refuse.
    refus: Vec<PathBuf>,
    /// Ce qui se jette sur un disque dès qu'un premier est vidé.
    arrivee: Option<(Racine, Fiche)>,
    /// Ce que garde au plus la corbeille d'un volume, quand elle est réglée ; rien : elle est coupée.
    reglages: HashMap<PathBuf, Option<u64>>,
}

/// L'utilisateur inventé : aucun compte de Windows n'a ce numéro.
const SID: &str = "S-1-5-21-0-0-0-1";

impl FausseCorbeille {
    fn etat(&self) -> MutexGuard<'_, Etat> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Le volume `volume` a une corbeille, rangée dans `ou`.
    pub fn poser_un_disque(&self, volume: &Path, ou: &Path) -> io::Result<Racine> {
        let racine = self.poser_un_disque_sans_corbeille(volume, ou)?;
        fs::create_dir(&racine.dossier)?;
        Ok(racine)
    }

    /// De même, d'un volume où l'utilisateur n'a encore rien jeté.
    pub fn poser_un_disque_sans_corbeille(&self, volume: &Path, ou: &Path) -> io::Result<Racine> {
        fs::create_dir_all(ou.join(DOSSIER))?;
        let racine = Racine {
            volume: volume.to_path_buf(),
            dossier: ou.join(DOSSIER).join(SID),
        };
        self.etat().racines.push(racine.clone());
        Ok(racine)
    }

    /// Jette dans `racine` un élément que `creer` fabrique à l'endroit qu'on lui dit ; rend son contenu.
    pub fn jeter(
        &self,
        racine: &Racine,
        fiche: &Fiche,
        creer: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<PathBuf> {
        let numero = {
            let mut etat = self.etat();
            etat.jetes += 1;
            etat.jetes
        };
        let mut nom = std::ffi::OsString::from(format!("$R{numero:06}"));
        if let Some(extension) = fiche.origine.extension() {
            nom.push(".");
            nom.push(extension);
        }
        let contenu = racine.dossier.join(nom);
        creer(&contenu)?;
        let sa_fiche = fiche_de(&contenu).ok_or_else(|| io::Error::other("pas un contenu"))?;
        fs::write(sa_fiche, fiche.octets())?;
        Ok(contenu)
    }

    /// Le disque de `volume` ne répond plus ; un essai le fait répondre par `repondre`.
    pub fn se_taire(&self, volume: &Path) {
        (self.etat().muettes).insert(volume.to_path_buf(), Arc::default());
    }

    pub fn se_tait(&self, volume: &Path) -> bool {
        self.etat().muettes.contains_key(volume)
    }

    fn attendre(&self, racine: &Racine) {
        let feu = self.etat().muettes.get(&racine.volume).cloned();
        if let Some(feu) = feu {
            feu.attendre();
        }
    }

    fn accueil(&self, dossier: &Path) -> Result<Accueil, PasDAccueil> {
        let racines = self.etat().racines.clone();
        let mut racines = racines.into_iter();
        let racine = racines.find(|racine| dossier.starts_with(&racine.volume));
        let racine = racine.ok_or(PasDAccueil::SansCorbeille)?;
        self.attendre(&racine);
        match self.etat().reglages.get(&racine.volume) {
            Some(None) => Err(PasDAccueil::Coupee),
            Some(&Some(place)) => Ok(place),
            None => Ok(u64::MAX),
        }
        .map(|place| Accueil {
            volume: racine.volume,
            place,
        })
    }

    /// La corbeille de `volume` ; comme le réel, un volume sans lettre est une erreur, et rien ne se fait.
    fn visee(&self, volume: &Path) -> io::Result<Racine> {
        let racines = self.etat().racines.clone();
        let mut racines = racines.into_iter().filter(Racine::se_vide);
        let visee = racines.find(|racine| racine.volume == volume);
        visee.ok_or_else(|| io::ErrorKind::InvalidInput.into())
    }

    fn bilan(&self, volume: &Path) -> io::Result<Bilan> {
        let racine = self.visee(volume)?;
        self.attendre(&racine);
        let mut bilan = Bilan::default();
        corbeille::lire(&racine, |lot| {
            bilan.nombre += lot.len() as u64;
            bilan.taille += lot.iter().map(|jete| jete.taille).sum::<u64>();
            true
        })?;
        Ok(bilan)
    }

    fn vider(&self, volume: &Path) -> io::Result<()> {
        let racine = self.visee(volume)?;
        self.etat().vidages.push(volume.to_path_buf());
        let mut jetes = Vec::new();
        corbeille::lire(&racine, |lot| {
            jetes.extend(lot);
            true
        })?;
        let refuse = self.etat().refus.contains(&racine.volume);
        let effaces = if refuse { 1 } else { jetes.len() };
        for jete in jetes.iter().take(effaces) {
            match jete.est_dossier {
                true => fs::remove_dir_all(&jete.contenu)?,
                false => fs::remove_file(&jete.contenu)?,
            }
            fs::remove_file(fiche_de(&jete.contenu).ok_or(io::ErrorKind::InvalidData)?)?;
        }
        if refuse {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let arrivee = self.etat().arrivee.take();
        if let Some((racine, fiche)) = arrivee {
            self.jeter(&racine, &fiche, |ou| fs::write(ou, "arrivé"))?;
        }
        Ok(())
    }
}

/// Ce qu'un essai en règle et en lit.
#[cfg(test)]
impl FausseCorbeille {
    pub fn repondre(&self, volume: &Path) {
        if let Some(feu) = self.etat().muettes.remove(volume) {
            feu.donner();
        }
    }

    /// Ce volume ne se lit plus, sans que Windows l'ait encore dit parti.
    pub fn debrancher(&self, volume: &Path) {
        self.etat().debranches.push(volume.to_path_buf());
    }

    /// La corbeille de ce volume garde au plus `place` octets ; rien : l'utilisateur l'a coupée.
    pub fn regler(&self, volume: &Path, place: Option<u64>) {
        (self.etat().reglages).insert(volume.to_path_buf(), place);
    }

    /// Ce volume est parti.
    pub fn retirer_le_disque(&self, volume: &Path) {
        self.etat().racines.retain(|racine| racine.volume != volume);
    }

    /// Windows ne dit pas où est la corbeille.
    pub fn cacher_les_racines(&self, cachees: bool) {
        self.etat().sans_racines = cachees;
    }

    /// Windows n'efface qu'un élément de ce volume, puis refuse.
    pub fn refuser_de_se_vider(&self, volume: &Path) {
        self.etat().refus.push(volume.to_path_buf());
    }

    /// Dès qu'un disque est vidé, cet élément arrive dans `racine`.
    pub fn recevoir_pendant_le_vidage(&self, racine: &Racine, fiche: Fiche) {
        self.etat().arrivee = Some((racine.clone(), fiche));
    }

    /// Le volume de chaque vidage demandé, dans l'ordre.
    pub fn vidages(&self) -> Vec<PathBuf> {
        self.etat().vidages.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exterieur;

    #[test]
    fn aucun_essai_ne_voit_la_vraie_corbeille() {
        // Sans rien de posé, le fil a la fausse, vide.
        let corbeille = exterieur::avec(Exterieur::corbeille);
        assert!(matches!(corbeille, Corbeille::Fausse(_)));
        assert_eq!(corbeille.possibles().unwrap(), []);
        // Elle ne prend jamais la place de la vraie : son utilisateur n'existe pas.
        let tmp = tempfile::tempdir().unwrap();
        let Corbeille::Fausse(fausse) = &corbeille else {
            unreachable!()
        };
        let racine = (fausse.poser_un_disque(Path::new(r"C:\"), tmp.path())).unwrap();
        assert!(racine.dossier.starts_with(tmp.path()));
        // Et rien d'autre dans l'appli ne s'adresse à celle de Windows.
        let mut fautifs = Vec::new();
        let mut a_lire = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(dossier) = a_lire.pop() {
            for element in fs::read_dir(dossier).unwrap() {
                let chemin = element.unwrap().path();
                if chemin.is_dir() {
                    a_lire.push(chemin);
                } else if !chemin.ends_with(r"exterieur\corbeille.rs") {
                    let texte = fs::read_to_string(&chemin).unwrap_or_default();
                    let interdits = [
                        "accueil(",
                        "possibles(",
                        "presence(",
                        "surveiller",
                        "lire(",
                        "bilan(",
                        "vider(",
                    ];
                    let appelle = |quoi| texte.contains(&format!("corbeille::{quoi}"));
                    if interdits.into_iter().any(appelle)
                        || texte.contains("recif_sys::corbeille::*")
                        || texte.contains("recif_sys::corbeille::{self")
                        || texte.contains("recif_sys::corbeille;")
                    {
                        fautifs.push(chemin);
                    }
                }
            }
        }
        assert_eq!(fautifs, Vec::<PathBuf>::new());
    }

    #[test]
    fn la_fausse_corbeille_se_lit_se_compte_et_se_vide() {
        let (tmp, autre) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let fausse = Arc::<FausseCorbeille>::default();
        let (c, d) = (PathBuf::from(r"C:\"), PathBuf::from(r"D:\"));
        let racine = fausse.poser_un_disque(&c, tmp.path()).unwrap();
        let seconde = fausse.poser_un_disque(&d, autre.path()).unwrap();
        for racine in [&racine, &racine, &seconde] {
            let fiche = Fiche {
                origine: r"C:\x\a.txt".into(),
                taille: 3,
                supprime_ms: 1_000,
            };
            (fausse.jeter(racine, &fiche, |ou| fs::write(ou, "abc"))).unwrap();
        }
        let corbeille = Corbeille::Fausse(Arc::clone(&fausse));
        let bilan = |nombre| Bilan {
            nombre,
            taille: 3 * nombre,
        };
        assert_eq!(corbeille.bilan(&c).unwrap(), bilan(2));
        corbeille.vider(&c).unwrap();
        assert_eq!(corbeille.bilan(&c).unwrap(), bilan(0));
        assert_eq!(corbeille.bilan(&d).unwrap(), bilan(1));
        assert!(corbeille.vider(Path::new("")).is_err());
        assert_eq!(fausse.vidages(), [c]);
    }
}
