//! Le chemin réel du dossier surveillé, lu sur sa poignée (`GetFinalPathNameByHandleW`) : à
//! l'ouverture, à la fin de chaque salve et à la demande.
//!
//! Windows l'écrit de deux façons : avec son volume (`C:\…`), le chemin qu'on suit et qu'on
//! montre, et depuis la racine de son volume (`\…`), la seule écriture qui situe la corbeille
//! d'un volume monté dans un dossier (R237). Les noms se lisent normalisés (noms longs, casse
//! du disque), sinon tels qu'ouverts : un partage, ou un parent qu'on n'a pas le droit de lire,
//! refusent parfois la normalisation (R238).

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf, Prefix};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_NAME_NORMALIZED, FILE_NAME_OPENED,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_DOS,
    VOLUME_NAME_NONE,
};
use windows::core::PCWSTR;

use recif_core::chemin::memes_composants;

use super::controle::Controle;
use super::identite::{en_suppression, identite};
use super::lecture::Lecture;
use super::lot::Lot;
use super::{Changement, Poignee, SuiviDuChemin};
use crate::erreurs::{dit_introuvable, erreur_io};
use crate::liste::{chemin_etendu, sans_prefixe_etendu, vers_wide};

/// L'écriture d'un chemin lu sur une poignée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Ecriture {
    /// Avec son volume (`VOLUME_NAME_DOS`), sans préfixe `\\?\` : `C:\…`, `\\serveur\partage\…`,
    /// ou `C:\Montages\Sauvegarde\…` pour un volume sans lettre monté dans un dossier.
    AvecVolume,
    /// Depuis la racine de son volume (`VOLUME_NAME_NONE`) : `\Users\…`.
    DepuisLaRacine,
}

/// Les noms d'un chemin lu sur une poignée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Noms {
    /// Normalisés (`FILE_NAME_NORMALIZED`) : noms longs, casse du disque.
    Normalises,
    /// Tels qu'ouverts (`FILE_NAME_OPENED`) : le repli quand la normalisation échoue.
    CommeOuverts,
}

/// Le chemin du dossier ouvert sur `poignee`, dans l'écriture et avec les noms demandés, sans
/// préfixe `\\?\` d'un disque ou d'un partage. `None` si Windows ne le rend pas.
pub(super) fn lire_sur(poignee: HANDLE, noms: Noms, ecriture: Ecriture) -> Option<PathBuf> {
    let noms = match noms {
        Noms::Normalises => FILE_NAME_NORMALIZED,
        Noms::CommeOuverts => FILE_NAME_OPENED,
    };
    let volume = match ecriture {
        Ecriture::AvecVolume => VOLUME_NAME_DOS,
        Ecriture::DepuisLaRacine => VOLUME_NAME_NONE,
    };
    let drapeaux = GETFINALPATHNAMEBYHANDLE_FLAGS(noms.0 | volume.0);
    let mut tampon = vec![0u16; 512];
    // Trop court, Windows rend la taille qu'il faut (zéro final compris) : un second essai
    // suffit, sauf si le dossier est renommé entre les deux.
    for _ in 0..3 {
        // SAFETY: poignée ouverte ; Windows n'écrit pas au-delà de la longueur du tampon.
        let rendu = unsafe { GetFinalPathNameByHandleW(poignee, &mut tampon, drapeaux) } as usize;
        if rendu == 0 {
            return None;
        }
        if rendu < tampon.len() {
            tampon.truncate(rendu);
            return Some(OsString::from_wide(&sans_prefixe_etendu(&tampon)).into());
        }
        tampon.resize(rendu, 0);
    }
    None
}

/// Ce fichier ouvert est sur un disque de ce PC, et non sur un partage, même ouvert par une lettre ; faux au moindre doute.
pub(crate) fn sur_ce_pc(poignee: HANDLE) -> bool {
    let reel = lire_sur(poignee, Noms::CommeOuverts, Ecriture::AvecVolume);
    let debut = reel.as_deref().and_then(|c| c.components().next());
    matches!(debut, Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
}

/// Vrai si `chemin` mène encore au dossier ouvert sur `poignee` ; faux s'il n'existe plus ou
/// mène ailleurs ; `None` quand on ne peut pas le dire (accès refusé, partage qui ne répond
/// pas, identité illisible).
fn mene_au_dossier(chemin: &Path, poignee: HANDLE) -> Option<bool> {
    let large = vers_wide(&chemin_etendu(chemin));
    // SAFETY: `large` est terminé par 0 et vit pendant l'appel. Les attributs seuls, et le
    // partage complet : cette poignée ne gêne rien, sauf le renommage d'un parent le temps de
    // la lire (R232).
    let ouverte = unsafe {
        CreateFileW(
            PCWSTR(large.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let autre = match ouverte {
        Ok(p) => Poignee(p),
        Err(e) => return dit_introuvable(&erreur_io(e)).then_some(false),
    };
    Some(identite(autre.0)? == identite(poignee)?)
}

/// Le dernier chemin lu, dans l'écriture que Windows rend pour ce dossier.
#[derive(Debug)]
enum Suivi {
    /// Avec son volume : déplacements et corbeille suivis.
    Complet { noms: Noms, reel: PathBuf },
    /// Depuis la racine seulement : la corbeille seule.
    CorbeilleSeule { noms: Noms, relatif: PathBuf },
    /// Rien ne se lit.
    Aucun,
}

/// Ce qu'une relecture du chemin a trouvé.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Constat {
    /// Rien qui change ce que voit l'appli.
    Rien,
    /// Le nouveau chemin réel, avec son volume.
    Deplace(PathBuf),
    /// Le dossier est dans la corbeille, ou supprimé pour de bon : supprimé pour Récif (R230).
    Corbeille,
}

/// Ce que le fil sait du chemin du dossier.
pub(super) struct Chemin {
    /// Où rouvrir le dossier après un retrait ou un démontage : le chemin donné, puis le
    /// dernier chemin réel lu après un déplacement.
    pub(super) a_rouvrir: PathBuf,
    suivi: Suivi,
    /// Dit si un chemin, écrit depuis la racine de son volume, est dans la corbeille.
    corbeille: fn(&Path) -> bool,
}

impl Chemin {
    /// Ce que `lire` rend du dossier donné par `a_rouvrir` : son chemin avec son volume si
    /// Windows le lit, sinon depuis la racine (la corbeille seule) ; normalisé si possible,
    /// sinon tel qu'ouvert, et toujours relu de la même façon ensuite.
    pub(super) fn nouveau(
        a_rouvrir: PathBuf,
        corbeille: fn(&Path) -> bool,
        lire: impl Fn(Noms, Ecriture) -> Option<PathBuf>,
    ) -> Chemin {
        let premiere = |ecriture| {
            [Noms::Normalises, Noms::CommeOuverts]
                .into_iter()
                .find_map(|noms| lire(noms, ecriture).map(|chemin| (noms, chemin)))
        };
        let suivi = if let Some((noms, reel)) = premiere(Ecriture::AvecVolume) {
            Suivi::Complet { noms, reel }
        } else if let Some((noms, relatif)) = premiere(Ecriture::DepuisLaRacine) {
            Suivi::CorbeilleSeule { noms, relatif }
        } else {
            Suivi::Aucun
        };
        Chemin {
            a_rouvrir,
            suivi,
            corbeille,
        }
    }

    /// Le chemin réel avec son volume, s'il se lit.
    pub(super) fn reel(&self) -> Option<&Path> {
        match &self.suivi {
            Suivi::Complet { reel, .. } => Some(reel),
            Suivi::CorbeilleSeule { .. } | Suivi::Aucun => None,
        }
    }

    /// Ce qui est suivi du chemin.
    pub(super) fn suivi(&self) -> SuiviDuChemin {
        match self.suivi {
            Suivi::Complet { .. } => SuiviDuChemin::Complet,
            Suivi::CorbeilleSeule { .. } => SuiviDuChemin::CorbeilleSeule,
            Suivi::Aucun => SuiviDuChemin::Aucun,
        }
    }

    /// Relit le chemin par `lire` et dit ce qui a changé ; un nouveau chemin réel devient celui
    /// à rouvrir. Comparaison exacte : un changement de casse seule est un déplacement (R231).
    /// La corbeille se reconnaît sur le chemin depuis la racine, lu seulement quand le chemin a
    /// changé (R237).
    pub(super) fn constater(
        &mut self,
        lire: impl Fn(Noms, Ecriture) -> Option<PathBuf>,
    ) -> Constat {
        match &mut self.suivi {
            Suivi::Complet { noms, reel } => {
                let Some(actuel) = lire(*noms, Ecriture::AvecVolume) else {
                    return Constat::Rien;
                };
                if actuel == *reel {
                    return Constat::Rien;
                }
                // Illisible depuis la racine (rare, puisque le chemin avec son volume se lit) :
                // un déplacement, que la relecture du dossier confirmera.
                if lire(*noms, Ecriture::DepuisLaRacine).is_some_and(|r| (self.corbeille)(&r)) {
                    return Constat::Corbeille;
                }
                self.a_rouvrir.clone_from(&actuel);
                reel.clone_from(&actuel);
                Constat::Deplace(actuel)
            }
            Suivi::CorbeilleSeule { noms, relatif } => {
                let Some(actuel) = lire(*noms, Ecriture::DepuisLaRacine) else {
                    return Constat::Rien;
                };
                if actuel == *relatif {
                    Constat::Rien
                } else if (self.corbeille)(&actuel) {
                    Constat::Corbeille
                } else {
                    // Déplacé sur son volume : ce chemin ne se montre pas (R237).
                    *relatif = actuel;
                    Constat::Rien
                }
            }
            Suivi::Aucun => Constat::Rien,
        }
    }

    /// [`constater`](Self::constater) sur le dossier ouvert. Supprimé, il n'attend que la fermeture de ses poignées dans
    /// `\$Extend\$Deleted` : comme à la corbeille. Cela se demande une fois le chemin lu, sinon il pourrait partir entre les deux.
    pub(super) fn constater_sur(&mut self, poignee: HANDLE) -> Constat {
        match self.constater(|noms, ecriture| lire_sur(poignee, noms, ecriture)) {
            Constat::Deplace(_) if en_suppression(poignee) == Some(true) => Constat::Corbeille,
            constat => constat,
        }
    }

    /// Relit le chemin réel sur la poignée. Changé, il part dans le lot (`Deplace`) ; dans la
    /// corbeille, le dossier est supprimé pour Récif (R230) : tout relire, et la poignée est
    /// rendue (le fil s'arrête après le rappel). Vrai si le lot a reçu quelque chose.
    pub(super) fn relire(
        &mut self,
        lecture: &mut Option<Lecture>,
        controle: &Controle,
        lot: &mut Lot,
    ) -> bool {
        let Some(poignee) = lecture.as_ref().map(|l| l.dossier.0) else {
            return false;
        };
        match self.constater_sur(poignee) {
            Constat::Rien => false,
            Constat::Deplace(actuel) => {
                lot.ajouter(Changement::Deplace(actuel));
                true
            }
            Constat::Corbeille => {
                *lecture = None;
                controle.marquer(false);
                lot.ajouter(Changement::ARelire);
                true
            }
        }
    }

    /// [`relire`](Self::relire), puis, si rien n'a bougé et que le chemin donné n'est pas le
    /// chemin réel (une jonction, un dossier de montage, un lecteur réseau ou `subst`), vérifie
    /// qu'il mène encore au dossier : renommé ou réaffecté par un autre programme, il n'y mène
    /// plus, et le chemin réel, inchangé, part dans le lot (R239). Seulement à la demande : il
    /// faut ouvrir le chemin donné. Vrai si le lot a reçu quelque chose.
    pub(super) fn verifier(
        &mut self,
        lecture: &mut Option<Lecture>,
        controle: &Controle,
        lot: &mut Lot,
    ) -> bool {
        if self.relire(lecture, controle, lot) {
            return true;
        }
        let Some(l) = lecture.as_ref().filter(|_| self.passe_par_un_autre()) else {
            return false;
        };
        mene_au_dossier(&self.a_rouvrir, l.dossier.0) == Some(false) && self.quitter(lot)
    }

    /// Vrai si le chemin donné n'est pas le chemin réel.
    fn passe_par_un_autre(&self) -> bool {
        (self.reel()).is_some_and(|reel| !memes_composants(&self.a_rouvrir, reel))
    }

    /// Le chemin donné ne mène plus au dossier : le chemin réel, qui n'a pas bougé, part dans le lot et se
    /// rouvrira. Faux si le chemin donné était déjà lui.
    pub(super) fn quitter(&mut self, lot: &mut Lot) -> bool {
        let Some(reel) = (self.reel().map(Path::to_path_buf)).filter(|_| self.passe_par_un_autre())
        else {
            return false;
        };
        self.a_rouvrir.clone_from(&reel);
        lot.ajouter(Changement::Deplace(reel));
        true
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    use recif_core::corbeille::dans_la_corbeille;

    use super::*;
    use crate::essais::nom_long;

    /// Un disque d'essai : ce que chaque lecture rend, changé entre deux relectures.
    #[derive(Default)]
    struct Disque(RefCell<HashMap<(Noms, Ecriture), PathBuf>>);

    impl Disque {
        fn poser(&self, noms: Noms, ecriture: Ecriture, chemin: Option<&str>) {
            let mut lectures = self.0.borrow_mut();
            match chemin {
                Some(c) => lectures.insert((noms, ecriture), PathBuf::from(c)),
                None => lectures.remove(&(noms, ecriture)),
            };
        }

        /// Les deux écritures, normalisées seulement.
        fn normalise(&self, avec_volume: Option<&str>, depuis_la_racine: Option<&str>) {
            self.poser(Noms::Normalises, Ecriture::AvecVolume, avec_volume);
            self.poser(Noms::Normalises, Ecriture::DepuisLaRacine, depuis_la_racine);
        }

        fn lire(&self, noms: Noms, ecriture: Ecriture) -> Option<PathBuf> {
            self.0.borrow().get(&(noms, ecriture)).cloned()
        }
    }

    fn chemin_sur(disque: &Disque) -> Chemin {
        Chemin::nouveau(PathBuf::from(r"C:\donné"), dans_la_corbeille, |n, e| {
            disque.lire(n, e)
        })
    }

    /// Supprimé sous une poignée ouverte, un dossier attend sa fermeture dans `\$Extend\$Deleted` : ce n'est pas un déplacement.
    #[test]
    fn un_dossier_supprime_ne_se_dit_pas_deplace() {
        let tmp = tempfile::tempdir().unwrap();
        let dossier = tmp.path().join("a");
        fs::create_dir(&dossier).unwrap();
        let ouvert = crate::surveillance::identite::ouvrir(&dossier).unwrap();
        let poignee = HANDLE(ouvert.as_raw_handle());
        let mut chemin = Chemin::nouveau(dossier.clone(), dans_la_corbeille, |n, e| {
            lire_sur(poignee, n, e)
        });
        assert_eq!(chemin.constater_sur(poignee), Constat::Rien);
        fs::remove_dir(&dossier).unwrap();
        assert_eq!(chemin.constater_sur(poignee), Constat::Corbeille);
    }

    #[test]
    fn la_corbeille_d_un_volume_monte_dans_un_dossier() {
        // Ce que rend Windows pour un volume sans lettre monté dans `C:\Montages\Sauvegarde`.
        let disque = Disque::default();
        disque.normalise(Some(r"C:\Montages\Sauvegarde\a"), Some(r"\a"));
        let mut chemin = chemin_sur(&disque);
        assert_eq!(chemin.suivi(), SuiviDuChemin::Complet);
        assert_eq!(chemin.reel(), Some(Path::new(r"C:\Montages\Sauvegarde\a")));
        disque.normalise(
            Some(r"C:\Montages\Sauvegarde\$Recycle.Bin\S-1-5-21-1\$R0A1B2C"),
            Some(r"\$Recycle.Bin\S-1-5-21-1\$R0A1B2C"),
        );
        assert_eq!(
            chemin.constater(|n, e| disque.lire(n, e)),
            Constat::Corbeille
        );
    }

    #[test]
    fn un_deplacement_sur_un_volume_monte_dans_un_dossier() {
        let disque = Disque::default();
        disque.normalise(Some(r"C:\Montages\Sauvegarde\a"), Some(r"\a"));
        let mut chemin = chemin_sur(&disque);
        let lire = |n, e| disque.lire(n, e);
        assert_eq!(chemin.constater(lire), Constat::Rien, "rien n'a bougé");
        // Un dossier `$Recycle.Bin` plus bas que la racine du volume n'est pas la corbeille.
        disque.normalise(
            Some(r"C:\Montages\Sauvegarde\b\$Recycle.Bin\a"),
            Some(r"\b\$Recycle.Bin\a"),
        );
        let deplace = r"C:\Montages\Sauvegarde\b\$Recycle.Bin\a";
        assert_eq!(chemin.constater(lire), Constat::Deplace(deplace.into()));
        assert_eq!(chemin.a_rouvrir, Path::new(deplace));
        assert_eq!(chemin.reel(), Some(Path::new(deplace)));
        assert_eq!(chemin.constater(lire), Constat::Rien, "dit une seule fois");
        // Illisible depuis la racine : un déplacement.
        disque.normalise(Some(r"C:\Montages\Sauvegarde\c"), None);
        assert_eq!(
            chemin.constater(lire),
            Constat::Deplace(r"C:\Montages\Sauvegarde\c".into())
        );
    }

    #[test]
    fn sans_chemin_avec_volume_la_corbeille_seule_est_suivie() {
        let disque = Disque::default();
        disque.normalise(None, Some(r"\a"));
        let mut chemin = chemin_sur(&disque);
        let lire = |n, e| disque.lire(n, e);
        assert_eq!(chemin.suivi(), SuiviDuChemin::CorbeilleSeule);
        assert_eq!(chemin.reel(), None);
        // Un déplacement ne se dit pas : ce chemin ne se montre pas.
        disque.normalise(None, Some(r"\b"));
        assert_eq!(chemin.constater(lire), Constat::Rien);
        assert_eq!(chemin.a_rouvrir, Path::new(r"C:\donné"));
        disque.normalise(None, Some(r"\$Recycle.Bin\S-1-5-21-1\$R0A1B2C"));
        assert_eq!(chemin.constater(lire), Constat::Corbeille);
    }

    #[test]
    fn sans_noms_normalises_les_noms_tels_qu_ouverts() {
        let disque = Disque::default();
        disque.poser(Noms::CommeOuverts, Ecriture::AvecVolume, Some(r"\\srv\p\a"));
        disque.poser(Noms::CommeOuverts, Ecriture::DepuisLaRacine, Some(r"\a"));
        let mut chemin = chemin_sur(&disque);
        assert_eq!(chemin.suivi(), SuiviDuChemin::Complet);
        assert_eq!(chemin.reel(), Some(Path::new(r"\\srv\p\a")));
        // Relu tel qu'ouvert : une normalisation revenue ne passe pas pour un déplacement.
        disque.normalise(Some(r"\\SRV\p\A"), Some(r"\A"));
        assert_eq!(chemin.constater(|n, e| disque.lire(n, e)), Constat::Rien);
        disque.poser(Noms::CommeOuverts, Ecriture::AvecVolume, Some(r"\\srv\p\b"));
        assert_eq!(
            chemin.constater(|n, e| disque.lire(n, e)),
            Constat::Deplace(r"\\srv\p\b".into())
        );
    }

    #[test]
    fn rien_ne_se_lit_rien_n_est_suivi() {
        let disque = Disque::default();
        let mut chemin = chemin_sur(&disque);
        assert_eq!(chemin.suivi(), SuiviDuChemin::Aucun);
        assert_eq!(chemin.reel(), None);
        disque.normalise(Some(r"C:\b"), Some(r"\$Recycle.Bin\S-1\$R1"));
        assert_eq!(chemin.constater(|n, e| disque.lire(n, e)), Constat::Rien);
    }

    #[test]
    fn les_deux_ecritures_d_un_vrai_dossier() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a");
        fs::create_dir(&a).unwrap();
        let ouvert = fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(&a)
            .unwrap();
        let poignee = HANDLE(ouvert.as_raw_handle());
        let reel = nom_long(&a);
        let avec_volume = lire_sur(poignee, Noms::Normalises, Ecriture::AvecVolume);
        assert_eq!(avec_volume.as_deref(), Some(reel.as_path()));
        // Depuis la racine : le même chemin, sans son disque.
        let racine = lire_sur(poignee, Noms::Normalises, Ecriture::DepuisLaRacine).unwrap();
        let disque = reel.components().next().unwrap().as_os_str();
        assert_eq!(Path::new(disque).join(&racine), reel);
        assert_eq!(
            racine.components().next(),
            Some(std::path::Component::RootDir),
            "{racine:?}"
        );
        assert!(lire_sur(poignee, Noms::CommeOuverts, Ecriture::AvecVolume).is_some());
        // Le dossier lui-même mène à sa poignée ; un autre non, un absent non plus.
        assert_eq!(mene_au_dossier(&a, poignee), Some(true));
        assert_eq!(mene_au_dossier(tmp.path(), poignee), Some(false));
        assert_eq!(
            mene_au_dossier(&tmp.path().join("absent"), poignee),
            Some(false)
        );
    }
}
