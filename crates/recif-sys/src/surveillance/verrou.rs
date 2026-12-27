//! Le verrou que la surveillance tient sur son dossier, pour ne pas retenir ses parents (R242).
//!
//! NTFS refuse de renommer ou de déplacer un dossier tant qu'une poignée est ouverte sous lui
//! (MS-FSA 2.1.4.2), sauf si elle tient un verrou de Windows qui garde sa poignée en cache (un
//! « oplock » lecture et poignée, RH) : il rompt alors ce verrou, attend que la poignée se
//! ferme, et renomme. La surveillance ouvre donc son dossier en demandant ce verrou dans le
//! même geste ([`ouvrir_verrouille`]). Quand le verrou rompt parce que le dossier ou un de ses
//! parents est renommé, déplacé ou supprimé, le fil ouvre une [`Ancre`] (le dossier par son
//! numéro, qui ne retient pas ses parents), ferme sa poignée, puis la rouvre où l'ancre dit que
//! le dossier se trouve.
//!
//! Deux autres ruptures ne font pas lâcher le dossier : un changement de son contenu (acquittée
//! en redemandant le verrou, que Windows rend aussitôt) et une ouverture sans partage
//! (acquittée sans verrou, pour qu'elle échoue comme avant, puis le verrou est redemandé :
//! aussitôt la première fois, un peu plus tard ensuite, R245).

use std::ffi::c_void;
use std::io;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_IO_INCOMPLETE, ERROR_IO_PENDING,
    ERROR_NOT_SUPPORTED, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CREATEFILE2_EXTENDED_PARAMETERS, CreateFile2, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{ResetEvent, WaitForSingleObject};
use windows::core::PCWSTR;

use super::identite::{en_suppression, identite, ouvrir_par_numero};
use super::{Poignee, nouvel_evenement};
use crate::erreurs::erreur_io;

/// `FSCTL_REQUEST_OPLOCK` (`winioctl.h`), défini ici pour ne pas compiler tout
/// `Win32_System_Ioctl` pour une constante : le code de contrôle qui demande le verrou.
pub(super) const FSCTL_REQUEST_OPLOCK: u32 = 0x0009_0240;
/// Après la deuxième rupture de suite par une ouverture sans partage, le délai avant de
/// redemander le verrou : l'ouverture échoue 211 µs après l'acquit (M7), et un verrou redemandé
/// avant la fait rompre encore (tâche 14b, tour 1 : de 142 à 980 ruptures pour 20 ouvertures).
/// Une milliseconde, la plus courte attente de Windows (jusqu'à 15,6 ms en pratique).
const APRES_UNE_OUVERTURE: Duration = Duration::from_millis(1);
/// `OPLOCK_LEVEL_CACHE_READ | OPLOCK_LEVEL_CACHE_HANDLE` : le verrou RH, le seul qu'un dossier
/// puisse tenir avec R.
const LECTURE_ET_POIGNEE: u32 = 0x1 | 0x2;
/// `REQUEST_OPLOCK_INPUT_FLAG_REQUEST`.
const DEMANDE: u32 = 0x1;
/// `REQUEST_OPLOCK_INPUT_FLAG_ACK`.
const ACQUIT: u32 = 0x2;
/// `REQUEST_OPLOCK_OUTPUT_FLAG_ACK_REQUIRED` : la rupture attend notre acquit (ou la fermeture).
const ACQUIT_ATTENDU: u32 = 0x1;
/// `REQUEST_OPLOCK_OUTPUT_FLAG_MODES_PROVIDED` : une ouverture attend, avec un partage que notre
/// poignée contrarie.
const OUVERTURE_EN_ATTENTE: u32 = 0x2;
/// `FILE_FLAG_OPEN_REQUIRING_OPLOCK` (`fileapi.h`) : l'ouverture et la demande du verrou ne font
/// qu'un geste, sans laisser voir entre les deux une poignée sans verrou.
const OUVERTURE_VERROUILLEE: u32 = 0x0004_0000;

/// `REQUEST_OPLOCK_INPUT_BUFFER`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Entree {
    version: u16,
    longueur: u16,
    niveau: u32,
    drapeaux: u32,
}

/// `REQUEST_OPLOCK_OUTPUT_BUFFER`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Sortie {
    version: u16,
    longueur: u16,
    niveau_d_origine: u32,
    nouveau_niveau: u32,
    drapeaux: u32,
    acces: u32,
    partage: u16,
}

/// Ce que Windows lit et écrit pendant une demande.
#[derive(Default)]
struct Echange {
    recouvrement: OVERLAPPED,
    entree: Entree,
    sortie: Sortie,
}

/// Ouvre le dossier (`chemin`, terminé par 0) pour la surveillance en demandant son verrou dans
/// le même geste, par le code de contrôle `demande` ([`FSCTL_REQUEST_OPLOCK`] ; un essai en
/// passe un que Windows ne connaît pas). Rend le refus de Windows s'il ne peut pas l'ouvrir
/// ainsi ou ne donne pas le verrou (un partage réseau, peut-être FAT ou exFAT, ou une
/// opération en cours) ; la poignée est alors fermée. À appeler sur le fil qui tiendra la
/// poignée : Windows annule la demande quand le fil qui l'a faite se termine.
pub(super) fn ouvrir_verrouille(chemin: &[u16], demande: u32) -> io::Result<(Poignee, Verrou)> {
    let parametres = CREATEFILE2_EXTENDED_PARAMETERS {
        dwSize: size_of::<CREATEFILE2_EXTENDED_PARAMETERS>() as u32,
        dwFileFlags: FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OVERLAPPED.0 | OUVERTURE_VERROUILLEE,
        ..Default::default()
    };
    // SAFETY: `chemin` est terminé par 0 et vit pendant l'appel, comme les paramètres. Le
    // partage complet laisse supprimer et renommer le dossier.
    let poignee = unsafe {
        CreateFile2(
            PCWSTR(chemin.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            OPEN_EXISTING,
            Some(&parametres),
        )
    };
    let poignee = Poignee(poignee.map_err(erreur_io)?);
    // Aussitôt, sans rien faire d'autre sur le dossier : c'est ce que Windows demande après une
    // ouverture verrouillée. Refusé, la poignée se ferme en sortant.
    let verrou = Verrou::demander(poignee.0, demande)?;
    Ok((poignee, verrou))
}

/// Vrai si le refus du verrou dit que le volume ne le prend pas en charge : Windows ne connaît
/// pas la demande (`ERROR_INVALID_FUNCTION`, `ERROR_NOT_SUPPORTED`) ou ne la comprend pas sur
/// ce dossier (`ERROR_INVALID_PARAMETER`). Tout autre refus (`ERROR_OPLOCK_NOT_GRANTED`, une
/// opération en cours sur le dossier…) peut ne valoir que cette fois (R246).
pub(super) fn non_pris_en_charge(refus: &io::Error) -> bool {
    [
        ERROR_INVALID_FUNCTION,
        ERROR_NOT_SUPPORTED,
        ERROR_INVALID_PARAMETER,
    ]
    .iter()
    .any(|code| refus.raw_os_error() == Some(code.0 as i32))
}

/// La demande du verrou en cours sur la poignée du dossier. La `Lecture` qui tient la poignée
/// lâche le verrou avant de la fermer : `Drop` annule la demande et attend que Windows ait fini
/// d'écrire dans l'échange.
pub(super) struct Verrou {
    /// La poignée du dossier, que la `Lecture` ferme après avoir lâché le verrou.
    poignee: HANDLE,
    /// Le code de contrôle des demandes et des acquits ([`FSCTL_REQUEST_OPLOCK`]).
    demande: u32,
    evenement: Poignee,
    /// Sur le tas, tenu par un pointeur brut (`Box::leak`, rendu à `Box` dans `Drop`) : Windows
    /// y écrit pendant la demande sans qu'aucune référence Rust ne la vise.
    echange: NonNull<Echange>,
    /// Une demande ou un acquit en cours : Windows peut écrire dans l'échange.
    en_cours: bool,
    /// L'acquit sans verrou d'une ouverture sans partage, encore en cours, et ce qui suivra sa
    /// fin.
    apres_l_acquit: Option<Suite>,
    /// Les ruptures par une ouverture sans partage depuis la dernière d'une autre sorte.
    ouvertures_de_suite: u32,
    /// Quand redemander le verrou lâché pour une ouverture sans partage ; aucune demande n'est
    /// en cours d'ici là.
    redemande_prevue: Option<Instant>,
}

/// Ce qui suit l'acquit sans verrou d'une ouverture sans partage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Suite {
    /// Redemander le verrou aussitôt.
    Redemander,
    /// Le redemander après [`APRES_UNE_OUVERTURE`].
    Differer,
}

/// Ce que demande la fin d'une demande du verrou ([`Verrou::entretenir`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fin {
    /// Rien : la demande n'a pas fini, ou sa rupture ne demande pas de lâcher le dossier (son
    /// contenu a changé) et le verrou est repris.
    Rien,
    /// Une ouverture sans partage attendait : rupture acquittée sans verrou, le dossier reste
    /// ouvert, et le verrou est redemandé aussitôt ou un peu plus tard, comme dit la suite
    /// ([`redemande_prevue`](Verrou::redemande_prevue)).
    OuvertureEnAttente(Suite),
    /// Il faut lâcher le dossier : lui ou un de ses parents est renommé, déplacé ou supprimé,
    /// et l'opération attend que la poignée se ferme ; ou Windows ne rend plus le verrou (la
    /// poignée se rouvrira en le redemandant).
    ALacher,
}

/// Ce qu'a donné l'envoi d'une demande ou d'un acquit que Windows n'a pas refusé.
#[derive(Debug, PartialEq, Eq)]
enum Envoi {
    /// En cours : sa fin signalera l'événement.
    EnCours,
    /// Fini aussitôt.
    Fini,
}

impl Verrou {
    /// Demande le verrou sur `poignee` (ouverte en mode recouvert) par le code de contrôle
    /// `demande` ; rend le refus de Windows sinon. Un verrou accordé reste en attente jusqu'à sa
    /// rupture : une demande finie aussitôt n'a rien accordé. La poignée doit rester ouverte tant
    /// que le verrou vit, comme pour [`ouvrir_verrouille`].
    pub(super) fn demander(poignee: HANDLE, demande: u32) -> io::Result<Verrou> {
        let mut verrou = Verrou {
            poignee,
            demande,
            evenement: nouvel_evenement(true)?,
            echange: NonNull::from(Box::leak(Box::default())),
            en_cours: false,
            apres_l_acquit: None,
            ouvertures_de_suite: 0,
            redemande_prevue: None,
        };
        match verrou.envoyer(DEMANDE, LECTURE_ET_POIGNEE) {
            Ok(Envoi::EnCours) => Ok(verrou),
            Ok(Envoi::Fini) => Err(io::Error::other(
                "Windows a rendu la demande du verrou aussitôt, sans l'accorder",
            )),
            Err(e) => Err(erreur_io(e)),
        }
    }

    /// L'événement que signalera la fin de la demande ou de l'acquit en cours ; aucun quand
    /// rien n'est en cours (l'événement resterait signalé).
    pub(super) fn evenement(&self) -> Option<HANDLE> {
        self.en_cours.then_some(self.evenement.0)
    }

    /// Vrai si la demande en cours a fini : sa fin est à lire ([`entretenir`](Self::entretenir)).
    pub(super) fn rompu(&self) -> bool {
        // SAFETY: événement valide ; attente nulle.
        self.en_cours && unsafe { WaitForSingleObject(self.evenement.0, 0) } == WAIT_OBJECT_0
    }

    /// Vrai si une demande du verrou est en cours : le dossier le tient (ou sa rupture attend
    /// d'être lue), et pas seulement l'acquit d'une ouverture sans partage.
    #[cfg(test)]
    pub(super) fn tenu(&self) -> bool {
        self.en_cours && self.apres_l_acquit.is_none()
    }

    /// Quand redemander le verrou lâché pour une ouverture sans partage.
    pub(super) fn redemande_prevue(&self) -> Option<Instant> {
        self.redemande_prevue
    }

    /// Redemande le verrou si sa redemande prévue est échue.
    pub(super) fn redemander_a_l_heure(&mut self) -> Fin {
        match self.redemande_prevue {
            Some(quand) if Instant::now() >= quand => {
                self.redemande_prevue = None;
                self.redemander()
            }
            _ => Fin::Rien,
        }
    }

    /// Lit la fin de la demande en cours et garde le verrou si sa rupture ne demande pas de
    /// lâcher le dossier ; dit ce qui s'est passé.
    pub(super) fn entretenir(&mut self) -> Fin {
        let echange = self.echange.as_ptr();
        let mut octets = 0u32;
        // SAFETY: le recouvrement est celui de la demande envoyée par `envoyer` ; sans attente.
        let fin = unsafe {
            GetOverlappedResult(
                self.poignee,
                &raw const (*echange).recouvrement,
                &mut octets,
                false,
            )
        };
        match fin {
            Err(e) if e.code() == ERROR_IO_INCOMPLETE.to_hresult() => return Fin::Rien,
            Err(_) => {
                self.en_cours = false;
                return Fin::ALacher;
            }
            Ok(()) => self.en_cours = false,
        }
        if let Some(suite) = self.apres_l_acquit.take() {
            // L'acquit sans verrou d'une ouverture sans partage a fini.
            return self.suivre_l_acquit(suite);
        }
        // SAFETY: la demande est finie : Windows n'écrit plus dans l'échange.
        let sortie = unsafe { (*echange).sortie };
        if sortie.drapeaux & ACQUIT_ATTENDU != 0 && sortie.drapeaux & OUVERTURE_EN_ATTENTE != 0 {
            return self.laisser_echouer_l_ouverture();
        }
        self.ouvertures_de_suite = 0;
        if sortie.drapeaux & ACQUIT_ATTENDU == 0 {
            // Rompu sans acquit à rendre : le redemander.
            return self.redemander();
        }
        if sortie.nouveau_niveau == 0 {
            // Le contenu du dossier a changé : l'acquit qui redemande le verrou le rend aussitôt
            // (M16). Si une opération attend déjà la fermeture, Windows le refuse (M21).
            return if self.tenir(ACQUIT) {
                Fin::Rien
            } else {
                Fin::ALacher
            };
        }
        // Rompu vers la lecture seule : le dossier ou un parent est renommé, déplacé ou
        // supprimé, et l'opération attend la fermeture de la poignée.
        Fin::ALacher
    }

    /// Une ouverture sans partage attend : acquitté sans verrou, elle échoue comme avant (la
    /// poignée reste ouverte), puis le verrou est redemandé. Acquitter en le redemandant la
    /// ferait rompre encore (M17). Le redemander aussitôt après l'acquit aussi, tant que
    /// l'ouverture n'a pas vu son échec : à la deuxième rupture de suite, il ne l'est qu'après
    /// [`APRES_UNE_OUVERTURE`] (R245).
    fn laisser_echouer_l_ouverture(&mut self) -> Fin {
        self.ouvertures_de_suite = self.ouvertures_de_suite.saturating_add(1);
        let suite = if self.ouvertures_de_suite > 1 {
            Suite::Differer
        } else {
            Suite::Redemander
        };
        let fin = match self.envoyer(ACQUIT, 0) {
            Ok(Envoi::EnCours) => {
                self.apres_l_acquit = Some(suite);
                Fin::Rien
            }
            Ok(Envoi::Fini) => self.suivre_l_acquit(suite),
            Err(_) => Fin::ALacher,
        };
        match fin {
            Fin::Rien => Fin::OuvertureEnAttente(suite),
            autre => autre,
        }
    }

    /// Après l'acquit sans verrou d'une ouverture sans partage : redemande le verrou, ou prévoit
    /// de le redemander.
    fn suivre_l_acquit(&mut self, suite: Suite) -> Fin {
        match suite {
            Suite::Redemander => self.redemander(),
            Suite::Differer => {
                self.redemande_prevue = Some(Instant::now() + APRES_UNE_OUVERTURE);
                Fin::Rien
            }
        }
    }

    /// Redemande le verrou : [`Fin::Rien`] s'il est accordé, sinon [`Fin::ALacher`] (la poignée
    /// se rouvrira en le redemandant).
    fn redemander(&mut self) -> Fin {
        if self.tenir(DEMANDE) {
            Fin::Rien
        } else {
            Fin::ALacher
        }
    }

    /// Demande le verrou, ou acquitte la rupture en le redemandant (`ACQUIT`) : vrai s'il est
    /// accordé, la demande en cours jusqu'à la prochaine rupture.
    fn tenir(&mut self, drapeaux: u32) -> bool {
        matches!(
            self.envoyer(drapeaux, LECTURE_ET_POIGNEE),
            Ok(Envoi::EnCours)
        )
    }

    /// Envoie une demande (`DEMANDE`) ou un acquit (`ACQUIT`) du `niveau` donné.
    fn envoyer(&mut self, drapeaux: u32, niveau: u32) -> windows::core::Result<Envoi> {
        debug_assert!(!self.en_cours, "une demande est déjà en cours");
        let echange = self.echange.as_ptr();
        // SAFETY: aucune demande en cours : Windows n'écrit pas dans l'échange.
        unsafe {
            echange.write(Echange {
                recouvrement: OVERLAPPED {
                    hEvent: self.evenement.0,
                    ..Default::default()
                },
                entree: Entree {
                    version: 1,
                    longueur: size_of::<Entree>() as u16,
                    niveau,
                    drapeaux,
                },
                sortie: Sortie {
                    version: 1,
                    longueur: size_of::<Sortie>() as u16,
                    ..Default::default()
                },
            });
        }
        // SAFETY: événement valide ; aucune demande en cours ne peut le signaler.
        unsafe { ResetEvent(self.evenement.0) }?;
        // SAFETY: poignée ouverte en mode recouvert ; l'échange est sur le tas et n'est libéré
        // qu'après la fin de la demande (voir `Drop`).
        let envoi = unsafe {
            DeviceIoControl(
                self.poignee,
                self.demande,
                Some((&raw const (*echange).entree).cast::<c_void>()),
                size_of::<Entree>() as u32,
                Some((&raw mut (*echange).sortie).cast::<c_void>()),
                size_of::<Sortie>() as u32,
                None,
                Some(&raw mut (*echange).recouvrement),
            )
        };
        match envoi {
            Ok(()) => Ok(Envoi::Fini),
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                self.en_cours = true;
                Ok(Envoi::EnCours)
            }
            Err(e) => Err(e),
        }
    }
}

impl Drop for Verrou {
    fn drop(&mut self) {
        let echange = self.echange.as_ptr();
        if self.en_cours {
            let mut octets = 0u32;
            // SAFETY: poignée (encore ouverte, voir `Lecture`) et recouvrement valides. On
            // annule notre propre demande puis on attend sa fin : après, Windows ne touche plus
            // à l'échange.
            unsafe {
                let recouvrement = &raw const (*echange).recouvrement;
                let _ = CancelIoEx(self.poignee, Some(recouvrement));
                let _ = GetOverlappedResult(self.poignee, recouvrement, &mut octets, true);
            }
        }
        // SAFETY: le pointeur vient de `Box::leak` dans `demander`, n'est rendu qu'ici, et plus
        // aucune demande ne le vise.
        drop(unsafe { Box::from_raw(echange) });
    }
}

/// Le dossier ouvert par son numéro sur le volume, sans droit de lecture du contenu. Windows ne
/// compte pas une telle poignée parmi celles qui retiennent les parents (M13) ; elle suit le
/// dossier où qu'il aille sur son volume : le fil y relit où rouvrir sa poignée après une
/// rupture du verrou.
pub(super) struct Ancre(Poignee);

impl Ancre {
    /// L'ancre du dossier ouvert sur `dossier`, prise avant de fermer cette poignée ; `None` si
    /// Windows ne la donne pas (son numéro illisible).
    pub(super) fn ouvrir(dossier: HANDLE) -> Option<Ancre> {
        let (_, numero) = identite(dossier)?;
        let poignee = ouvrir_par_numero(dossier, numero, FILE_FLAG_BACKUP_SEMANTICS);
        poignee.ok().map(|p| Ancre(Poignee(p)))
    }

    pub(super) fn poignee(&self) -> HANDLE {
        self.0.0
    }

    /// Vrai si le dossier est supprimé. Tant que l'ancre est ouverte, il attend sa fermeture
    /// dans `\$Extend\$Deleted`, et c'est le chemin qu'elle rendrait (M22).
    pub(super) fn supprime(&self) -> bool {
        en_suppression(self.0.0) == Some(true)
    }
}
