//! L'essai d'un gros lot, `recif.exe --essai-lot <dossier> [--place x,y,largeur,hauteur] [--masquee]` : dans
//! une fenêtre à deux panneaux, tout choisir, remonter puis revenir par l'historique, déplacer 10 000
//! fichiers en face par le vrai moteur de Windows, puis annuler. Il se conduit seul, sans souris, clavier
//! ni focus, et écrit au journal chaque arrêt du fil de l'interface de plus de 50 ms ([`arrets`]).
//!
//! Il ne touche qu'au dossier qu'il fabrique dans celui qu'on lui donne ([`Terrain`]), et l'efface à la fin.
//! `--masquee` cache la fenêtre à l'écran (DWM), où elle se dessine quand même, et n'interroge pas Everything.
//! `RECIF_MESURE_NOMBRE` change le nombre de fichiers.

use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_sys::chrome::BarreDeTitre;
use slint::{Timer, TimerMode};

use super::arrets::{self, Veille};
use super::{CALME, echouer, finir, texte_ms};
use crate::actions::chantier::avec_chantier;
use crate::journal;
use crate::liaison::{self, Geste};

/// La cadence à laquelle la fin d'une étape se regarde.
const REGARD: Duration = Duration::from_millis(20);
/// Laissé à ce qui suit une opération : relectures, tailles, dernière image.
const APRES_OPERATION: Duration = Duration::from_secs(4);
/// Au-delà, l'essai sort quoi qu'il arrive.
pub const GARDE_FOU: Duration = Duration::from_secs(900);

/// Le dossier fabriqué par l'essai : ses fichiers dans `a`, rien dans `b`. Effacé quand il est lâché.
pub struct Terrain {
    racine: PathBuf,
    pub a: PathBuf,
    pub b: PathBuf,
    pub nombre: usize,
}

impl Terrain {
    /// Le fabrique dans `dossier`, qui existe déjà. Un dossier du même nom n'est ni repris ni touché.
    pub fn fabriquer(dossier: &Path, nombre: usize) -> io::Result<Self> {
        let racine = dossier.join(format!("recif-essai-lot-{}", std::process::id()));
        std::fs::create_dir(&racine)?;
        let terrain = Self {
            a: racine.join("a"),
            b: racine.join("b"),
            racine,
            nombre,
        };
        std::fs::create_dir(&terrain.a)?;
        std::fs::create_dir(&terrain.b)?;
        for i in 0..nombre {
            std::fs::write(terrain.a.join(format!("element-{i:05}.txt")), "")?;
        }
        Ok(terrain)
    }

    /// Vrai si tous les fichiers sont revenus d'où ils étaient partis.
    pub fn est_intact(&self) -> io::Result<bool> {
        let compter = |dossier| std::fs::read_dir(dossier).map(Iterator::count);
        Ok((compter(&self.a)?, compter(&self.b)?) == (self.nombre, 0))
    }
}

impl Drop for Terrain {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.racine) {
            journal::avertissement(format_args!(
                "ESSAI lot : {} n'a pas pu être effacé : {e}",
                self.racine.display()
            ));
        }
    }
}

/// Le nombre de fichiers du lot.
pub fn nombre_voulu() -> usize {
    let demande = std::env::var("RECIF_MESURE_NOMBRE").ok();
    demande.and_then(|n| n.parse().ok()).unwrap_or(10_000)
}

/// Où sont les fichiers à la fin d'une étape.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ou {
    Premier,
    Second,
    /// Le premier panneau montre le dossier du dessus.
    Ailleurs,
}

/// Une étape : son nom, son geste, le temps sans rien d'attendu qui y met fin, et où sont alors les fichiers.
type Etape = (&'static str, Option<Geste>, Duration, Ou);

const ETAPES: [Etape; 6] = [
    ("l'ouverture", None, CALME, Ou::Premier),
    ("tout choisir", Some(Geste::ToutChoisir), CALME, Ou::Premier),
    ("remonter", Some(Geste::Remonter), CALME, Ou::Ailleurs),
    ("revenir", Some(Geste::Revenir), CALME, Ou::Premier),
    (
        "le déplacement",
        Some(Geste::DeplacerEnFace),
        APRES_OPERATION,
        Ou::Second,
    ),
    (
        "l'annulation",
        Some(Geste::Annuler),
        APRES_OPERATION,
        Ou::Premier,
    ),
];

/// Ce qui manque à la fin d'une étape sur `nombre` fichiers : son geste a pu être refusé.
fn manque((nom, _, _, ou): Etape, places: [usize; 2], nombre: usize) -> Option<String> {
    let voulues = match ou {
        Ou::Premier => [nombre, 0],
        Ou::Second => [0, nombre],
        Ou::Ailleurs => return None,
    };
    (places != voulues).then(|| {
        format!(
            "après {nom}, {} et {} éléments dans les panneaux au lieu de {} et {}",
            places[0], places[1], voulues[0], voulues[1]
        )
    })
}

/// Mène l'essai sur la fenêtre `numero`, dont le premier panneau montre les `nombre` fichiers de `a` et le
/// second `b`.
pub fn lancer(numero: u64, barre: &BarreDeTitre, nombre: usize) {
    barre.chronometrer_les_peintures(Box::new(|debut, fin| {
        arrets::noter("le dessin", debut, fin);
    }));
    mener(numero, nombre, 0);
}

fn mener(numero: u64, nombre: usize, rang: usize) {
    let Some(&etape @ (nom, geste, calme, _)) = ETAPES.get(rang) else {
        finir();
        return;
    };
    let veille = Veille::commencer(nom);
    let debut = Instant::now();
    if let Some(geste) = geste {
        arrets::pendant(|| "le geste", || liaison::faire_le_geste(numero, geste));
    }
    let regard = Rc::new(Timer::default());
    let arret = Rc::clone(&regard);
    let mut veille = Some(veille);
    let mut depuis = Instant::now();
    regard.start(TimerMode::Repeated, REGARD, move || {
        let au_travail = avec_chantier(|c| c.occupe()).unwrap_or(true);
        if au_travail || !liaison::au_repos(numero) {
            depuis = Instant::now();
        }
        if depuis.elapsed() < calme {
            return;
        }
        arret.stop();
        let pire = veille.take().map_or(Duration::ZERO, Veille::finir);
        let Some(places) = liaison::places_par_panneau(numero) else {
            echouer("la fenêtre a disparu pendant l'essai du lot");
            return;
        };
        journal::info(format_args!(
            "ESSAI lot, {nom} : {} s, arrêt le plus long {}, {} et {} éléments dans les panneaux",
            journal::decimale((depuis - debut).as_secs_f64(), 2),
            texte_ms(pire),
            places[0],
            places[1]
        ));
        if let Some(manque) = manque(etape, places, nombre) {
            echouer(manque);
            return;
        }
        Timer::single_shot(Duration::ZERO, move || mener(numero, nombre, rang + 1));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_terrain_est_a_part_et_s_efface_sans_toucher_au_reste() {
        let dossier = tempfile::tempdir().unwrap();
        let precieux = dossier.path().join("a.txt");
        std::fs::write(&precieux, "à garder").unwrap();
        let terrain = Terrain::fabriquer(dossier.path(), 3).unwrap();
        assert!(terrain.est_intact().unwrap());
        // Celui d'un autre essai n'est ni repris, ni effacé par l'échec.
        assert!(Terrain::fabriquer(dossier.path(), 1).is_err());
        assert!(terrain.est_intact().unwrap());
        std::fs::rename(
            terrain.a.join("element-00001.txt"),
            terrain.b.join("element-00001.txt"),
        )
        .unwrap();
        assert!(!terrain.est_intact().unwrap());
        drop(terrain);
        let restes: Vec<_> = std::fs::read_dir(dossier.path())
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        assert_eq!(restes, [precieux]);
    }

    #[test]
    fn une_etape_sans_effet_arrete_l_essai() {
        let etape = |nom| *ETAPES.iter().find(|(n, ..)| *n == nom).unwrap();
        let deplacement = etape("le déplacement");
        assert_eq!(manque(deplacement, [0, 10], 10), None);
        // F8 refusée : rien n'a bougé, et l'annulation n'aurait rien à défaire.
        assert_eq!(
            manque(deplacement, [10, 0], 10).unwrap(),
            "après le déplacement, 10 et 0 éléments dans les panneaux au lieu de 0 et 10"
        );
        assert_eq!(manque(etape("l'annulation"), [10, 0], 10), None);
        assert!(manque(etape("l'annulation"), [0, 10], 10).is_some());
        assert_eq!(manque(etape("remonter"), [2, 0], 10), None);
    }

    #[test]
    fn le_dossier_donne_doit_exister() {
        let dossier = tempfile::tempdir().unwrap();
        let absent = dossier.path().join("absent");
        assert!(Terrain::fabriquer(&absent, 1).is_err());
        assert!(!absent.exists());
    }
}
