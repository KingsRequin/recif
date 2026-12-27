//! Le dossier ouvert avec son verrou, sa lecture recouverte (`ReadDirectoryChangesW`) et la
//! traduction de ce que Windows y écrit.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, ERROR_NOTIFY_ENUM_DIR, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED,
    FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_ATTRIBUTES,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{ResetEvent, WaitForSingleObject};
use windows::core::PCWSTR;

use super::lot::Lot;
use super::verrou::{Verrou, non_pris_en_charge, ouvrir_verrouille};
use super::{Changement, Poignee, Reglages, nouvel_evenement};
use crate::erreurs::erreur_io;
use crate::liste::{chemin_etendu, vers_wide};
use crate::patience::partage_de;

/// Taille du tampon de lecture (64 Ko), en mots de 4 octets : l'API veut un tampon aligné
/// sur un DWORD.
const MOTS_DU_TAMPON: usize = 16 * 1024;

/// Ce qui est signalé : noms de fichiers et de dossiers, taille, date d'écriture, attributs.
const FILTRE: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE(
    FILE_NOTIFY_CHANGE_FILE_NAME.0
        | FILE_NOTIFY_CHANGE_DIR_NAME.0
        | FILE_NOTIFY_CHANGE_SIZE.0
        | FILE_NOTIFY_CHANGE_LAST_WRITE.0
        | FILE_NOTIFY_CHANGE_ATTRIBUTES.0,
);

/// Le dossier ouvert, son verrou et sa lecture recouverte. Tant qu'une lecture est en cours,
/// Windows écrit dans `tampon` et `recouvrement` : `Drop` l'annule et attend sa fin avant que
/// les champs ne soient libérés.
pub(super) struct Lecture {
    /// Le verrou qui laisse renommer les parents (R242), ou le refus de Windows. Déclaré avant
    /// `dossier` : lâché avant que la poignée ne se ferme, il annule sa demande sur une poignée
    /// encore ouverte.
    pub(super) verrou: io::Result<Verrou>,
    /// Après un refus du verrou qui peut ne valoir que cette fois : quand le redemander
    /// ([`relancer_le_verrou`](Self::relancer_le_verrou)) ; plus rien après le dernier délai des
    /// reprises.
    pub(super) relance: Option<Relance>,
    /// Le refus du verrou vaut pour toujours : un volume qui ne le prend pas en charge, ou un partage, qui le refuse par le
    /// code d'un refus passager (documentation de `FSCTL_REQUEST_OPLOCK`).
    pub(super) sans_verrou: bool,
    pub(super) dossier: Poignee,
    pub(super) evenement: Poignee,
    /// Sur le tas, et tenu par un pointeur brut (`Box::leak`, rendu à `Box` dans `Drop`) : son
    /// adresse ne bouge pas avec la `Lecture`, et Windows peut y écrire pendant la lecture sans
    /// qu'aucune référence Rust (ni une `Box`, qui se dit seule à y accéder) ne la vise. On n'y
    /// touche que par ce pointeur. La `Lecture` naît et meurt sur le fil de surveillance.
    recouvrement: NonNull<OVERLAPPED>,
    /// 64 Ko alignés sur 4 octets ; sur le tas, comme le recouvrement.
    tampon: Vec<u32>,
    en_cours: bool,
    avec_sous_dossiers: bool,
    fin: FinDUneLecture,
}

/// Annule la lecture en cours sur cette poignée, et ne revient que quand Windows ne touche plus ni au recouvrement ni au
/// tampon.
pub(super) type FinDUneLecture = unsafe fn(HANDLE, *mut OVERLAPPED);

/// # Safety
///
/// La poignée est ouverte, et le recouvrement est celui de sa lecture en cours.
pub(super) unsafe fn annuler_et_attendre(dossier: HANDLE, recouvrement: *mut OVERLAPPED) {
    let mut octets = 0u32;
    // SAFETY: voir ci-dessus. L'annulation est une demande : l'événement du recouvrement est signalé quand la lecture
    // s'achève, annulée ou non.
    unsafe {
        let _ = CancelIoEx(dossier, Some(recouvrement));
        let _ = GetOverlappedResult(dossier, recouvrement, &mut octets, true);
    }
}

impl Lecture {
    /// Ouvre le dossier en demandant son verrou par le code de contrôle `demande`. Refusé, avec
    /// `repli` ou sur un volume qui ne le prend pas en charge, rouvre le dossier sans lui, comme
    /// avant (les parents restent retenus), et garde le refus ; refusé cette fois sans `repli`,
    /// rend le refus : une poignée qui avait son verrou ne se rouvre pas sans lui, pour ne pas
    /// faire échouer un renommage qui attend (M15, R246), sauf si le volume, revenu, ne le prend
    /// plus en charge. À appeler sur le fil de surveillance : Windows annule la demande du verrou
    /// quand le fil qui l'a faite se termine.
    /// Un refus de cette fois est redemandé plus tard sur la même poignée, aux délais de
    /// ses `reprises`.
    pub(super) fn ouvrir(
        dossier: &Path,
        demande: u32,
        repli: bool,
        reglages: Reglages,
    ) -> io::Result<Self> {
        let chemin = vers_wide(&chemin_etendu(dossier));
        let sur_un_partage = partage_de(dossier).is_some();
        let (dossier, verrou) = match ouvrir_verrouille(&chemin, demande) {
            Ok((dossier, verrou)) => (dossier, Ok(verrou)),
            Err(refus) if repli || non_pris_en_charge(&refus) => {
                (ouvrir_sans_verrou(&chemin)?, Err(refus))
            }
            Err(refus) => return Err(refus),
        };
        let refus = verrou.as_ref().err();
        let sans_verrou = refus.is_some_and(|refus| sur_un_partage || non_pris_en_charge(refus));
        let relance = (refus.is_some() && !sans_verrou)
            .then(|| Relance::apres(0, reglages.reprises))
            .flatten();
        let evenement = nouvel_evenement(true)?;
        Ok(Self {
            recouvrement: NonNull::from(Box::leak(Box::new(OVERLAPPED::default()))),
            tampon: vec![0; MOTS_DU_TAMPON],
            en_cours: false,
            avec_sous_dossiers: reglages.avec_sous_dossiers,
            fin: reglages.fin_d_une_lecture,
            verrou,
            relance,
            sans_verrou,
            dossier,
            evenement,
        })
    }

    /// Le verrou refusé cette fois (pas par un volume qui ne le prend pas en charge) : le
    /// redemande sur la poignée déjà ouverte, sans rien fermer, à l'échéance de sa relance, ou
    /// tout de suite si `maintenant` (au réveil d'une vérification du chemin). Refusé encore, la
    /// relance suivante suit les délais de `reprises` jusqu'au dernier ; refusé par un volume
    /// qui ne le prend pas en charge, plus de relance.
    pub(super) fn relancer_le_verrou(
        &mut self,
        demande: u32,
        reprises: &[Duration],
        maintenant: bool,
    ) {
        let echue = self
            .relance
            .as_ref()
            .is_some_and(|relance| Instant::now() >= relance.quand);
        if self.verrou.is_ok() || self.sans_verrou || !(maintenant || echue) {
            return;
        }
        match Verrou::demander(self.dossier.0, demande) {
            Ok(verrou) => {
                self.verrou = Ok(verrou);
                self.relance = None;
            }
            Err(refus) => {
                if non_pris_en_charge(&refus) {
                    self.ne_plus_demander_le_verrou();
                } else if echue {
                    self.relance = self
                        .relance
                        .take()
                        .and_then(|relance| Relance::apres(relance.suivant, reprises));
                }
                self.verrou = Err(refus);
            }
        }
    }

    pub(super) fn ne_plus_demander_le_verrou(&mut self) {
        self.sans_verrou = true;
        self.relance = None;
    }

    /// Vrai si la lecture en cours a fini : ses changements sont à lire.
    pub(super) fn prete(&self) -> bool {
        // SAFETY: événement valide ; attente nulle.
        self.en_cours && unsafe { WaitForSingleObject(self.evenement.0, 0) } == WAIT_OBJECT_0
    }

    /// Lance la lecture suivante ; sa fin signale `evenement`.
    pub(super) fn armer(&mut self) -> windows::core::Result<()> {
        debug_assert!(!self.en_cours, "une lecture est déjà en cours");
        // SAFETY: aucune lecture en cours : Windows n'écrit pas dans le recouvrement.
        unsafe {
            self.recouvrement.write(OVERLAPPED {
                hEvent: self.evenement.0,
                ..Default::default()
            });
        }
        // SAFETY: événement valide ; aucune lecture en cours ne peut le signaler.
        unsafe { ResetEvent(self.evenement.0) }?;
        // SAFETY: poignée ouverte en mode recouvert ; le tampon (taille passée en octets,
        // aligné sur 4) et le recouvrement sont sur le tas et ne sont libérés qu'après la fin
        // de la lecture (voir `Drop`).
        let lancee = unsafe {
            ReadDirectoryChangesW(
                self.dossier.0,
                self.tampon.as_mut_ptr().cast(),
                (self.tampon.len() * size_of::<u32>()) as u32,
                self.avec_sous_dossiers,
                FILTRE,
                None,
                Some(self.recouvrement.as_ptr()),
                None,
            )
        };
        match lancee {
            // « En attente » n'est pas un échec : la lecture est en cours.
            Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => Err(e),
            _ => {
                self.en_cours = true;
                Ok(())
            }
        }
    }

    /// Résultat de la lecture dont l'événement est signalé : le nombre d'octets rendus.
    fn terminer(&mut self) -> windows::core::Result<usize> {
        let mut octets = 0u32;
        // SAFETY: le recouvrement est celui de la lecture lancée par `armer` ; sans attente.
        let resultat = unsafe {
            GetOverlappedResult(
                self.dossier.0,
                self.recouvrement.as_ptr(),
                &mut octets,
                false,
            )
        };
        match resultat {
            // Encore en cours : le drapeau reste levé pour que `Drop` attende la fin.
            Err(e) if e.code() == ERROR_IO_INCOMPLETE.to_hresult() => Err(e),
            autre => {
                self.en_cours = false;
                autre.map(|()| octets as usize)
            }
        }
    }

    /// Les `longueur` premiers octets du tampon, bornés par sa taille.
    fn octets(&self, longueur: usize) -> &[u8] {
        let longueur = longueur.min(self.tampon.len() * size_of::<u32>());
        // SAFETY: vue en octets du tampon de `u32` (alignement plus faible, longueur bornée) ;
        // aucune lecture n'est en cours quand on le lit.
        unsafe { std::slice::from_raw_parts(self.tampon.as_ptr().cast::<u8>(), longueur) }
    }
}

impl Drop for Lecture {
    fn drop(&mut self) {
        let recouvrement = self.recouvrement.as_ptr();
        if self.en_cours {
            // SAFETY: poignée et recouvrement valides, de la lecture en cours. Sur un partage muet, l'attente peut durer :
            // le fil garde alors le tampon et la poignée, et c'est l'appelant qui renonce à lui (R2224).
            unsafe { (self.fin)(self.dossier.0, recouvrement) };
        }
        // SAFETY: le pointeur vient de `Box::leak` dans `ouvrir`, n'est rendu qu'ici, et plus
        // aucune lecture ne le vise.
        drop(unsafe { Box::from_raw(recouvrement) });
    }
}

/// Ouvre le dossier (`chemin`, terminé par 0) sans verrou : la poignée retient ses parents.
fn ouvrir_sans_verrou(chemin: &[u16]) -> io::Result<Poignee> {
    // SAFETY: `chemin` est terminé par 0 et vit pendant l'appel ; ni attributs de sécurité ni
    // modèle. Le partage complet laisse supprimer et renommer le dossier.
    let poignee = unsafe {
        CreateFileW(
            PCWSTR(chemin.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
            None,
        )
    };
    Ok(Poignee(poignee.map_err(erreur_io)?))
}

/// Quand redemander un verrou refusé cette fois, sur la poignée ouverte.
pub(super) struct Relance {
    /// Le délai des reprises qui suivra celui-ci.
    suivant: usize,
    pub(super) quand: Instant,
}

impl Relance {
    /// La relance au délai `numero` des reprises ; aucune après le dernier.
    fn apres(numero: usize, reprises: &[Duration]) -> Option<Relance> {
        reprises.get(numero).map(|delai| Relance {
            suivant: numero + 1,
            quand: Instant::now() + *delai,
        })
    }
}

/// Traite la lecture terminée et relance la suivante ; `false` si le dossier ne peut plus
/// être suivi (supprimé, devenu inaccessible).
pub(super) fn recevoir(lecture: &mut Lecture, lot: &mut Lot) -> bool {
    match lecture.terminer() {
        // Zéro octet : le tampon a débordé, le détail est perdu.
        Ok(0) => lot.ajouter(Changement::ARelire),
        Ok(octets) => {
            for changement in traduire(lecture.octets(octets)) {
                lot.ajouter(changement);
            }
        }
        Err(e) if e.code() == ERROR_NOTIFY_ENUM_DIR.to_hresult() => {
            lot.ajouter(Changement::ARelire);
        }
        Err(_) => {
            lot.ajouter(Changement::ARelire);
            return false;
        }
    }
    if lecture.armer().is_err() {
        lot.ajouter(Changement::ARelire);
        return false;
    }
    true
}

/// Traduit les `FILE_NOTIFY_INFORMATION` rendus par Windows. Un ancien nom suivi de son
/// nouveau nom donne `Renomme` ; un ancien nom seul devient `Supprime`, un nouveau nom seul
/// `Ajoute`. Le parcours ne sort jamais de `octets`.
pub(super) fn traduire(octets: &[u8]) -> Vec<Changement> {
    let mut changements = Vec::new();
    let mut ancien_nom: Option<OsString> = None;
    let mut debut = 0;
    while let Some((suivant, action, nom)) = lire_entree(octets, debut) {
        if action != FILE_ACTION_RENAMED_NEW_NAME.0
            && let Some(orphelin) = ancien_nom.take()
        {
            changements.push(Changement::Supprime(orphelin));
        }
        match action {
            a if a == FILE_ACTION_ADDED.0 => changements.push(Changement::Ajoute(nom)),
            a if a == FILE_ACTION_REMOVED.0 => changements.push(Changement::Supprime(nom)),
            a if a == FILE_ACTION_MODIFIED.0 => changements.push(Changement::Modifie(nom)),
            a if a == FILE_ACTION_RENAMED_OLD_NAME.0 => ancien_nom = Some(nom),
            a if a == FILE_ACTION_RENAMED_NEW_NAME.0 => {
                changements.push(match ancien_nom.take() {
                    Some(ancien) => Changement::Renomme {
                        ancien,
                        nouveau: nom,
                    },
                    None => Changement::Ajoute(nom),
                });
            }
            _ => {}
        }
        match debut.checked_add(suivant) {
            Some(prochain) if suivant != 0 => debut = prochain,
            _ => break,
        }
    }
    if let Some(orphelin) = ancien_nom {
        changements.push(Changement::Supprime(orphelin));
    }
    changements
}

/// L'entrée qui commence à `debut` : (`NextEntryOffset`, `Action`, nom), ou `None` si elle
/// ne tient pas entière dans `octets`.
fn lire_entree(octets: &[u8], debut: usize) -> Option<(usize, u32, OsString)> {
    let mot = |decalage: usize| -> Option<u32> {
        let ici = debut.checked_add(decalage)?;
        let brut = octets.get(ici..ici.checked_add(4)?)?;
        Some(u32::from_ne_bytes(brut.try_into().ok()?))
    };
    let suivant = mot(0)? as usize;
    let action = mot(4)?;
    let longueur = mot(8)? as usize;
    let nom_debut = debut.checked_add(12)?;
    let brut = octets.get(nom_debut..nom_debut.checked_add(longueur)?)?;
    let unites: Vec<u16> = brut
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&paire| u16::from_ne_bytes(paire))
        .collect();
    let nom = OsString::from_wide(&unites);
    Some((suivant, action, nom))
}
