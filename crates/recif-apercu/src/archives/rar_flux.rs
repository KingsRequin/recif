//! Le contenu d'un RAR, par UnRAR (R1704) : chaque entrée se lit en mode « tester », qui décompresse et vérifie sans rien écrire,
//! et ses octets arrivent par un rappel. Lire se fait dans un processus à part (R1705) : c'est du C++ sur des octets
//! hostiles.
//!
//! Le paquet `unrar` ne donne ni ce mode avec les octets, ni les liens : on parle donc à `unrar_sys`.

use std::any::Any;
use std::ffi::{c_char, c_int, c_uint};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::ptr;

use recif_core::apercu::Jeton;
use recif_core::extraction::{Borne, Mot};
use unrar_sys as sys;

use zeroize::Zeroizing;

use super::EchecDExtraction;
use super::dates::du_filetime;
use super::extraire::{Entete, Genre, Puits, Secret};

/// UnRAR demande s'il peut prendre un dictionnaire de plus de 4 Gio.
const UCM_LARGEDICT: c_uint = 5;
const ERAR_LARGE_DICT: c_int = 25;
/// La taille d'un contenu que l'archive ne connaît pas.
const TAILLE_INCONNUE: u64 = 0x7FFF_FFFF_7FFF_FFFF;
/// Les octets de flux cachés d'une archive, au plus : ils ne servent à rien ici, et le plus courant en fait cent.
const CACHES_MAX: u64 = 1 << 30;
/// `FSREDIR_HARDLINK` et `FSREDIR_FILECOPY` : l'entrée n'a que le nom de celle dont elle a le contenu.
const RENVOIS: [c_uint; 2] = [4, 5];
/// Le chemin d'une entrée, en unités UTF-16, au plus.
const NOM_MAX: usize = 0x1_0000;
/// La première version de compression du format RAR 5, qui reconnaît un mot de passe faux.
const RAR_5: c_uint = 50;

/// `RARHeaderDataEx` de `dll.hpp`, serrée à l'octet comme là-bas : celle d'`unrar_sys` est mal rangée après `file_attr`.
#[repr(C, packed)]
struct EnTete {
    archive: [c_char; 1024],
    archive_w: [u16; 1024],
    nom: [c_char; 1024],
    nom_w: [u16; 1024],
    drapeaux: c_uint,
    rangee: [c_uint; 2],
    /// La taille une fois extraite, son poids faible puis le fort.
    taille: [c_uint; 2],
    systeme: c_uint,
    somme: c_uint,
    date_dos: c_uint,
    version: c_uint,
    methode: c_uint,
    attributs: c_uint,
    commentaire: *mut c_char,
    commentaire_max: c_uint,
    commentaire_taille: c_uint,
    commentaire_etat: c_uint,
    dictionnaire_kio: c_uint,
    genre_de_somme: c_uint,
    empreinte: [c_char; 32],
    /// Le genre du lien ; zéro pour un fichier ou un dossier.
    lien: c_uint,
    cible: *mut u16,
    cible_max: c_uint,
    cible_dossier: c_uint,
    /// La date de Windows, son poids faible puis le fort.
    modifie: [c_uint; 2],
    cree: [c_uint; 2],
    lu: [c_uint; 2],
    archive_long: *mut u16,
    archive_long_max: c_uint,
    nom_long: *mut u16,
    nom_long_max: c_uint,
    reserve: [c_uint; 982],
}

// Celle de `dll.hpp` en 64 bits : une taille fausse ferait écrire UnRAR au-delà.
const _: () = assert!(size_of::<EnTete>() == 10_244);

/// Ce que le rappel partage avec la lecture.
struct Etat<'a> {
    puits: &'a mut dyn Puits,
    jeton: &'a Jeton,
    secret: Option<Zeroizing<Vec<u16>>>,
    /// Le mot de passe a servi.
    secret_donne: bool,
    /// Les octets que l'entrée en cours doit encore donner : au-delà, ce sont ses flux cachés, qu'UnRAR envoie à la suite.
    reste: u64,
    /// Ce que tous les flux cachés de l'archive peuvent encore donner.
    caches: u64,
    arret: Option<EchecDExtraction>,
    panique: Option<Box<dyn Any + Send>>,
}

impl Etat<'_> {
    /// Des octets du contenu, puis `caches` octets de flux cachés.
    fn recevoir(&mut self, contenu: &[u8], caches: u64) -> Result<(), EchecDExtraction> {
        if !contenu.is_empty() {
            self.puits.octets(contenu)?;
        }
        if caches > 0 {
            self.caches = (self.caches.checked_sub(caches)).ok_or(Borne::FluxCaches)?;
            self.puits.jeter(caches)?;
        }
        Ok(())
    }

    /// La réponse à UnRAR : positive pour continuer, -1 pour arrêter.
    fn repondre(&mut self, message: c_uint, p1: sys::LPARAM, p2: sys::LPARAM) -> c_int {
        if self.arret.is_none() && self.jeton.perime() {
            self.arret = Some(EchecDExtraction::Arrete);
        }
        if self.arret.is_some() {
            return -1;
        }
        let refus = match message {
            sys::UCM_PROCESSDATA => {
                let taille = usize::try_from(p2).unwrap_or(0);
                if taille == 0 {
                    return 1;
                }
                // SAFETY: pour ce message, UnRAR donne l'adresse et la taille d'un tampon à lui, qui ne change pas
                // pendant le rappel.
                let octets = unsafe { std::slice::from_raw_parts(p1 as *const u8, taille) };
                let gardes = taille.min(usize::try_from(self.reste).unwrap_or(usize::MAX));
                self.reste -= gardes as u64;
                match self.recevoir(&octets[..gardes], (taille - gardes) as u64) {
                    Ok(()) => return 1,
                    Err(echec) => echec,
                }
            }
            // Le volume suivant est trouvé.
            sys::UCM_CHANGEVOLUMEW | sys::UCM_CHANGEVOLUME if p2 == sys::RAR_VOL_NOTIFY => {
                return 1;
            }
            sys::UCM_CHANGEVOLUMEW => EchecDExtraction::VolumeManquant,
            sys::UCM_NEEDPASSWORDW => {
                let place = usize::try_from(p2).unwrap_or(0);
                match &self.secret {
                    None => EchecDExtraction::MotDePasse(Mot::Absent),
                    // Trop long pour UnRAR, il ne peut pas être le bon.
                    Some(secret) if secret.len() > place => EchecDExtraction::MotDePasse(Mot::Faux),
                    Some(secret) => {
                        // SAFETY: pour ce message, UnRAR donne l'adresse d'un tampon de `p2` unités UTF-16, où le mot
                        // de passe et son zéro final tiennent.
                        unsafe {
                            ptr::copy_nonoverlapping(secret.as_ptr(), p1 as *mut u16, secret.len());
                        }
                        self.secret_donne = true;
                        return 1;
                    }
                }
            }
            UCM_LARGEDICT => EchecDExtraction::TropGros(Borne::Memoire),
            // Les mêmes questions en ANSI, posées après les autres : déjà répondues.
            _ => return -1,
        };
        self.arret = Some(refus);
        -1
    }
}

/// Le rappel d'UnRAR. Une panique s'y arrête : elle ne traverse pas le C++, et reprend dans [`lire`].
extern "C" fn rappel(
    message: sys::UINT,
    etat: sys::LPARAM,
    p1: sys::LPARAM,
    p2: sys::LPARAM,
) -> c_int {
    // SAFETY: `etat` est l'adresse donnée à l'ouverture, valable tant que l'archive est ouverte ; UnRAR n'appelle que pendant
    // un de ses appels, sur le même fil, et `lire` ne tient alors aucune référence à l'état.
    let etat = unsafe { &mut *(etat as *mut Etat<'_>) };
    let reponse = catch_unwind(AssertUnwindSafe(|| etat.repondre(message, p1, p2)));
    reponse.unwrap_or_else(|panique| {
        etat.arret = Some(EchecDExtraction::Abime);
        etat.panique = Some(panique);
        -1
    })
}

/// Une archive ouverte, refermée quoi qu'il arrive.
struct Ouverte(*const sys::Handle);

impl Drop for Ouverte {
    fn drop(&mut self) {
        // SAFETY: la poignée vient de `RAROpenArchiveEx`, et ne se ferme qu'ici.
        unsafe { sys::RARCloseArchive(self.0) };
    }
}

/// L'état, vu par les deux côtés à travers la même adresse : jamais de référence gardée pendant un appel à UnRAR.
struct Partage<'a>(*mut Etat<'a>);

impl<'a> Partage<'a> {
    fn new(etat: Etat<'a>) -> Self {
        Self(Box::into_raw(Box::new(etat)))
    }

    fn etat(&mut self) -> &mut Etat<'a> {
        // SAFETY: l'adresse vient de `Box::into_raw` et vit autant que `self` ; l'emprunt de `self` finit avant
        // l'appel suivant à UnRAR, seul autre à s'en servir.
        unsafe { &mut *self.0 }
    }

    /// Ce que dit le `code` rendu par UnRAR, `version` étant celle de la dernière entrée lue. Relance la panique du rappel.
    fn verifier(&mut self, code: c_int, version: c_uint) -> Result<(), EchecDExtraction> {
        let etat = self.etat();
        if let Some(panique) = etat.panique.take() {
            resume_unwind(panique);
        }
        if let Some(arret) = etat.arret.take() {
            return Err(arret);
        }
        Err(match code {
            sys::ERAR_SUCCESS => return Ok(()),
            sys::ERAR_NO_MEMORY | ERAR_LARGE_DICT => Borne::Memoire.into(),
            sys::ERAR_UNKNOWN_FORMAT => {
                EchecDExtraction::Methode("RAR d'une version à venir".to_owned())
            }
            // Le genre exact est resté dans UnRAR.
            sys::ERAR_EREAD => EchecDExtraction::Disque(io::ErrorKind::Other),
            sys::ERAR_MISSING_PASSWORD => EchecDExtraction::MotDePasse(Mot::Absent),
            sys::ERAR_BAD_PASSWORD => EchecDExtraction::MotDePasse(Mot::Faux),
            // Avant RAR 5, un mot de passe faux ne se distingue pas de données abîmées.
            _ if etat.secret_donne && version < RAR_5 => EchecDExtraction::MotDePasse(Mot::Douteux),
            _ => EchecDExtraction::Abime,
        })
    }
}

impl Drop for Partage<'_> {
    fn drop(&mut self) {
        // SAFETY: l'adresse vient de `Box::into_raw`, et ne se rend qu'ici.
        drop(unsafe { Box::from_raw(self.0) });
    }
}

pub(super) fn lire(
    source: &Path,
    secret: &Secret,
    memoire_kio: u32,
    jeton: &Jeton,
    puits: &mut dyn Puits,
) -> Result<(), EchecDExtraction> {
    let zero = |unites: &mut Vec<u16>| unites.push(0);
    let mut chemin: Vec<u16> = source.as_os_str().encode_wide().collect();
    zero(&mut chemin);
    let secret = secret.lire().map(|secret| {
        // Assez grand d'emblée : rien n'en reste ailleurs.
        let mut unites = Zeroizing::new(Vec::with_capacity(secret.len() + 1));
        unites.extend(secret.encode_utf16());
        zero(&mut unites);
        unites
    });
    // Déclaré avant l'archive : il se libère après elle.
    let mut partage = Partage::new(Etat {
        puits,
        jeton,
        secret,
        secret_donne: false,
        reste: 0,
        caches: CACHES_MAX,
        arret: None,
        panique: None,
    });
    let mut ouverture = sys::OpenArchiveDataEx::new(chemin.as_ptr(), sys::RAR_OM_EXTRACT);
    ouverture.callback = Some(rappel);
    ouverture.user_data = partage.0 as sys::LPARAM;
    // SAFETY: la structure et le chemin, fini par un zéro, vivent le temps de l'appel, qui écrit dans la structure ;
    // l'état vit plus longtemps que l'archive.
    let poignee = unsafe { sys::RAROpenArchiveEx(&raw mut ouverture) };
    // Même en échec, la poignée peut être à fermer.
    let archive = (!poignee.is_null()).then(|| Ouverte(poignee));
    partage.verifier(ouverture.open_result as c_int, 0)?;
    let Some(archive) = archive else {
        return Err(EchecDExtraction::Abime);
    };
    let suite = sys::ROADF_VOLUME | sys::ROADF_NEWNUMBERING;
    if ouverture.flags & (suite | sys::ROADF_FIRSTVOLUME) == suite {
        return Err(EchecDExtraction::VolumeManquant);
    }

    let mut nom = vec![0_u16; NOM_MAX];
    let mut cible = vec![0_u16; NOM_MAX];
    // SAFETY: `EnTete` n'a que des nombres et des adresses, pour qui zéro est une valeur.
    let mut entete: Box<EnTete> = Box::new(unsafe { std::mem::zeroed() });
    loop {
        entete.nom_long = nom.as_mut_ptr();
        entete.nom_long_max = nom.len() as c_uint;
        // UnRAR n'y touche pas pour une entrée sans cible.
        cible[0] = 0;
        entete.cible = cible.as_mut_ptr();
        entete.cible_max = cible.len() as c_uint;
        // SAFETY: l'archive est ouverte ; l'en-tête a la forme de `dll.hpp`, vérifiée à la compilation, et les tampons du nom et
        // de la cible la longueur annoncée.
        let code = unsafe { sys::RARReadHeaderEx(archive.0, (&raw mut *entete).cast()) };
        if code == sys::ERAR_END_ARCHIVE && partage.etat().arret.is_none() {
            return Ok(());
        }
        partage.verifier(code, entete.version)?;
        if entete.drapeaux & sys::RHDF_SPLITBEFORE != 0 {
            return Err(EchecDExtraction::VolumeManquant);
        }
        if entete.dictionnaire_kio > memoire_kio {
            return Err(Borne::Memoire.into());
        }
        let genre = if RENVOIS.contains(&{ entete.lien }) {
            Genre::Copie { de: texte(&cible) }
        } else if entete.lien != 0 {
            Genre::Lien
        } else if entete.drapeaux & sys::RHDF_DIRECTORY != 0 {
            Genre::Dossier
        } else {
            Genre::Fichier
        };
        let taille = soixante_quatre(entete.taille);
        let est_fichier = genre == Genre::Fichier;
        let etat = partage.etat();
        etat.puits.entree(&Entete {
            nom: texte(&nom),
            genre,
            modifie: Some(soixante_quatre(entete.modifie))
                .filter(|&date| date != 0)
                .and_then(du_filetime),
        })?;
        etat.reste = if est_fichier { taille } else { 0 };

        // Un lien ou un dossier aussi, pour passer au suivant.
        // SAFETY: l'archive est ouverte, son en-tête vient d'être lu ; sans destination, `RAR_TEST` n'écrit rien.
        let code =
            unsafe { sys::RARProcessFileW(archive.0, sys::RAR_TEST, ptr::null(), ptr::null()) };
        partage.verifier(code, entete.version)?;
        // Moins d'octets qu'annoncé.
        if partage.etat().reste != 0 && est_fichier && taille != TAILLE_INCONNUE {
            return Err(EchecDExtraction::Abime);
        }
    }
}

/// Le texte d'un tampon, jusqu'à son zéro.
fn texte(unites: &[u16]) -> String {
    let fin = unites.iter().position(|&u| u == 0);
    String::from_utf16_lossy(&unites[..fin.unwrap_or(unites.len())])
}

fn soixante_quatre([faible, fort]: [c_uint; 2]) -> u64 {
    u64::from(fort) << 32 | u64::from(faible)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    use super::*;

    #[derive(Default)]
    struct Bouche {
        octets: u64,
        jetes: u64,
    }

    impl Puits for Bouche {
        fn annoncer(&mut self, _octets: u64) {}
        fn entree(&mut self, _entete: &Entete) -> Result<(), EchecDExtraction> {
            Ok(())
        }
        fn octets(&mut self, octets: &[u8]) -> Result<(), EchecDExtraction> {
            self.octets += octets.len() as u64;
            Ok(())
        }
        fn jeter(&mut self, octets: u64) -> Result<(), EchecDExtraction> {
            self.jetes += octets;
            Ok(())
        }
        fn fin_incertaine(&mut self) {}
    }

    /// Les flux cachés d'un fichier arrivent après son contenu : ils se comptent, et s'arrêtent. Aucun RAR d'essai n'en a.
    #[test]
    fn des_flux_caches_sans_fin_s_arretent() {
        let mut bouche = Bouche::default();
        let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
        let mut etat = Etat {
            puits: &mut bouche,
            jeton: &jeton,
            secret: None,
            secret_donne: false,
            reste: 10,
            caches: 100,
            arret: None,
            panique: None,
        };
        let morceau = [0_u8; 40];
        let mut donner = || {
            let adresse = morceau.as_ptr() as sys::LPARAM;
            etat.repondre(sys::UCM_PROCESSDATA, adresse, 40)
        };
        assert_eq!([donner(), donner(), donner()], [1, 1, -1]);
        assert_eq!(etat.arret, Some(Borne::FluxCaches.into()));
        assert_eq!((bouche.octets, bouche.jetes), (10, 70));
    }
}
