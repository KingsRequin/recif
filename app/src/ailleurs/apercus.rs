//! Les fichiers d'ailleurs que l'aperçu a fait venir, le temps de les montrer : `<racine>\<Récif>\<numéro>\<nom>`. Ils ne pèsent
//! jamais plus de [`CACHE_MAX`] ensemble, et s'effacent quand Récif se ferme ou reste caché, ou, après une fermeture brutale, quand il
//! se rouvre. Chaque Récif en marche a son dossier, que tient `<Récif>.tenu` : un autre n'y touche pas.
//!
//! Leur dossier n'est pas celui des copies ouvertes ([`super::ouverts`]) : rien d'ici ne touche à celles-là, qui peuvent porter un
//! travail de l'utilisateur.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::apercu::texte::{SONDE, est_un_binaire};
use recif_core::distant::apercu::CACHE_MAX;
use recif_core::distant::{Etat, Genre, LieuDistant, Panne};
use recif_distant::Lointain;
use recif_sys::copie_ouverte::{dossier_prive, est_tenu, marquer, tenir};

use crate::exterieur;
use crate::vie::nom::{dossier_des_apercus, nom_de_l_instance};

/// Une version d'un fichier : changé là-bas, il revient.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Version {
    lieu: LieuDistant,
    taille: u64,
    modifie: Option<i64>,
}

/// Un fichier venu ; tenu, il ne s'efface pas.
#[derive(Debug, PartialEq, Eq)]
pub struct Venu {
    pub chemin: PathBuf,
}

/// Pourquoi un fichier n'est pas venu.
#[derive(Debug)]
pub enum Rate {
    LaBas(Panne),
    Ici(io::Error),
    /// Les autres fenêtres tiennent tout le cache.
    Plein,
    /// D'un type inconnu, et son début n'est pas du texte : la suite n'a pas été lue.
    PasDuTexte,
}

impl Rate {
    pub fn phrase(&self) -> String {
        match self {
            Self::LaBas(panne) => panne.phrase().to_owned(),
            Self::Ici(e) => format!("Aperçu impossible : ce PC n'a pas pu le garder ({e})."),
            Self::PasDuTexte => "Rien à en montrer : ce n'est pas du texte.".to_owned(),
            Self::Plein => "Les autres aperçus ouverts prennent toute la place.".to_owned(),
        }
    }

    /// Faux si le refaire donnerait la même chose.
    pub fn se_retente(&self) -> bool {
        !matches!(self, Self::PasDuTexte)
    }
}

struct Garde {
    /// `None` : en route, ou parti sans que son fichier ait pu s'effacer.
    version: Option<Version>,
    venu: Arc<Venu>,
    poids: u64,
}

/// Le dossier de ce Récif.
struct Chez {
    dossier: PathBuf,
    _tenu: File,
}

#[derive(Default)]
struct Gardes {
    /// Dès le premier fichier.
    chez: Option<Chez>,
    dernier: u64,
    /// Du plus anciennement montré au plus récent.
    tous: Vec<Garde>,
}

/// Ce que l'aperçu a fait venir, pour toutes les fenêtres.
#[derive(Clone)]
pub struct Cache {
    racine: PathBuf,
    max: u64,
    gardes: Arc<Mutex<Gardes>>,
}

/// Un par dossier : ce Récif n'en a qu'un, des essais menés ensemble ont chacun le leur.
static GARDES: Mutex<BTreeMap<PathBuf, Arc<Mutex<Gardes>>>> = Mutex::new(BTreeMap::new());

/// Un lecteur qui s'arrête tient encore son fichier un instant.
const ESSAIS_DE_LACHER: usize = 50;
const ENTRE_DEUX_LACHERS: Duration = Duration::from_millis(100);

impl Cache {
    /// `%LOCALAPPDATA%\Recif\apercus` ; une instance d'essai a le sien. `None` : Windows ne dit pas où.
    pub fn du_fil() -> Option<Self> {
        let local = exterieur::avec(|e| e.variable("LOCALAPPDATA")).filter(|l| !l.is_empty())?;
        let nom = dossier_des_apercus(&nom_de_l_instance());
        let racine = Path::new(&local).join("Recif").join(nom);
        let mut tous = GARDES.lock().unwrap_or_else(PoisonError::into_inner);
        let gardes = Arc::clone(tous.entry(racine.clone()).or_default());
        Some(Self {
            racine,
            max: CACHE_MAX,
            gardes,
        })
    }

    #[cfg(test)]
    pub fn dans(racine: PathBuf, max: u64) -> Self {
        Self {
            racine,
            max,
            gardes: Arc::default(),
        }
    }

    fn gardes(&self) -> MutexGuard<'_, Gardes> {
        self.gardes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Celui de cette version de `lieu`, s'il est déjà venu.
    pub fn deja(&self, lieu: &LieuDistant, etat: &Etat) -> Option<Arc<Venu>> {
        let voulue = version(lieu, etat);
        let venu = {
            let mut gardes = self.gardes();
            let rang = (gardes.tous.iter()).position(|g| g.version.as_ref() == Some(&voulue))?;
            let garde = gardes.tous.remove(rang);
            let venu = Arc::clone(&garde.venu);
            gardes.tous.push(garde);
            venu
        };
        if fs::metadata(&venu.chemin).is_ok_and(|vu| vu.len() == etat.taille) {
            return Some(venu);
        }
        // Un autre programme l'a effacé ou changé.
        let _ = effacer(&venu.chemin);
        (self.gardes().tous).retain(|g| !Arc::ptr_eq(&g.venu, &venu));
        None
    }

    /// Fait venir `lieu`, qu'on a vu dans cet `etat`, sous ce `nom`. Rien n'en reste s'il ne vient pas entier, s'il change en route,
    /// ou si, attendu comme `du_texte`, il n'en est pas.
    pub fn faire_venir(
        &self,
        lointain: &mut dyn Lointain,
        lieu: &LieuDistant,
        etat: &Etat,
        nom: &str,
        du_texte: bool,
        jeton: &Jeton,
    ) -> Result<Arc<Venu>, Rate> {
        if let Some(venu) = self.deja(lieu, etat) {
            return Ok(venu);
        }
        // La liste date peut-être.
        let avant = lointain
            .etat_suivi(&lieu.chemin, jeton)
            .map_err(Rate::LaBas)?;
        if avant.genre != Genre::Fichier {
            return Err(Rate::LaBas(Panne::PasUnFichier));
        }
        if version(lieu, &avant) != version(lieu, etat) {
            return Err(Rate::LaBas(Panne::AChange));
        }
        let venu = self.reserver(nom, etat.taille)?;
        let lu = lire(lointain, lieu, etat, &venu.chemin, du_texte, jeton);
        let mut gardes = self.gardes();
        let rang = (gardes.tous.iter()).position(|g| Arc::ptr_eq(&g.venu, &venu));
        let Some(rang) = rang else {
            // Récif se ferme.
            drop(gardes);
            let _ = effacer(&venu.chemin);
            if let Some(chez) = venu.chemin.parent().and_then(Path::parent) {
                let _ = fs::remove_dir(chez);
                let _ = fs::remove_dir(&self.racine);
            }
            return Err(Rate::LaBas(Panne::Arretee));
        };
        match lu {
            Ok(()) => {
                gardes.tous[rang].version = Some(version(lieu, etat));
                Ok(venu)
            }
            Err(rate) => {
                if effacer(&venu.chemin).is_ok() {
                    gardes.tous.remove(rang);
                }
                Err(rate)
            }
        }
    }

    /// Une place de `poids` octets, pour un fichier qui n'est pas encore là : les plus anciens que personne ne montre la laissent.
    fn reserver(&self, nom: &str, poids: u64) -> Result<Arc<Venu>, Rate> {
        let mut gardes = self.gardes();
        let mut total: u64 = gardes.tous.iter().map(|g| g.poids).sum();
        let mut rang = 0;
        while total.saturating_add(poids) > self.max {
            let garde = gardes.tous.get(rang).ok_or(Rate::Plein)?;
            // Un lecteur tient peut-être encore son fichier : il pèse alors toujours.
            if Arc::strong_count(&garde.venu) == 1 && effacer(&garde.venu.chemin).is_ok() {
                total -= gardes.tous.remove(rang).poids;
            } else {
                rang += 1;
            }
        }
        let chez = match &gardes.chez {
            Some(chez) => chez.dossier.clone(),
            None => {
                let chez = self.s_installer().map_err(Rate::Ici)?;
                gardes.chez.insert(chez).dossier.clone()
            }
        };
        gardes.dernier += 1;
        let dossier = chez.join(gardes.dernier.to_string());
        fs::create_dir(&dossier).map_err(Rate::Ici)?;
        let venu = Arc::new(Venu {
            chemin: dossier.join(nom),
        });
        gardes.tous.push(Garde {
            version: None,
            venu: Arc::clone(&venu),
            poids,
        });
        Ok(venu)
    }

    /// Un dossier qu'aucun autre Récif n'a, ni n'a laissé.
    fn s_installer(&self) -> io::Result<Chez> {
        dossier_prive(&self.racine)?;
        let mut numero = 0_u64;
        loop {
            numero += 1;
            let _tenu = match tenir(&self.tenu(numero)) {
                Err(e) if est_tenu(&e) => continue,
                tenu => tenu?,
            };
            let dossier = self.racine.join(numero.to_string());
            match fs::create_dir(&dossier) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                cree => return cree.map(|()| Chez { dossier, _tenu }),
            }
        }
    }

    fn tenu(&self, numero: u64) -> PathBuf {
        self.racine.join(format!("{numero}.tenu"))
    }

    /// Récif se ferme : efface ce qu'il a fait venir. Un fichier encore tenu reste, jusqu'au prochain lancement.
    pub fn vider(&self) {
        let mut gardes = self.gardes();
        for garde in gardes.tous.drain(..) {
            let _ = effacer(&garde.venu.chemin);
        }
        self.quitter(&mut gardes);
    }

    /// Efface ce que plus aucune fenêtre ne montre, en attendant un peu ce qu'un lecteur lâche encore. Ce qui vient entre-temps, pour une
    /// fenêtre revenue, reste.
    pub fn lacher(&self) {
        self.lacher_en_attendant(|| thread::sleep(ENTRE_DEUX_LACHERS));
    }

    fn lacher_en_attendant(&self, dormir: impl Fn()) {
        let mut restent: Vec<_> = (self.gardes().tous.iter())
            .map(|garde| garde.venu.chemin.clone())
            .collect();
        for _ in 0..ESSAIS_DE_LACHER {
            self.effacer_les_laches(&mut restent);
            if restent.is_empty() {
                return;
            }
            dormir();
        }
    }

    /// Ceux de `chemins` seulement ; n'y laisse que ceux qui servent encore.
    fn effacer_les_laches(&self, chemins: &mut Vec<PathBuf>) {
        let mut gardes = self.gardes();
        gardes.tous.retain(|garde| {
            let Venu { chemin } = &*garde.venu;
            !chemins.contains(chemin)
                || Arc::strong_count(&garde.venu) > 1
                || effacer(chemin).is_err()
        });
        chemins.retain(|chemin| gardes.tous.iter().any(|g| g.venu.chemin == *chemin));
        if gardes.tous.is_empty() {
            self.quitter(&mut gardes);
        }
    }

    pub fn est_vide(&self) -> bool {
        self.gardes().tous.is_empty()
    }

    fn quitter(&self, gardes: &mut Gardes) {
        if let Some(chez) = gardes.chez.take() {
            let _ = fs::remove_dir(&chez.dossier);
        }
        let _ = fs::remove_dir(&self.racine);
    }

    /// Efface ce qu'un lancement d'avant a laissé. Seulement ce qui porte un numéro, et qu'aucun Récif ne tient : le reste n'est pas
    /// à nous.
    pub fn faire_le_menage(&self) {
        let Ok(elements) = fs::read_dir(&self.racine) else {
            return;
        };
        for element in elements.flatten() {
            let (nom, dossier) = (element.file_name(), element.path());
            // Un lien se présente comme tel, et ne se suit pas.
            if element.file_type().is_ok_and(|genre| genre.is_dir())
                && let Some(numero) = nom.to_str().and_then(|nom| nom.parse().ok())
                && let Ok(_tenu) = tenir(&self.tenu(numero))
            {
                let _ = fs::remove_dir_all(dossier);
            }
        }
        let _ = fs::remove_dir(&self.racine);
    }
}

fn version(lieu: &LieuDistant, etat: &Etat) -> Version {
    Version {
        lieu: lieu.clone(),
        taille: etat.taille,
        modifie: etat.modifie,
    }
}

/// Efface le fichier, puis son dossier. Déjà partis, c'est fait.
fn effacer(fichier: &Path) -> io::Result<()> {
    let parti = |fait: io::Result<()>| match fait {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        fait => fait,
    };
    parti(fs::remove_file(fichier))?;
    parti(fichier.parent().map_or(Ok(()), fs::remove_dir))
}

/// Lit `lieu` dans `fichier`, que rien ne porte encore, et le marque comme venu d'ailleurs. Attendu comme `du_texte`, il s'arrête dès que
/// son début n'en est pas.
fn lire(
    lointain: &mut dyn Lointain,
    lieu: &LieuDistant,
    etat: &Etat,
    fichier: &Path,
    du_texte: bool,
    jeton: &Jeton,
) -> Result<(), Rate> {
    let mut sortie = File::create_new(fichier).map_err(Rate::Ici)?;
    let mut sonde = Vec::new();
    let mut arret = Ok(());
    // Un octet de trop suffit à voir qu'il a grandi ; un hôte peut en donner sans fin.
    let au_plus = Some(etat.taille.saturating_add(1));
    let lus = lointain.lire(&lieu.chemin, au_plus, jeton, &mut |bloc| {
        if du_texte && sonde.len() < SONDE {
            sonde.extend_from_slice(&bloc[..bloc.len().min(SONDE - sonde.len())]);
        }
        arret = match est_un_binaire(&sonde) {
            true => Err(Rate::PasDuTexte),
            false => sortie.write_all(bloc).map_err(Rate::Ici),
        };
        match arret {
            Ok(()) => ControlFlow::Continue(()),
            Err(_) => ControlFlow::Break(()),
        }
    });
    arret?;
    let lus = lus.map_err(Rate::LaBas)?;
    drop(sortie);
    let apres = lointain
        .etat_suivi(&lieu.chemin, jeton)
        .map_err(Rate::LaBas)?;
    if lus != etat.taille || version(lieu, &apres) != version(lieu, etat) {
        return Err(Rate::LaBas(Panne::AChange));
    }
    marquer(fichier).map_err(Rate::Ici)
}

#[cfg(test)]
mod tests;
