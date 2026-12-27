//! Les documents Office, montrés par les gestionnaires d'aperçu de Windows (R279) : ceux d'Office sont
//! Word, Excel et PowerPoint eux-mêmes, lancés en fond.
//!
//! Tout se passe sur un fil à appartement unique, « recif-office » ([`HoteOffice`]) : l'interface poste
//! ses ordres et n'attend rien. Un second fil le débloque quand un gestionnaire ne répond plus
//! (`office/garde.rs`). Les programmes nés de l'aperçu sont suivis dans `office/serveurs.rs`, ce
//! qui leur est permis dans `office/gestes.rs`, la fenêtre vide que Word laisserait dans
//! `office/filet.rs`, et l'hôte de Windows qui sert les messages d'Outlook dans `office/hotes.rs` ; le
//! document montré est dans `office/montage.rs`, sa molette dans `office/molette.rs`, et ce qu'un lecteur
//! sait d'un document sans Office dans `office/marques.rs` et `office/formats.rs`.

mod autres;
mod fenetres;
mod fil;
mod filet;
mod formats;
mod garde;
mod gestes;
mod hotes;
mod marques;
mod molette;
mod montage;
mod processus;
mod registre;
mod serveurs;
mod touches;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::UI::WindowsAndMessaging::{
    MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PEEK_MESSAGE_REMOVE_TYPE, PM_NOREMOVE,
    PeekMessageW, QS_SENDMESSAGE,
};
use windows::core::GUID;

use fil::Boite;

pub use formats::{Contenu, contenu_de};
pub use gestes::un_fichier_s_ouvre;
pub use marques::{est_protege, vient_d_internet};
pub use registre::gestionnaire_de;
pub use touches::{Tapee, poser_celles_de_l_apercu};

/// Une place en pixels physiques : x, y, largeur, hauteur.
pub type RectPx = (i32, i32, i32, i32);

/// Les couleurs de Récif (`0xRRVVBB`), pour le gestionnaire qui sait les prendre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Teintes {
    pub fond: u32,
    pub texte: u32,
}

/// Un défilement au point (x, y) de la fenêtre enfant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Defilement {
    /// En 120èmes de cran, positif vers le haut, ou vers la gauche.
    pub delta: i32,
    pub en_largeur: bool,
    pub point: (i32, i32),
}

/// Ce que l'hôte annonce. Chaque [`HoteOffice::montrer`] a une réponse et une seule, dans l'ordre :
/// `Montre`, `Aucun` ou `Echec`, même s'il a été remplacé avant d'avoir commencé (`Echec`).
#[derive(Debug, Clone, PartialEq)]
pub enum EvenementOffice {
    /// Le document est dans la fenêtre enfant.
    Montre,
    /// Aucun gestionnaire pour cette extension.
    Aucun,
    /// Le gestionnaire l'a refusé, ou n'a pas répondu ; un document demandé pendant qu'un autre bloque le
    /// fil pour de bon l'apprend aussitôt.
    Echec,
    /// Le programme qui servait un document montré a été arrêté (`office/garde.rs`), peut-être pour un
    /// autre : rien ne reste de lui, il est à redemander.
    Perdu,
    /// Une touche fixe de Récif, tapée dans le document : son code virtuel.
    Touche(u16),
    /// Une des touches de l'aperçu, tapée dans le document ([`poser_celles_de_l_apercu`]).
    BasculerApercu,
    /// Un ordre de retirer est suivi, un `Retire` pour chacun : le document a lâché son fichier.
    Retire,
    /// Plus rien d'Office ne tient la fenêtre enfant : elle peut se détruire (R295).
    Libere,
}

/// Un ordre au fil « recif-office ».
#[derive(Debug)]
enum Ordre {
    Montrer {
        chemin: PathBuf,
        hwnd: isize,
        rect: RectPx,
        teintes: Teintes,
    },
    Deplacer(RectPx),
    Teindre(Teintes),
    Defiler(Defilement),
    Retirer,
    Liberer,
    Finir,
}

type Dire = Arc<dyn Fn(EvenementOffice) + Send + Sync>;
/// Le gestionnaire d'une extension, et celui des essais.
type Trouver = fn(&str) -> Option<GUID>;

/// L'hôte des documents Office d'une fenêtre de Récif. Lâché, il lâche son document et ses fils
/// finissent.
pub struct HoteOffice {
    boite: Arc<Boite>,
    fini: Mutex<Receiver<()>>,
}

impl HoteOffice {
    /// Démarre le fil, qui annonce ce qui lui arrive par `evenements`.
    pub fn demarrer(
        evenements: Box<dyn Fn(EvenementOffice) + Send + Sync>,
    ) -> io::Result<HoteOffice> {
        Self::avec(evenements, gestionnaire_de)
    }

    fn avec(
        evenements: Box<dyn Fn(EvenementOffice) + Send + Sync>,
        trouver: Trouver,
    ) -> io::Result<HoteOffice> {
        let boite = Arc::new(Boite::nouvelle(Arc::from(evenements))?);
        let (fin, fini) = mpsc::channel();
        fil::lancer(Arc::clone(&boite), trouver, fin)?;
        Ok(HoteOffice {
            boite,
            fini: Mutex::new(fini),
        })
    }

    /// Montre `chemin` dans la fenêtre `hwnd`, à la place `rect` de celle-ci ; ce qui y était s'en va.
    pub fn montrer(&self, chemin: &Path, hwnd: isize, rect: RectPx, teintes: Teintes) {
        self.boite.poster(Ordre::Montrer {
            chemin: chemin.to_path_buf(),
            hwnd,
            rect,
            teintes,
        });
    }

    pub fn deplacer(&self, rect: RectPx) {
        self.boite.poster(Ordre::Deplacer(rect));
    }

    /// Le document montré prend ces teintes, sans se recharger.
    pub fn teindre(&self, teintes: Teintes) {
        self.boite.poster(Ordre::Teindre(teintes));
    }

    pub fn defiler(&self, defilement: Defilement) {
        self.boite.poster(Ordre::Defiler(defilement));
    }

    /// Retire le document et lâche son fichier.
    pub fn retirer(&self) {
        self.boite.poster(Ordre::Retirer);
    }

    /// Retire le document, lâche les programmes d'Office nés de l'aperçu, puis dit `Libere`.
    pub fn liberer(&self) {
        self.boite.poster(Ordre::Liberer);
    }

    /// Arrête l'hôte et attend que le fil ait tout lâché, au plus `delai` : pour l'arrêt de Récif,
    /// quand plus rien ne se voit. Vrai s'il a fini. Le fil appelant porte les fenêtres enfants : un
    /// document qui s'en va leur parle, et attendrait leur réponse.
    pub fn finir(self, delai: Duration) -> bool {
        self.boite.poster(Ordre::Finir);
        let fini = self.fini.lock().unwrap_or_else(PoisonError::into_inner);
        // Le fil lâche sa moitié en finissant, même par une panique.
        attendre_la_fin(&fini, delai)
    }
}

/// Attend que l'autre bout de `fini` soit lâché, `delai` au plus, en répondant à ce que les autres fils
/// envoient aux fenêtres de celui-ci ; vrai s'il l'est.
fn attendre_la_fin(fini: &Receiver<()>, delai: Duration) -> bool {
    /// Un message envoyé réveille aussitôt ; la fin se voit au tour suivant.
    const TOUR_MS: u32 = 5;
    let envoyes = PEEK_MESSAGE_REMOVE_TYPE(QS_SENDMESSAGE.0 << 16);
    let debut = Instant::now();
    let mut message = MSG::default();
    while matches!(fini.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        if debut.elapsed() >= delai {
            return false;
        }
        // SAFETY: message local ; seuls les messages envoyés sont servis, aucun n'est retiré.
        unsafe {
            MsgWaitForMultipleObjectsEx(None, TOUR_MS, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE);
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE | envoyes);
        }
    }
    true
}

impl Drop for HoteOffice {
    fn drop(&mut self) {
        self.boite.poster(Ordre::Finir);
    }
}

#[cfg(test)]
mod tests;
