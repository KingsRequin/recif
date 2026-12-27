//! Le contrôle partagé entre le fil de surveillance, le surveillant et les annonces du volume
//! (`CM_Register_Notification`), qui demandent de lâcher ou de rouvrir la poignée du dossier.

use std::ffi::c_void;
use std::io;
use std::sync::atomic::AtomicBool;
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICECUSTOMEVENT, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE,
    CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED, CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE,
    CM_NOTIFY_ACTION_DEVICEREMOVEPENDING, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_1, CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
    CM_Register_Notification, CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::System::Threading::SetEvent;
use windows::Win32::UI::WindowsAndMessaging::{
    GUID_IO_VOLUME_DISMOUNT, GUID_IO_VOLUME_LOCK, GUID_IO_VOLUME_LOCK_FAILED, GUID_IO_VOLUME_UNLOCK,
};
use windows::core::GUID;

use super::{Poignee, nouvel_evenement};
use crate::patience::{Partage, Place};

/// Le temps laissé au fil pour fermer sa poignée quand Windows demande le retrait ou le verrou
/// du volume : au-delà, la réponse part quand même, et la demande échoue si la poignée est
/// encore ouverte.
const ATTENTE_RETRAIT: Duration = Duration::from_secs(2);

/// Ce que le fil de surveillance partage avec le rappel de Windows qui annonce le retrait du
/// volume (sur un fil du système).
pub(super) struct Controle {
    /// L'arrêt de la surveillance (réinitialisation manuelle).
    pub(super) arret: Poignee,
    /// Signalé à chaque ordre du rappel et à chaque demande de vérification du chemin
    /// (réinitialisation automatique).
    pub(super) reveil: Poignee,
    etat: Mutex<EtatDeLaPoignee>,
    /// Avertit le rappel que la poignée du dossier vient d'être fermée.
    changee: Condvar,
    /// Une relecture du chemin réel demandée
    /// ([`Surveillant::verifier_chemin`](super::Surveillant::verifier_chemin)), que le fil fait
    /// à son réveil.
    pub(super) verifier: AtomicBool,
    /// Une confirmation du chemin demandée
    /// ([`Surveillant::confirmer_chemin`](super::Surveillant::confirmer_chemin)) : la
    /// vérification, avec une réponse.
    pub(super) confirmer: AtomicBool,
    /// Vrai dès que le fil va remettre son dernier lot : il s'arrête après lui
    /// ([`Surveillant::arretee`](super::Surveillant::arretee)).
    pub(super) finie: AtomicBool,
    /// Le fil que le surveillant n'a pas pu attendre, compté dans son partage jusqu'à sa fin.
    abandon: Mutex<Abandon>,
    #[cfg(test)]
    pub(super) compteurs: Compteurs,
}

/// Pour les tests : ce qu'a fait le fil.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Compteurs {
    /// Les lectures revenues au fil.
    pub(super) lectures_finies: std::sync::atomic::AtomicUsize,
    /// Les ruptures du verrou par une ouverture sans partage.
    pub(super) ouvertures_en_attente: std::sync::atomic::AtomicUsize,
    /// Parmi elles, celles après lesquelles le verrou est redemandé aussitôt (la première
    /// d'une suite).
    pub(super) redemandes_aussitot: std::sync::atomic::AtomicUsize,
    /// Les poignées fermées à une rupture du verrou.
    pub(super) fermetures_sur_rupture: std::sync::atomic::AtomicUsize,
    /// Les poignées rouvertes par une reprise.
    pub(super) reouvertures: std::sync::atomic::AtomicUsize,
    /// Les essais de réouverture d'une reprise qui ont échoué, le suivant prévu.
    pub(super) reouvertures_remises: std::sync::atomic::AtomicUsize,
    /// Vrai quand une demande du verrou est en cours (le dossier le tient), lu à chaque
    /// entretien du verrou ; publié avant les compteurs.
    pub(super) verrou_tenu: AtomicBool,
}

/// Pour les tests : compte un fait du fil.
#[cfg(test)]
pub(super) fn compter(compteur: &std::sync::atomic::AtomicUsize) {
    compteur.fetch_add(1, Ordering::SeqCst);
}

#[derive(Default)]
struct Abandon {
    fil_fini: bool,
    place: Option<Place>,
}

struct EtatDeLaPoignee {
    /// Vrai tant que le fil tient une poignée ouverte sur le dossier.
    ouverte: bool,
    /// Les ordres du rappel pas encore lus par le fil, dans l'ordre d'arrivée.
    ordres: Vec<Ordre>,
    /// Le fil obéit à des ordres dont un de rouvrir : la poignée peut s'ouvrir d'un instant à l'autre.
    reprise: bool,
    /// Les opérations de Récif en cours qui la veulent fermée.
    operations: usize,
}

/// Ce que les annonces du volume demandent au fil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ordre {
    /// Windows veut retirer ou verrouiller le volume : fermer la poignée, et attendre l'annonce
    /// qui dira la suite.
    Lacher,
    /// Le volume se démonte : fermer la poignée ; sans verrou en cours, essayer de la rouvrir
    /// ([`REPRISES`]).
    Demonte,
    /// Le retrait ou le verrou a échoué, ou le volume est déverrouillé : rouvrir la poignée, et
    /// tout relire.
    Reprendre,
    /// Le volume est parti : tout relire, puis s'arrêter.
    Perdu,
}

/// L'ordre que donne une annonce de Windows sur le volume. `evenement` est l'identifiant d'une
/// annonce particulière du système de fichiers (`CM_NOTIFY_ACTION_DEVICECUSTOMEVENT`) ; les
/// suites demandées sont celles de la documentation de `IoEvent.h`. Un démontage forcé arrive
/// sans verrou : aucune annonce ne dira que le volume est remonté, d'où les essais.
fn ordre_de(action: CM_NOTIFY_ACTION, evenement: Option<GUID>) -> Option<Ordre> {
    match action {
        CM_NOTIFY_ACTION_DEVICEQUERYREMOVE => Some(Ordre::Lacher),
        CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED => Some(Ordre::Reprendre),
        CM_NOTIFY_ACTION_DEVICEREMOVEPENDING | CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE => {
            Some(Ordre::Perdu)
        }
        CM_NOTIFY_ACTION_DEVICECUSTOMEVENT => match evenement? {
            g if g == GUID_IO_VOLUME_LOCK => Some(Ordre::Lacher),
            g if g == GUID_IO_VOLUME_LOCK_FAILED || g == GUID_IO_VOLUME_UNLOCK => {
                Some(Ordre::Reprendre)
            }
            g if g == GUID_IO_VOLUME_DISMOUNT => Some(Ordre::Demonte),
            _ => None,
        },
        _ => None,
    }
}

impl Controle {
    /// Un contrôle neuf : la poignée du dossier ouverte, aucun ordre en attente.
    pub(super) fn nouveau() -> io::Result<Self> {
        Ok(Self {
            arret: nouvel_evenement(true)?,
            reveil: nouvel_evenement(false)?,
            etat: Mutex::new(EtatDeLaPoignee {
                ouverte: true,
                ordres: Vec::new(),
                reprise: false,
                operations: 0,
            }),
            changee: Condvar::new(),
            verifier: AtomicBool::new(false),
            confirmer: AtomicBool::new(false),
            finie: AtomicBool::new(false),
            abandon: Mutex::default(),
            #[cfg(test)]
            compteurs: Compteurs::default(),
        })
    }

    fn verrou(&self) -> MutexGuard<'_, EtatDeLaPoignee> {
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Transmet au fil l'ordre d'une annonce sur le volume. Pour une demande de retrait, de
    /// verrou ou de démontage, ne rend la main qu'une fois la poignée fermée (au plus
    /// [`ATTENTE_RETRAIT`]) : Windows décide de la suite au retour de son rappel.
    pub(super) fn annoncer(&self, ordre: Ordre) {
        self.ordonner(&mut self.verrou(), ordre);
        if matches!(ordre, Ordre::Lacher | Ordre::Demonte) {
            self.attendre_la_fermeture();
        }
    }

    fn ordonner(&self, etat: &mut EtatDeLaPoignee, ordre: Ordre) {
        etat.ordres.push(ordre);
        // SAFETY: événement valide, gardé en vie par le contrôle.
        unsafe {
            let _ = SetEvent(self.reveil.0);
        }
    }

    /// Une opération de Récif commence, qui veut la poignée fermée ([`Self::attendre_la_fermeture`]) ; elle ne se rouvre
    /// qu'après [`Self::operation_finie`], et la dernière. Un ordre de rouvrir que le fil n'a pas lu ne vaut plus : la fin de
    /// l'opération le redonnera.
    pub(super) fn operation_commence(&self) {
        let mut etat = self.verrou();
        etat.operations += 1;
        etat.ordres.retain(|ordre| *ordre != Ordre::Reprendre);
        self.ordonner(&mut etat, Ordre::Lacher);
    }

    pub(super) fn operation_finie(&self) {
        let mut etat = self.verrou();
        etat.operations -= 1;
        if etat.operations == 0 {
            self.ordonner(&mut etat, Ordre::Reprendre);
        }
    }

    /// Attend que le fil ait fermé sa poignée, [`ATTENTE_RETRAIT`] au plus.
    pub(super) fn attendre_la_fermeture(&self) {
        let mut etat = self.verrou();
        let fin = Instant::now() + ATTENTE_RETRAIT;
        while etat.ouverte || etat.reprise {
            let reste = fin.saturating_duration_since(Instant::now());
            if reste.is_zero() {
                break;
            }
            etat = self
                .changee
                .wait_timeout(etat, reste)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Le fil vient d'ouvrir (`true`) ou de fermer sa poignée sur le dossier.
    pub(super) fn marquer(&self, ouverte: bool) {
        self.verrou().ouverte = ouverte;
        self.changee.notify_all();
    }

    /// Le surveillant renonce à attendre le fil, qu'un appel sur `partage` retient.
    pub(super) fn abandonner_le_fil(&self, partage: &Partage) {
        let mut abandon = self.abandon();
        if !abandon.fil_fini {
            abandon.place = Some(Place::d_un_abandon(partage));
        }
    }

    /// Le fil n'a plus rien d'ouvert, et s'arrête.
    pub(super) fn fil_fini(&self) {
        let mut abandon = self.abandon();
        abandon.fil_fini = true;
        abandon.place = None;
    }

    fn abandon(&self) -> MutexGuard<'_, Abandon> {
        self.abandon.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn prendre_ordres(&self) -> Vec<Ordre> {
        let mut etat = self.verrou();
        etat.reprise = etat.ordres.contains(&Ordre::Reprendre);
        std::mem::take(&mut etat.ordres)
    }

    /// Le fil a fait tout ce que demandaient les ordres pris.
    pub(super) fn ordres_obeis(&self) {
        self.verrou().reprise = false;
        self.changee.notify_all();
    }
}

/// Le rappel de `CM_Register_Notification`, sur un fil du système.
///
/// # Safety
///
/// `contexte` est le [`Controle`] d'un surveillant vivant : il le reste jusqu'après
/// `CM_Unregister_Notification`, qui attend la fin des rappels en cours. `donnees`, s'il n'est
/// pas nul, pointe sur `taille` octets lisibles.
pub(super) unsafe extern "system" fn rappel_de_retrait(
    _inscription: HCMNOTIFICATION,
    contexte: *const c_void,
    action: CM_NOTIFY_ACTION,
    donnees: *const CM_NOTIFY_EVENT_DATA,
    taille: u32,
) -> u32 {
    // L'identifiant d'une annonce particulière, si ses données le contiennent.
    let assez = std::mem::offset_of!(CM_NOTIFY_EVENT_DATA, u) + size_of::<GUID>();
    let evenement = (action == CM_NOTIFY_ACTION_DEVICECUSTOMEVENT
        && !donnees.is_null()
        && taille as usize >= assez)
        // SAFETY: Windows remet, pour une annonce particulière sur une poignée, des données
        // de `taille` octets dont l'en-tête vient d'être vérifié.
        .then(|| unsafe { (*donnees).u.DeviceHandle.EventGuid });
    if let Some(ordre) = ordre_de(action, evenement) {
        // SAFETY: voir la section « Safety » ci-dessus.
        let controle = unsafe { &*contexte.cast::<Controle>() };
        controle.annoncer(ordre);
    }
    ERROR_SUCCESS.0
}

/// L'inscription d'une poignée à la demande de retrait de son volume ; la lâcher la retire, et
/// attend la fin d'un rappel en cours.
pub(super) struct Inscription(HCMNOTIFICATION);

// SAFETY: une inscription n'est pas liée au fil qui l'a faite ; elle n'est retirée qu'une fois.
unsafe impl Send for Inscription {}

impl Inscription {
    /// Inscrit `poignee` ; `None` si Windows refuse (partage réseau, système de fichiers qui ne
    /// le permet pas). `controle` doit vivre plus longtemps que l'inscription.
    pub(super) fn nouvelle(poignee: HANDLE, controle: &Arc<Controle>) -> Option<Self> {
        let filtre = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
            u: CM_NOTIFY_FILTER_0 {
                DeviceHandle: CM_NOTIFY_FILTER_0_1 { hTarget: poignee },
            },
            ..Default::default()
        };
        let mut inscription = HCMNOTIFICATION::default();
        // SAFETY: le filtre vit pendant l'appel ; le contexte pointe sur le contrôle, que le
        // surveillant garde jusqu'après la désinscription (voir son `Drop`).
        let resultat = unsafe {
            CM_Register_Notification(
                &filtre,
                Some(Arc::as_ptr(controle).cast()),
                Some(rappel_de_retrait),
                &mut inscription,
            )
        };
        (resultat == CR_SUCCESS).then_some(Self(inscription))
    }
}

impl Drop for Inscription {
    fn drop(&mut self) {
        // SAFETY: inscription valide, retirée une seule fois, jamais depuis son rappel.
        unsafe {
            let _ = CM_Unregister_Notification(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// Une opération a fini, et la suivante commence avant que le fil n'ait rouvert : elle n'a rien à attendre s'il n'a
    /// pas encore lu qu'il le pouvait ; sinon, elle attend qu'il referme.
    #[test]
    fn une_operation_qui_suit_aussitot_trouve_la_poignee_fermee() {
        let controle = Controle::nouveau().unwrap();
        controle.operation_commence();
        controle.prendre_ordres();
        controle.marquer(false);
        controle.ordres_obeis();
        controle.operation_finie();
        controle.operation_commence();
        assert_eq!(controle.prendre_ordres(), [Ordre::Lacher]);
        controle.ordres_obeis();

        controle.operation_finie();
        assert_eq!(controle.prendre_ordres(), [Ordre::Reprendre]);
        controle.operation_commence();
        let (envoi, fermee) = mpsc::channel();
        std::thread::scope(|fils| {
            fils.spawn(|| {
                controle.attendre_la_fermeture();
                envoi.send(()).unwrap();
            });
            let peu = Duration::from_millis(50);
            assert!(fermee.recv_timeout(peu).is_err(), "elle se rouvre");
            controle.marquer(true);
            controle.ordres_obeis();
            assert!(fermee.recv_timeout(peu).is_err(), "rouverte");
            assert_eq!(controle.prendre_ordres(), [Ordre::Lacher]);
            controle.marquer(false);
            controle.ordres_obeis();
            fermee.recv_timeout(ATTENTE_RETRAIT).unwrap();
        });
    }
}
