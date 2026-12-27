//! La surveillance d'un dossier : `ReadDirectoryChangesW` en lecture recouverte, sur un fil
//! dédié, et les changements regroupés par fenêtres de 100 ms.
//!
//! Le fil attend à la fois la fin de la lecture, un événement d'arrêt et les ordres du retrait
//! du volume (`WaitForMultipleObjects`). À l'arrêt, il annule sa lecture (`CancelIoEx`) et
//! attend que Windows ait fini d'écrire dans le tampon avant de le libérer. Sur un partage muet, cette
//! attente peut durer : le surveillant renonce au fil, qui garde son tampon et sa poignée (R2224).
//!
//! La poignée tient un verrou de Windows (un « oplock » lecture et poignée) qui laisse
//! renommer, déplacer ou mettre à la corbeille les parents du dossier : le renommage rompt le
//! verrou, le fil ferme sa poignée et la rouvre où le dossier est allé (voir [`verrou`],
//! R242). Les changements attendent alors la fin de la reprise, qui peut prendre plusieurs tours
//! si l'opération n'a pas fini (R252) ; d'un tour à l'autre, la poignée se rouvre de plus en
//! plus tard ([`retenue`], R256). Sans ce verrou (un partage réseau, peut-être FAT ou
//! exFAT), la poignée retient les parents comme avant (R232, R246) ; une opération de Récif sur l'un
//! d'eux la fait lâcher ([`parents`]).
//!
//! La poignée suit le dossier quand il est renommé ou déplacé, sans que Windows le signale
//! dans le dossier lui-même : le fil relit son chemin réel (`GetFinalPathNameByHandleW`) à la
//! rupture du verrou, à la fin de chaque salve et à la demande
//! ([`Surveillant::verifier_chemin`]), jamais sur une minuterie. Un chemin réel qui a changé
//! donne [`Changement::Deplace`] ; parti dans la corbeille, le dossier est supprimé pour Récif
//! (R230). À la demande, il vérifie aussi que le chemin donné (une jonction, un lecteur réseau)
//! mène encore au dossier (R239).
//!
//! La poignée ouverte sur le dossier empêcherait d'éjecter son volume, de le verrouiller (une
//! vérification du disque, un formatage, l'éjection d'un support) ou de le démonter : elle est
//! inscrite aux annonces du volume (`CM_Register_Notification`). À une demande de retrait ou de
//! verrou, le fil ferme la poignée ; si la demande échoue, ou au déverrouillage (qu'il y ait eu
//! un démontage ou non : une vérification du disque, un formatage), il la rouvre et fait tout
//! relire. Si le volume se démonte sans verrou, il essaie de la rouvrir, de plus en plus
//! espacé, pendant deux minutes environ ([`REPRISES`]). Si le volume part, ou si rien ne
//! revient, il fait tout relire et s'arrête (la relecture dira si le dossier est encore là).

mod chemin_reel;
mod controle;
mod fil;
mod identite;
mod lecture;
mod lot;
mod parents;
mod poignee;
mod retenue;
mod temoin;
#[cfg(test)]
mod tests;
mod verrou;

use std::ffi::OsString;
use std::io;
use std::ops::ControlFlow;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::MAX_PATH;
use windows::Win32::Storage::FileSystem::GetVolumePathNameW;
use windows::Win32::System::Threading::SetEvent;
use windows::core::PCWSTR;

use recif_core::corbeille::dans_la_corbeille;

use crate::erreurs::erreur_io;
use crate::liste::{chemin_etendu, sans_prefixe_etendu, vers_wide};
use crate::patience::{PATIENCE, Partage, Souffle, mener, partage_de, rejoindre};
pub(crate) use chemin_reel::sur_ce_pc;
use chemin_reel::{Chemin, lire_sur};
use controle::{Controle, Inscription};
use fil::suivre;
pub use identite::{Identite, identite_de};
pub(crate) use identite::{existe_encore, identite, numeros_surs, ouvrir};
use lecture::{FinDUneLecture, Lecture, annuler_et_attendre};
pub(crate) use parents::lacher_sous;
use poignee::{Poignee, nouvel_evenement};
pub use temoin::Temoin;
use verrou::FSCTL_REQUEST_OPLOCK;

/// Le premier changement ouvre une fenêtre de cette durée ; le rappel part à sa fin avec
/// tout ce qu'elle a reçu.
const FENETRE: Duration = Duration::from_millis(100);

/// Après une rupture du verrou, le plus long que les changements attendent la suite de la
/// reprise (R252) : le nouveau chemin du dossier, ou sa poignée rouverte au même endroit qui
/// garde son verrou toute une fenêtre. Sous forte charge, un renommage de 228 ms (de l'appel à
/// son retour) a rompu le verrou huit fois en 170 ms avant de finir : la poignée d'origine, puis
/// sept fois la poignée rouverte (mesuré, R252).
const RETENUE: Duration = Duration::from_secs(2);

/// Après un démontage sans verrou, les délais des essais de rouvrir le dossier, chacun compté
/// depuis le précédent : un volume encore là se remonte au premier accès ; au bout de deux
/// minutes environ, le fil fait tout relire et s'arrête.
const REPRISES: [Duration; 9] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
    Duration::from_secs(30),
    Duration::from_secs(60),
];

/// Les réglages d'une surveillance : sa fenêtre de regroupement, ses essais de réouverture, la
/// demande du verrou et l'ancre (les tests les changent).
#[derive(Debug, Clone, Copy)]
struct Reglages {
    fenetre: Duration,
    /// Suivre aussi ce qui se passe dans les sous-dossiers.
    avec_sous_dossiers: bool,
    /// Voir [`RETENUE`].
    retenue: Duration,
    reprises: &'static [Duration],
    /// Le code de contrôle qui demande le verrou laissant renommer les parents
    /// ([`FSCTL_REQUEST_OPLOCK`]), à l'ouverture du dossier ; les tests en passent d'autres,
    /// pour que Windows le refuse comme un volume qui ne le prend pas en charge, ou cette fois.
    demande_au_depart: u32,
    /// Le même code, pour toutes les demandes qui suivent l'ouverture (réouvertures, verrou
    /// redemandé).
    demande_du_verrou: u32,
    /// Ouvrir l'ancre du dossier à la rupture du verrou ; les tests s'en passent pour suivre une
    /// rupture dont l'ancre ne s'ouvre pas.
    ancre: bool,
    /// Sur un partage, ce que l'ouverture du dossier, puis la fin du fil, peuvent prendre avant que Récif n'y renonce.
    patience: Duration,
    /// Comment finit la lecture en cours quand la poignée se lâche ; les tests en prennent une que Windows ne rend pas.
    fin_d_une_lecture: FinDUneLecture,
}

const REGLAGES: Reglages = Reglages {
    fenetre: FENETRE,
    avec_sous_dossiers: false,
    retenue: RETENUE,
    reprises: &REPRISES,
    demande_au_depart: FSCTL_REQUEST_OPLOCK,
    demande_du_verrou: FSCTL_REQUEST_OPLOCK,
    ancre: true,
    patience: PATIENCE,
    fin_d_une_lecture: annuler_et_attendre,
};

/// Un changement dans le dossier surveillé ; les noms sont relatifs au dossier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changement {
    Ajoute(OsString),
    Supprime(OsString),
    Modifie(OsString),
    Renomme {
        ancien: OsString,
        nouveau: OsString,
    },
    /// Le dossier surveillé a changé de chemin réel (renommé, déplacé, un de ses parents
    /// renommé, ou seulement sa casse) : son nouveau chemin réel, sans préfixe `\\?\`. Il vient
    /// en tête de son lot ; les noms qui le suivent sont relatifs au dossier. L'appli relit le
    /// dossier à son nouveau chemin : un `ARelire` qui le suit ne change rien.
    Deplace(PathBuf),
    /// Trop de changements d'un coup, ou dossier devenu illisible : tout relire.
    ARelire,
}

/// Ce que la surveillance suit du chemin de son dossier, selon ce que Windows lit sur sa
/// poignée à l'ouverture (R237, R238).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuiviDuChemin {
    /// Les déplacements et le départ à la corbeille.
    Complet,
    /// Le départ à la corbeille seul : Windows ne rend pas le chemin avec son volume (un volume
    /// sans lettre ni dossier de montage), seulement depuis sa racine.
    CorbeilleSeule,
    /// Rien : Windows ne rend aucun chemin.
    Aucun,
}

/// Surveille un dossier tant qu'il vit ; le lâcher arrête la surveillance.
///
/// `Drop` attend la fin du fil : au retour, plus aucun rappel n'arrive, et un lot qui
/// attendait la fin de sa fenêtre est jeté. Sur un disque local, il dure quelques
/// millisecondes ; il bloque tant qu'un rappel est en cours. Sur un partage qui ne répond plus, il
/// n'attend que sa patience, puis laisse le fil finir seul, avec ce qu'il tient : un rappel en cours
/// peut alors finir après lui. D'où deux règles pour l'appelant : le lâcher hors
/// du fil de l'interface (dans l'appli, sur un ouvrier, R14), et ne jamais faire attendre au
/// rappel un fil qui pourrait être en train de le lâcher (le rappel de l'appli ne fait que
/// poster vers l'interface, R13) : l'attente croisée serait un interblocage.
pub struct Surveillant {
    controle: Arc<Controle>,
    /// L'inscription à la demande de retrait du volume ; `None` quand Windows la refuse (un
    /// partage réseau) : la poignée gêne alors le retrait comme avant.
    inscription: Option<Inscription>,
    /// Le temps pris par l'inscription, pour les mesures.
    inscrite_en: Duration,
    /// Le chemin réel du dossier, lu sur sa poignée à l'ouverture.
    chemin_reel: Option<PathBuf>,
    identite: Option<Identite>,
    /// Ce qui est suivi de ce chemin.
    suivi_du_chemin: SuiviDuChemin,
    /// Le verrou refusé à l'ouverture.
    parents_retenus: Option<ParentsRetenus>,
    /// Le partage du dossier ; `None` sur un disque de ce PC.
    partage: Option<Partage>,
    patience: Duration,
    fil: Option<JoinHandle<()>>,
}

/// Windows a refusé le verrou qui laisse renommer les parents du dossier : tant que la
/// surveillance tient le dossier sans lui, ses parents ne se renomment, ne se déplacent ni ne
/// vont à la corbeille (R232, R246).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParentsRetenus {
    /// La racine du volume du dossier (`C:\`, un dossier de montage, `\\serveur\partage\`), ou
    /// le dossier lui-même si Windows ne la dit pas : de quoi ne dire qu'une fois par volume
    /// qu'il refuse le verrou.
    pub racine: PathBuf,
    /// Vrai si le refus dit que le volume ne prend pas le verrou en charge (un partage réseau,
    /// peut-être FAT ou exFAT) ; faux pour un refus qui peut ne valoir que cette fois (une
    /// opération en cours sur le dossier), que la surveillance redemande.
    pub volume_sans_verrou: bool,
    /// Le refus de Windows.
    pub raison: String,
}

impl Surveillant {
    /// Le temps qu'a pris l'inscription aux annonces du volume (`CM_Register_Notification`),
    /// pour le journal détaillé.
    pub fn inscrite_en(&self) -> Duration {
        self.inscrite_en
    }

    /// Le chemin réel du dossier lu sur sa poignée à l'ouverture, sans préfixe `\\?\` : celui
    /// auquel un [`Changement::Deplace`] se compare (R229). Il peut différer du chemin donné à
    /// [`surveiller`] sans que rien n'ait bougé (un lecteur réseau, un lecteur `subst`, une
    /// jonction). `None` si Windows ne l'a pas rendu : les déplacements ne sont pas suivis (voir
    /// [`suivi_du_chemin`](Self::suivi_du_chemin)).
    pub fn chemin_reel(&self) -> Option<&Path> {
        self.chemin_reel.as_deref()
    }

    /// L'identité du dossier, lue sur sa poignée à l'ouverture ; `None` si Windows ne la dit pas.
    pub fn identite(&self) -> Option<Identite> {
        self.identite
    }

    /// Ce qui est suivi du chemin du dossier.
    pub fn suivi_du_chemin(&self) -> SuiviDuChemin {
        self.suivi_du_chemin
    }

    /// Le refus du verrou à l'ouverture, s'il y en a eu un : les parents du dossier restent
    /// retenus ; refusé cette fois, le verrou est redemandé, et les libère une fois obtenu
    /// (R246).
    pub fn parents_retenus(&self) -> Option<&ParentsRetenus> {
        self.parents_retenus.as_ref()
    }

    /// Demande au fil de relire le chemin réel du dossier, sans l'attendre : s'il a changé, le
    /// rappel le reçoit aussitôt (`Deplace`, ou `ARelire` s'il est parti à la corbeille). Le
    /// fil vérifie aussi que le chemin donné mène encore au dossier ; sinon, le rappel reçoit
    /// le chemin réel inchangé dans un `Deplace` (R239). Rien n'est lu sur le fil de
    /// l'appelant.
    pub fn verifier_chemin(&self) {
        self.controle.verifier.store(true, Ordering::Release);
        self.reveiller();
    }

    /// [`verifier_chemin`](Self::verifier_chemin), avec une réponse : le rappel reçoit le
    /// nouveau chemin (`Deplace`), ou `ARelire` quand le chemin donné mène encore au dossier
    /// (ou que Windows ne permet pas de le dire). Pendant une reprise de la poignée, ou une
    /// annonce du volume, la réponse est celle de leur fin ; une surveillance arrêtée a remis
    /// son dernier lot. Pour l'appli qui ne trouve plus le dossier pendant que sa surveillance
    /// vit, et attend ce qu'elle dira (R252).
    pub fn confirmer_chemin(&self) {
        self.controle.confirmer.store(true, Ordering::Release);
        self.reveiller();
    }

    /// Vrai quand la surveillance s'est arrêtée d'elle-même (le dossier supprimé, son volume
    /// parti, une reprise qui renonce) : son dernier lot, un `ARelire`, est parti ou part en ce
    /// moment, et aucun ne suivra. Dit avant ce dernier rappel.
    pub fn arretee(&self) -> bool {
        self.controle.finie.load(Ordering::Acquire)
    }

    fn reveiller(&self) {
        // SAFETY: événement valide, gardé en vie par l'`Arc`.
        unsafe {
            let _ = SetEvent(self.controle.reveil.0);
        }
    }
}

impl Drop for Surveillant {
    fn drop(&mut self) {
        // SAFETY: l'événement est valide, gardé en vie par l'`Arc`.
        unsafe {
            let _ = SetEvent(self.controle.arret.0);
        }
        // Avant de lâcher le contrôle : la désinscription attend la fin d'un rappel de Windows
        // en cours, qui s'en sert. Le fil arrêté marque sa poignée fermée, ce qui libère un
        // rappel qui l'attendait.
        drop(self.inscription.take());
        if let Some(fil) = self.fil.take() {
            // Lâché depuis le rappel lui-même : attendre son propre fil bloquerait pour
            // toujours. Le fil voit l'arrêt dès le retour du rappel et n'en lance plus.
            if fil.thread().id() != thread::current().id() {
                match &self.partage {
                    None => drop(fil.join()),
                    Some(partage) => {
                        if !rejoindre(fil, self.patience) {
                            self.controle.abandonner_le_fil(partage);
                        }
                    }
                }
            }
        }
    }
}

/// Surveille `dossier`, et tout ce qu'il contient avec `avec_sous_dossiers` (un nom est alors son
/// chemin depuis `dossier`), et remet au `rappel` les changements,
/// regroupés : au plus un appel par tranche de 100 ms, un `ARelire` seul quand le détail est
/// perdu (débordement, dossier supprimé ou devenu illisible). Après la suppression du dossier,
/// ou son départ dans la corbeille, le rappel reçoit `ARelire` et la surveillance s'arrête
/// d'elle-même. Renommé ou déplacé, lui ou un de ses parents, le dossier reste surveillé, et le
/// rappel reçoit son nouveau chemin (`Deplace`) aussitôt (R242) ; sans verrou, à la fin de la
/// salve suivante ou à la demande.
///
/// La poignée laisse renommer, déplacer et supprimer le dossier lui-même. Elle laisse aussi
/// renommer ou déplacer ses parents grâce à son verrou ; un volume qui le refuse les retient
/// ([`Surveillant::parents_retenus`]).
///
/// Le rappel est appelé sur le fil de surveillance (voir R13 sur [`Surveillant`]). S'il
/// panique, la panique est signalée et la surveillance continue, version publiée comprise
/// (`panic = "unwind"`, R313 du plan 3).
/// L'ouverture du dossier touche le disque : à ne pas appeler depuis le fil de l'interface. Un partage muet rend une
/// erreur que reconnaît [`dit_muet`](crate::patience::dit_muet).
pub fn surveiller(
    dossier: &Path,
    avec_sous_dossiers: bool,
    rappel: Box<dyn Fn(Vec<Changement>) + Send>,
) -> io::Result<Surveillant> {
    let reglages = Reglages {
        avec_sous_dossiers,
        ..REGLAGES
    };
    surveiller_avec(dossier, reglages, dans_la_corbeille, rappel)
}

/// [`surveiller`], pour la corbeille d'un disque : la voir changer de chemin ne la dit pas supprimée.
pub(crate) fn surveiller_la_corbeille(
    dossier: &Path,
    rappel: Box<dyn Fn(Vec<Changement>) + Send>,
) -> io::Result<Surveillant> {
    surveiller_avec(dossier, REGLAGES, JAMAIS_JETEE, rappel)
}

/// Ce que [`surveiller_avec`] demande d'un chemin, pour la corbeille elle-même : elle y est toujours, et
/// n'est pas pour autant un dossier jeté (R230).
const JAMAIS_JETEE: fn(&Path) -> bool = |_| false;

/// [`surveiller`], avec les `reglages` donnés (les tests prennent de très longues fenêtres, des
/// essais de réouverture très courts, ou se passent du verrou), et `corbeille` pour dire si un
/// chemin, écrit depuis la racine de son volume, est dans la corbeille ([`dans_la_corbeille`] ;
/// les tests en prennent une à eux, dans un dossier temporaire).
fn surveiller_avec(
    dossier: &Path,
    reglages: Reglages,
    corbeille: fn(&Path) -> bool,
    rappel: Box<dyn Fn(Vec<Changement>) + Send>,
) -> io::Result<Surveillant> {
    surveiller_sur(partage_de(dossier), dossier, reglages, corbeille, rappel)
}

/// [`surveiller_avec`], `partage` disant si le dossier est sur un partage.
fn surveiller_sur(
    partage: Option<Partage>,
    dossier: &Path,
    reglages: Reglages,
    corbeille: fn(&Path) -> bool,
    rappel: Box<dyn Fn(Vec<Changement>) + Send>,
) -> io::Result<Surveillant> {
    let controle = Arc::new(Controle::nouveau()?);
    let controle_du_fil = Arc::clone(&controle);
    let donne = dossier.to_path_buf();
    let corps = move |souffle: Souffle<(), io::Result<Depart>>| {
        // L'ouverture, le verrou et la première lecture partent d'ici : Windows annule les
        // E/S d'un fil qui se termine, elles ne peuvent donc pas être lancées par
        // l'appelant. `surveiller` attend qu'elles soient lancées, pour qu'aucun changement
        // survenu après son retour ne soit perdu.
        match demarrer(donne, &controle_du_fil, reglages, corbeille) {
            Ok((lecture, chemin, depart)) => {
                // Trop tard, l'appelant n'est plus là : la lecture est lâchée aussitôt.
                if souffle.finir(Ok(depart)) {
                    suivre(lecture, chemin, &controle_du_fil, reglages, rappel);
                }
            }
            Err(e) => {
                souffle.finir(Err(e));
            }
        }
        // La lecture est lâchée : plus aucune poignée sur le dossier.
        controle_du_fil.finie.store(true, Ordering::Release);
        controle_du_fil.marquer(false);
        controle_du_fil.fil_fini();
    };
    let sans_lot = &mut |()| ControlFlow::Continue(());
    let (depart, fil) = mener(
        "recif-surveillance",
        partage.as_ref(),
        reglages.patience,
        corps,
        sans_lot,
    )?;
    let depart = match depart {
        Ok(depart) => depart,
        Err(e) => {
            let _ = fil.join();
            return Err(e);
        }
    };
    if depart.parents_retenus.is_some() {
        let reel = depart.chemin_reel.clone();
        let dossiers = std::iter::once(dossier.to_path_buf()).chain(reel);
        parents::inscrire(dossiers.collect(), &controle);
    }
    // Une jonction de ce PC peut mener sur un partage.
    let partage = partage.or_else(|| partage_de(depart.chemin_reel.as_deref()?));
    Ok(Surveillant {
        controle,
        inscription: depart.inscription,
        inscrite_en: depart.inscrite_en,
        chemin_reel: depart.chemin_reel,
        identite: depart.identite,
        suivi_du_chemin: depart.suivi_du_chemin,
        parents_retenus: depart.parents_retenus,
        partage,
        patience: reglages.patience,
        fil: Some(fil),
    })
}

/// Ce que le fil de surveillance rend au démarrage.
struct Depart {
    inscription: Option<Inscription>,
    inscrite_en: Duration,
    chemin_reel: Option<PathBuf>,
    identite: Option<Identite>,
    suivi_du_chemin: SuiviDuChemin,
    parents_retenus: Option<ParentsRetenus>,
}

/// Sur le fil de surveillance : ouvre le dossier avec son verrou, lance sa lecture, lit son
/// chemin réel et l'inscrit aux annonces de son volume.
fn demarrer(
    dossier: PathBuf,
    controle: &Arc<Controle>,
    reglages: Reglages,
    corbeille: fn(&Path) -> bool,
) -> io::Result<(Lecture, Chemin, Depart)> {
    // Refusé, le verrou ne l'empêche pas : le dossier s'ouvre sans lui, comme avant.
    let mut lecture = Lecture::ouvrir(&dossier, reglages.demande_au_depart, true, reglages)?;
    lecture.armer().map_err(erreur_io)?;
    let poignee = lecture.dossier.0;
    let racine = lecture.verrou.is_err().then(|| racine_du_volume(&dossier));
    let chemin = Chemin::nouveau(dossier, corbeille, |noms, ecriture| {
        lire_sur(poignee, noms, ecriture)
    });
    // Une jonction de ce PC peut mener sur un partage : seul le chemin réel le dit.
    if lecture.verrou.is_err() && chemin.reel().and_then(partage_de).is_some() {
        lecture.ne_plus_demander_le_verrou();
    }
    let refus = lecture.verrou.as_ref().err();
    let parents_retenus = (refus.zip(racine)).map(|(refus, racine)| ParentsRetenus {
        racine,
        volume_sans_verrou: lecture.sans_verrou,
        raison: refus.to_string(),
    });
    let debut = Instant::now();
    let inscription = Inscription::nouvelle(poignee, controle);
    let depart = Depart {
        inscription,
        inscrite_en: debut.elapsed(),
        chemin_reel: chemin.reel().map(Path::to_path_buf),
        identite: identite(poignee),
        suivi_du_chemin: chemin.suivi(),
        parents_retenus,
    };
    Ok((lecture, chemin, depart))
}

/// La racine du volume de `dossier` (`C:\`, un dossier de montage, `\\serveur\partage\`), sans
/// préfixe `\\?\` ; le dossier lui-même si Windows ne la dit pas.
fn racine_du_volume(dossier: &Path) -> PathBuf {
    let chemin = vers_wide(&chemin_etendu(dossier));
    // La racine n'est jamais plus longue que le chemin.
    let mut racine = vec![0u16; chemin.len().max(MAX_PATH as usize) + 1];
    // SAFETY: `chemin` est terminé par 0 ; le tampon est passé avec sa taille.
    if unsafe { GetVolumePathNameW(PCWSTR(chemin.as_ptr()), &mut racine) }.is_err() {
        return dossier.to_path_buf();
    }
    let fin = racine.iter().position(|&u| u == 0).unwrap_or(racine.len());
    PathBuf::from(OsString::from_wide(&sans_prefixe_etendu(&racine[..fin])))
}
