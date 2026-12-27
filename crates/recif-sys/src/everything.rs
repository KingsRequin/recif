//! Parler à Everything 1.4 par ses messages (R1000) : lui demander ce que contient son index, rien
//! d'autre. Récif ne change jamais ses réglages et ne l'arrête jamais ; il ne le lance qu'à la demande
//! (`crate::ouvrir`).
//!
//! La requête part par `WM_COPYDATA` à sa fenêtre ; la réponse revient de même à la nôtre, parfois
//! pendant l'envoi. Tout attend : sur un ouvrier, jamais sur le fil de l'interface.

#[cfg(any(test, feature = "garde-essais"))]
pub mod fausse;
mod lecture;
mod message;

use std::cell::Cell;
use std::io;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, GetLastError, HWND, LPARAM, SetLastError, WIN32_ERROR, WPARAM,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsWindow, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA,
};
use windows::core::HSTRING;

pub use lecture::{Reponse, Trouve};
use message::{Boite, DISQUE_INDEXE, INDEX_CHARGE, REQUETE, WM_IPC, composer_requete, copie};

/// Pourquoi une recherche n'a pas de réponse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Erreur {
    /// Everything ne tourne pas, ou s'est arrêté en route.
    Absent,
    /// Il lit encore son index.
    EnChargement,
    /// Il n'a pas voulu de la requête, ou Windows de l'envoi (Everything lancé en administrateur).
    Refuse,
    /// Il n'a pas répondu à temps.
    Muet,
    /// Sa réponse ne se lit pas.
    Abime,
    /// L'appelant n'en veut plus.
    Annule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtatEverything {
    /// Il ne tourne pas, ou Windows interdit de lui parler.
    Absent,
    /// Il tourne sans pouvoir répondre : il lit son index, ou ne réagit pas.
    Charge,
    Pret,
}

/// L'ordre des résultats (`EVERYTHING_IPC_SORT_*`) : ceux qu'Everything tient prêts. Par type ou par
/// extension, il met plus d'une seconde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum TriIpc {
    Nom = 1,
    NomDecroissant = 2,
    Chemin = 3,
    CheminDecroissant = 4,
    Taille = 5,
    TailleDecroissante = 6,
    Date = 13,
    DateDecroissante = 14,
}

/// Le temps laissé à Everything.
#[derive(Clone, Copy)]
struct Delais {
    /// Pour une question d'un seul nombre.
    question: Duration,
    /// Pour prendre une requête.
    envoi: Duration,
    /// Puis pour y répondre.
    reponse: Duration,
}

const DELAIS: Delais = Delais {
    question: Duration::from_secs(2),
    envoi: Duration::from_secs(2),
    reponse: Duration::from_secs(5),
};
/// Le pas auquel l'attente d'une réponse demande si elle sert encore.
const PAS: Duration = Duration::from_millis(20);

/// De quoi parler à Everything.
///
/// Everything **envoie** sa réponse, et attend qu'on la prenne. La fenêtre qui la reçoit a donc son
/// propre fil, qui la sert tant que vit le client (R1027) : après n'importe quelle issue d'une recherche,
/// abandon compris, l'appelant n'a rien à faire et peut s'endormir. La fenêtre reste la même d'une
/// recherche à l'autre : c'est ainsi qu'une requête nouvelle arrête l'ancienne chez Everything.
pub struct Client {
    classe: HSTRING,
    boite: Boite,
    delais: Delais,
    /// Pas de recherches à la fois depuis deux fils : la seconde prendrait la place de la première.
    pas_sync: PhantomData<Cell<()>>,
}

impl Client {
    pub fn new() -> io::Result<Self> {
        Self::pour_la_classe(message::CLASSE)
    }

    /// Un client de la fenêtre de classe `classe` : celle d'un essai.
    pub fn pour_la_classe(classe: &str) -> io::Result<Self> {
        Ok(Self {
            classe: classe.into(),
            boite: Boite::new()?,
            delais: DELAIS,
            pas_sync: PhantomData,
        })
    }

    /// Vrai si sa fenêtre existe, même s'il ne répond pas encore.
    pub fn tourne(&self) -> bool {
        self.everything().is_ok()
    }

    pub fn etat(&self) -> EtatEverything {
        match self.demander(INDEX_CHARGE, 0) {
            Ok(1..) => EtatEverything::Pret,
            Ok(0) | Err(Erreur::Muet) => EtatEverything::Charge,
            Err(_) => EtatEverything::Absent,
        }
    }

    /// Vrai si l'index d'Everything contient le disque NTFS `lettre` ; une erreur s'il ne peut pas le dire.
    pub fn indexe(&self, lettre: char) -> Result<bool, Erreur> {
        self.index_charge()?;
        let lettre = lettre.to_ascii_uppercase();
        if !lettre.is_ascii_uppercase() {
            return Ok(false);
        }
        let rang = lettre as isize - 'A' as isize;
        Ok(self.demander(DISQUE_INDEXE, rang)? != 0)
    }

    fn index_charge(&self) -> Result<(), Erreur> {
        match self.demander(INDEX_CHARGE, 0)? {
            0 => Err(Erreur::EnChargement),
            _ => Ok(()),
        }
    }

    /// Les éléments que `requete` (syntaxe d'Everything) trouve, au plus `limite`, dans l'ordre `tri`.
    /// Attend la réponse, et demande souvent à `continuer` si elle sert encore ; sinon, l'attente
    /// s'arrête, et la requête suivante arrête l'ancienne chez Everything. Une recherche à la fois.
    pub fn chercher(
        &self,
        requete: &str,
        tri: TriIpc,
        limite: u32,
        continuer: &dyn Fn() -> bool,
    ) -> Result<Reponse, Erreur> {
        // Everything s'arrêterait au zéro : le début seul trouverait trop.
        if requete.contains('\0') {
            return Err(Erreur::Refuse);
        }
        if !continuer() {
            return Err(Erreur::Annule);
        }
        self.index_charge()?;
        let everything = self.everything()?;
        // Commun à tous les clients : Windows peut rendre à l'un la poignée de fenêtre d'un autre.
        static NUMERO: AtomicU32 = AtomicU32::new(1);
        let numero = NUMERO.fetch_add(1, Ordering::Relaxed);
        let fenetre = self.boite.fenetre();
        let octets = composer_requete(fenetre, numero, requete, tri, limite);
        let copie = copie(REQUETE, &octets);
        let attente = self.boite.attendre(numero);
        let lparam = LPARAM(&raw const copie as isize);
        let wparam = WPARAM(fenetre.0 as usize);
        let acceptee = envoyer(everything, WM_COPYDATA, wparam, lparam, self.delais.envoi);
        let depart = Instant::now();
        let mut pas = Duration::ZERO;
        loop {
            // D'abord la réponse : elle a pu arriver pendant l'envoi, même mal fini.
            if let Some(octets) = attente.prendre(pas) {
                return lecture::lire(&octets);
            }
            if acceptee? == 0 {
                return Err(Erreur::Refuse);
            }
            if !continuer() {
                return Err(Erreur::Annule);
            }
            if !existe(everything) {
                // Il a pu répondre, puis s'arrêter, depuis le dernier regard.
                let octets = attente.prendre(Duration::ZERO).ok_or(Erreur::Absent)?;
                return lecture::lire(&octets);
            }
            let reste = self.delais.reponse.saturating_sub(depart.elapsed());
            if reste.is_zero() {
                return Err(Erreur::Muet);
            }
            pas = reste.min(PAS);
        }
    }

    /// La fenêtre d'Everything, cherchée à chaque fois : il a pu être relancé.
    fn everything(&self) -> Result<HWND, Erreur> {
        // SAFETY: chaîne vivante pendant l'appel.
        unsafe { FindWindowW(&self.classe, None) }.map_err(|_| Erreur::Absent)
    }

    fn demander(&self, quoi: usize, parametre: isize) -> Result<usize, Erreur> {
        let everything = self.everything()?;
        let (quoi, parametre) = (WPARAM(quoi), LPARAM(parametre));
        envoyer(everything, WM_IPC, quoi, parametre, self.delais.question)
    }
}

/// Envoie un message, et rend sa réponse, attendue `delai` au plus.
fn envoyer(
    everything: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    delai: Duration,
) -> Result<usize, Erreur> {
    let mut reponse = 0;
    // SAFETY: ce que `lparam` désigne vit chez l'appelant pendant tout l'appel ; `reponse` est locale.
    let (fait, erreur) = unsafe {
        SetLastError(WIN32_ERROR(0));
        let fait = SendMessageTimeoutW(
            everything,
            message,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG,
            delai.as_millis() as u32,
            Some(&mut reponse),
        );
        (fait.0 != 0, GetLastError())
    };
    match erreur {
        _ if fait => Ok(reponse),
        _ if !existe(everything) => Err(Erreur::Absent),
        ERROR_ACCESS_DENIED => Err(Erreur::Refuse),
        _ => Err(Erreur::Muet),
    }
}

fn existe(fenetre: HWND) -> bool {
    // SAFETY: simple lecture, d'une poignée que Windows vérifie.
    unsafe { IsWindow(Some(fenetre)) }.as_bool()
}

#[cfg(test)]
mod tests;
