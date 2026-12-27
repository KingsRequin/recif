//! La corbeille de l'utilisateur, disque par disque : où elle est, ce qu'elle contient, combien elle
//! pèse, la vider et la surveiller.
//!
//! Elle se lit par ses fiches `$I…` (R1404) ; leurs octets se lisent dans [`recif_core::corbeille`]. Tout
//! ici touche le disque ou le shell, et peut attendre un disque endormi : à appeler d'un ouvrier. Pour ne
//! rien manquer, [`surveiller`] d'abord, [`lire`] ensuite.
//!
//! Un essai n'approche jamais la vraie corbeille : il fabrique ses racines dans un dossier temporaire, et
//! ce qui atteindrait la vraie panique sous `garde-essais`.

mod accueil;
mod lecture;
mod shell;
#[cfg(test)]
mod tests;
mod volumes;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::UI::Shell::{
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW, SHQUERYRBINFO,
    SHQueryRecycleBinW,
};

use recif_core::chemin::lettre_du_chemin;
use recif_core::corbeille::{DOSSIER, fiche_de};
use recif_core::disque::GenreDisque;

use crate::com::ComSta;
use crate::disques::genre_du_lecteur;
use crate::erreurs::{dit_introuvable, dit_sans_support, erreur_io};
use crate::jeton;
use crate::operations::effacer_la_fiche;
use crate::operations::trace::disparu;
use crate::surveillance::{Changement, Surveillant, surveiller_la_corbeille};
pub use accueil::{Accueil, PasDAccueil, accueil};
pub use lecture::{Orphelins, lire};
use volumes::RacineDeDisque;
pub(crate) use volumes::sans_corbeille;

/// Le début du message du garde-fou de la corbeille.
#[cfg(any(test, feature = "garde-essais"))]
const GARDE_FOU_DE_LA_CORBEILLE: &str = "garde-fou de la corbeille";

/// Le garde-fou de la corbeille : un essai n'atteint jamais celle de l'utilisateur, ni pour la vider ni
/// pour la lire. Appelé juste avant ce qui y toucherait, comme `ouvrir::garde_des_lancements`.
#[cfg(any(test, feature = "garde-essais"))]
#[track_caller]
fn garde_de_la_corbeille(quoi: &str) {
    panic!("{GARDE_FOU_DE_LA_CORBEILLE} : un essai allait {quoi}");
}

/// La corbeille de l'utilisateur sur un volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Racine {
    /// La racine du volume : `C:\`, ou le dossier où il est monté s'il n'a pas de lettre.
    pub volume: PathBuf,
    /// `<volume>\$Recycle.Bin\<SID>`.
    pub dossier: PathBuf,
}

impl Racine {
    /// Elle peut se compter et se vider d'un coup : son volume a une lettre (R1421).
    pub fn se_vide(&self) -> bool {
        RacineDeDisque::de(&self.volume).is_ok()
    }
}

/// Où l'utilisateur peut avoir une corbeille, une par volume, les lettres d'abord : aucun disque n'est
/// touché, et [`presence`] dit si elle y est. Un partage n'y est pas ; les corbeilles des autres comptes non
/// plus. Une erreur si Windows ne dit pas qui est l'utilisateur : ce n'est pas une corbeille vide.
pub fn possibles() -> io::Result<Vec<Racine>> {
    #[cfg(any(test, feature = "garde-essais"))]
    garde_de_la_corbeille("chercher la vraie corbeille");
    relever()
}

fn relever() -> io::Result<Vec<Racine>> {
    let sid =
        jeton::sid_de_l_utilisateur().ok_or_else(|| io::Error::other("utilisateur inconnu"))?;
    let racines = volumes::presents().into_iter().map(|volume| Racine {
        dossier: volume.join(DOSSIER).join(sid),
        volume,
    });
    Ok(racines.collect())
}

/// Vrai si la corbeille `racine` existe. Une erreur si son volume ne se lit pas : débranché, verrouillé. Un
/// lecteur de cartes vide n'en a pas.
pub fn presence(racine: &Racine) -> io::Result<bool> {
    let vide = |e: &io::Error| {
        dit_sans_support(e)
            && lettre_du_chemin(&racine.volume).and_then(genre_du_lecteur)
                == Some(GenreDisque::Amovible)
    };
    match fs::metadata(&racine.dossier) {
        Ok(lu) => Ok(lu.is_dir()),
        // Un disque débranché dit son dossier absent : sa racine, elle, ne se lit plus.
        Err(e) if dit_introuvable(&e) => fs::metadata(&racine.volume).map(|_| false),
        Err(e) if vide(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Efface la fiche de `contenu` (`$R…`) si un autre programme l'a emporté : il la laisse derrière lui. Vrai s'il
/// n'y a plus rien à faire ; un contenu encore là, ou qu'on ne sait pas parti, garde la sienne.
pub fn effacer_la_fiche_du_parti(contenu: &Path) -> bool {
    fiche_de(contenu).is_none_or(|fiche| disparu(contenu) && effacer_la_fiche(&fiche).is_ok())
}

/// Ce que contient la corbeille, d'après Windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bilan {
    pub nombre: u64,
    /// En octets.
    pub taille: u64,
}

/// Le nombre et la taille de ce que contient la corbeille de `volume`. Windows peut y passer dix secondes la
/// première fois. Un volume sans lettre est une erreur, comme pour [`vider`].
pub fn bilan(volume: &Path) -> io::Result<Bilan> {
    let disque = RacineDeDisque::de(volume)?;
    #[cfg(any(test, feature = "garde-essais"))]
    garde_de_la_corbeille("compter la vraie corbeille");
    compter(&disque)
}

fn compter(disque: &RacineDeDisque) -> io::Result<Bilan> {
    let _com = ComSta::initialiser();
    let mut lu = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: la racine est terminée par 0 ; `lu` porte sa taille et vit pendant l'appel.
    unsafe { SHQueryRecycleBinW(disque.pour_windows(), &mut lu) }.map_err(erreur_io)?;
    Ok(Bilan {
        nombre: lu.i64NumItems.max(0) as u64,
        taille: lu.i64Size.max(0) as u64,
    })
}

/// Vide pour de bon la corbeille de `volume`, sans rien demander ni montrer : la question est à l'appelant.
/// Tout ce qu'elle contient part, y compris ce que Récif ne montre pas ; une erreur peut n'en laisser qu'une
/// partie. Rien ne se vide si `volume` n'est pas une lettre (`C:\`).
pub fn vider(volume: &Path) -> io::Result<()> {
    vider_avec(&RacineDeDisque::de(volume)?, vider_un, compter)
}

fn vider_avec(
    disque: &RacineDeDisque,
    vider: impl FnOnce(&RacineDeDisque) -> io::Result<()>,
    compter: impl FnOnce(&RacineDeDisque) -> io::Result<Bilan>,
) -> io::Result<()> {
    match vider(disque) {
        // Windows dit une erreur (`E_UNEXPECTED`) quand il n'y a rien à vider.
        Err(_) if compter(disque).is_ok_and(|bilan| bilan.nombre == 0) => Ok(()),
        essai => essai,
    }
}

fn vider_un(disque: &RacineDeDisque) -> io::Result<()> {
    #[cfg(any(test, feature = "garde-essais"))]
    garde_de_la_corbeille("vider la vraie corbeille");
    let _com = ComSta::initialiser();
    let muet = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
    // SAFETY: la racine, une lettre de disque, est terminée par 0 et vit pendant l'appel ; pas de fenêtre.
    unsafe { SHEmptyRecycleBinW(None, disque.pour_windows(), muet) }.map_err(erreur_io)
}

/// Surveille la corbeille `racine` tant que le [`Surveillant`] vit. Une salve (1 500 suppressions font
/// 3 000 événements) arrive regroupée ; ses noms sont ceux des `$R…` et des `$I…`.
pub fn surveiller(
    racine: &Racine,
    rappel: Box<dyn Fn(Vec<Changement>) + Send>,
) -> io::Result<Surveillant> {
    surveiller_la_corbeille(&racine.dossier, rappel)
}

/// Surveille le dossier où naîtra la corbeille `racine`, qui n'existe pas encore. Une erreur si le volume n'a
/// de corbeille pour personne : sa naissance ne se verra pas.
pub fn surveiller_la_naissance(
    racine: &Racine,
    rappel: Box<dyn Fn(Vec<Changement>) + Send>,
) -> io::Result<Surveillant> {
    surveiller_la_corbeille(&racine.volume.join(DOSSIER), rappel)
}
