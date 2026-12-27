//! Compresser et extraire, hors du fil de l'interface (R1700) : Windows ne le fait pas pour Récif. Une archive s'écrit dans un
//! dossier provisoire, à côté de son arrivée, puis prend sa place d'un coup (R1706) ; un RAR se lit dans un processus enfant
//! (R1705).

mod entete;
pub(super) mod suivi;
mod travail;

use std::cell::RefCell;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use recif_apercu::archives::Secret;
use recif_apercu::archives::enfant::{self, ARGUMENT};
use recif_apercu::processus::{Controle, Lancer, Processus};
use recif_core::extraction::Bornes;
use recif_sys::enfant::{Enfant, Lance, lancer_borne};
use recif_sys::operations::{
    Annulation, Avancee, Demande, GARDE_DES_ESSAIS, Options, Provisoires, hors_de_la_racine,
    place_libre,
};

use crate::apercu::processus::tubes;
use crate::incidents::signaler;
use crate::{journal, ouvriers};
use suivi::{DELAIS, Moyens};
use travail::Travail;

/// Ce que l'enfant peut prendre en plus du plus gros dictionnaire admis : UnRAR, ses tampons et l'exe.
const MARGE: usize = 512 << 20;
/// Laissé à un enfant tombé pour finir : ses tubes se ferment avant lui.
const FIN: Duration = Duration::from_secs(1);

/// Ce que l'utilisateur a déjà répondu pour une archive. En mémoire seulement ; `Debug` ne montre pas le mot de passe.
#[derive(Clone, Debug, Default)]
pub struct Accords {
    pub secret: Secret,
    /// Combien de mots de passe ont été donnés.
    pub essais: u8,
    /// Extraire un contenu démesuré pour la taille de l'archive (R1707).
    pub sans_taux: bool,
    /// Télécharger ce qui est dans le nuage pour le compresser.
    pub nuage: bool,
}

thread_local! {
    /// Sans fichier tant que l'instance n'a pas chargé le sien.
    static PROVISOIRES: RefCell<Arc<Provisoires>> = RefCell::default();
}

/// Ceux de ce Récif, où une copie venue d'un hôte distant note aussi les siens (R2213).
pub(super) fn provisoires() -> Arc<Provisoires> {
    PROVISOIRES.with_borrow(Arc::clone)
}

/// Lit les provisoires qu'un Récif tué a laissés, avant la boucle de Slint. Seule l'`instance` ouvre ce fichier.
pub fn charger(fichier: Option<PathBuf>, instance: bool) {
    let Some(fichier) = fichier.filter(|_| instance) else {
        return;
    };
    match Provisoires::lire(fichier) {
        Ok(lus) => PROVISOIRES.set(Arc::new(lus)),
        Err(e) => journal::avertissement(format_args!(
            "Les archives et les copies coupées ne se lisent pas : {e} ; rien ne s'en écrit pour cette session"
        )),
    }
}

/// Efface ce qu'un Récif tué a laissé, sans attendre ni réveiller aucun disque.
pub fn faire_le_menage() {
    let provisoires = provisoires();
    if !provisoires.a_ranger() {
        return;
    }
    let travail = move || {
        let fait = provisoires.faire_le_menage();
        journal::info(format_args!(
            "Archives et copies coupées : {} dossier(s) provisoire(s) effacé(s), {} gardé(s) pour plus tard, {} laissé(s), sans preuve \
             qu'ils sont à Récif",
            fait.effaces, fait.gardes, fait.etrangers
        ));
    };
    if let Err(e) = ouvriers::lancer("recif-menage-archives", travail) {
        signaler(format_args!(
            "Impossible d'effacer les archives et les copies coupées, leur ouvrier n'a pas pu naître : {e}"
        ));
    }
}

/// Mène `demande`, une compression ou une extraction, comme `operations::lancer` : `rappel` reçoit l'avancée puis la fin, une
/// fois, même si un lecteur panique. `lecteur` fait naître l'enfant qui lit un RAR.
pub(super) fn operer(
    demande: Demande,
    options: Options,
    accords: Accords,
    annulation: Annulation,
    lecteur: Lancer,
    rappel: Box<dyn Fn(Avancee) + Send>,
) -> io::Result<()> {
    assert!(
        !GARDE_DES_ESSAIS || options.racine.is_some(),
        "archive d'essai sans racine"
    );
    if let Some(racine) = &options.racine
        && let Some(dehors) = hors_de_la_racine(&demande, racine)
    {
        panic!("{} est hors de la racine d'essai", dehors.display());
    }
    let provisoires = provisoires();
    ouvriers::lancer("recif-archive", move || {
        if let Some(retenue) = &options.retenue {
            retenue.attendre();
        }
        let travail = Travail {
            accords: &accords,
            lecteur: &lecteur,
            moyens: Moyens {
                annulation: &annulation,
                provisoires: &provisoires,
                place: &place_libre,
                rappel: &*rappel,
                delais: DELAIS,
            },
        };
        let bilan = travail.mener(&demande);
        rappel(Avancee::Fin(Box::new(bilan)));
    })
}

/// Vrai si `demande` se mène ici.
pub(super) fn mene(demande: &Demande) -> bool {
    matches!(
        demande,
        Demande::Compresser { .. } | Demande::Extraire { .. }
    )
}

struct Rar(Enfant);

impl Controle for Rar {
    fn numero(&self) -> u32 {
        self.0.numero()
    }

    fn tuer(&self) {
        self.0.tuer();
    }

    fn fini(&self) -> bool {
        self.0.fini()
    }

    fn code_de_fin(&self) -> Option<u32> {
        self.0.code_de_fin(FIN)
    }

    fn memoire(&self) -> Option<u64> {
        self.0.memoire()
    }
}

/// Lance l'exe que rend `exe`, un `recif.exe`, pour lire un RAR. Un dictionnaire plus gros que celui qu'une extraction admet ne
/// reçoit pas sa mémoire : l'archive a pu en cacher un.
pub fn lecteur(exe: impl Fn() -> io::Result<PathBuf> + Send + Sync + 'static) -> Lancer {
    Box::new(move || {
        let admise = Bornes::pour(u64::MAX).memoire_kio as usize;
        let memoire = (admise << 10) + MARGE;
        let Lance {
            enfant,
            entree,
            sortie,
        } = lancer_borne(&exe()?, &[ARGUMENT.into()], Some(memoire))?;
        Ok(Processus {
            entree: Box::new(entree),
            sortie: Box::new(sortie),
            controle: Arc::new(Rar(enfant)),
        })
    })
}

/// Fait le travail d'un enfant qu'annonce le premier des `arguments`, comme `apercu::processus::servir` ; `None` s'il
/// n'en annonce aucun.
pub fn servir(mut arguments: impl Iterator<Item = OsString>) -> Option<io::Result<()>> {
    (arguments.next()? == ARGUMENT)
        .then(|| tubes().and_then(|(entree, sortie)| enfant::servir(entree, sortie)))
}

#[cfg(test)]
pub(crate) mod tests;
