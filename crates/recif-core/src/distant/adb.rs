//! Les messages du serveur adb de ce PC (R2208) : les écrire et les lire, sans rien ouvrir.
//!
//! Une prise commence en texte : quatre chiffres hexadécimaux, un service, puis `OKAY`, ou `FAIL` et une phrase. Après
//! `host:transport:…` et `sync:`, c'est le téléphone qui répond, en binaire, petit boutiste. Tout ce qui vient de lui est
//! hostile ; ses phrases ne servent qu'à reconnaître une cause, et ne se gardent pas.

use std::fmt;

use super::commande::Commande;
use super::sftp::Attributs;
use super::{CheminDistant, Etat, Panne, Serie};

/// Le plus long chemin que le téléphone accepte de lire, en octets.
pub const CHEMIN_MAX: usize = 1024;

/// Le plus long bloc d'un fichier.
pub const BLOC_MAX: usize = 64 << 10;

/// Le plus long nom qui se prenne : 255 signes d'une carte mémoire en font 765 octets.
pub const NOM_MAX: usize = 1024;

/// Où mène un clic sur un téléphone.
pub const DEPART: &str = "/sdcard";

/// Ce que le serveur adb répond d'abord, puis ce qui commence chaque réponse de `sync:`.
pub mod marque {
    pub const OUI: [u8; 4] = *b"OKAY";
    pub const NON: [u8; 4] = *b"FAIL";
    pub const ELEMENT: [u8; 4] = *b"DNT2";
    pub const DONNEES: [u8; 4] = *b"DATA";
    pub const FIN: [u8; 4] = *b"DONE";
}

/// Une demande au serveur adb.
pub fn service(nom: impl AsRef<[u8]>) -> Vec<u8> {
    let nom = nom.as_ref();
    [format!("{:04x}", nom.len()).as_bytes(), nom].concat()
}

/// Le service qui lance une commande, et qui dit comment elle finit.
pub fn commander(commande: &Commande) -> Vec<u8> {
    [b"shell,v2,raw:", &commande.ligne()[..]].concat()
}

/// Ce que porte chaque morceau de la réponse à [`commander`], après son genre et sa longueur.
pub mod flux {
    pub const SORTIE: u8 = 1;
    pub const ERREURS: u8 = 2;
    /// Le code de fin, sur un octet ; zéro : la commande a bien fini.
    pub const FIN: u8 = 3;
}

/// La longueur du texte qui suit ces quatre chiffres.
pub fn longueur(chiffres: [u8; 4]) -> Option<usize> {
    let texte = str::from_utf8(&chiffres).ok()?;
    let hexa = texte.bytes().all(|octet| octet.is_ascii_hexdigit());
    hexa.then(|| usize::from_str_radix(texte, 16).ok())?
}

/// Un téléphone, tel que `host:devices-l` le dit.
#[derive(Clone, PartialEq, Eq)]
pub struct Joint {
    pub serie: Serie,
    pub modele: Option<String>,
    /// Le numéro que le serveur donne à cette liaison.
    pub transport: Option<u64>,
    /// Pourquoi il n'est pas prêt.
    pub panne: Option<Panne>,
}

/// Sans son nom, comme [`Serie`].
impl fmt::Debug for Joint {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Joint({:?})", self.panne)
    }
}

/// Les téléphones de `host:devices-l`, un par ligne.
pub fn appareils(texte: &str) -> Vec<Joint> {
    texte.lines().filter_map(joint).collect()
}

/// Un numéro de série peut porter des espaces, et ce qui le suit n'en a jamais : une ligne se lit donc depuis sa fin,
/// jusqu'au premier mot sans « : », qui est son état, ou le chemin d'un câble, juste après un état connu.
fn joint(ligne: &str) -> Option<Joint> {
    let mut reste = ligne.trim_end();
    let (mut modele, mut transport) = (None, None);
    loop {
        let (avant, mot) = reste.rsplit_once(' ')?;
        reste = avant.trim_end();
        let Some((nom, valeur)) = mot.split_once(':') else {
            let mut mot = mot;
            // Une seule espace les sépare : un numéro de série, lui, est suivi d'une colonne.
            if panne_de_l_etat(mot).is_none()
                && let Some((serie, etat)) = avant.rsplit_once(' ')
                && panne_de_l_etat(etat).is_some()
            {
                (reste, mot) = (serie.trim_end(), etat);
            }
            return Some(Joint {
                serie: Serie::new(reste)?,
                modele,
                transport,
                panne: panne_de_l_etat(mot).or_else(|| {
                    // Sans numéro de transport, rien ne dit que ce soit un téléphone.
                    transport.map(|_| Some(Panne::ConnexionEchouee))
                })?,
            });
        };
        match nom {
            // Le serveur y met « _ » à la place de tout ce qui n'est ni lettre, ni chiffre.
            "model" => modele = Some(valeur.replace('_', " ")),
            "transport_id" => transport = valeur.parse().ok(),
            _ => {}
        }
    }
}

/// Pourquoi un téléphone dans cet état n'est pas prêt ; `None` si le mot n'est pas un état connu.
fn panne_de_l_etat(mot: &str) -> Option<Option<Panne>> {
    match mot {
        "device" => Some(None),
        "unauthorized" => Some(Some(Panne::NonAutorise)),
        "offline" => Some(Some(Panne::HorsLigne)),
        // Il est là, pas prêt, et rien ne dit ce qu'il faudrait faire.
        "connecting" | "authorizing" | "bootloader" | "host" | "recovery" | "rescue"
        | "sideload" | "detached" | "unknown" => Some(Some(Panne::ConnexionEchouee)),
        _ => None,
    }
}

/// Par où un téléphone est joint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liaison {
    Cable,
    Reseau,
}

/// Les liaisons que dit `host:track-devices-proto-text`, chacune sous son numéro de transport.
pub fn liaisons(texte: &str) -> Vec<(u64, Liaison)> {
    let mut toutes = Vec::new();
    let mut liaison = None;
    // Un champ par ligne : dans un texte, une fin de ligne s'écrit `\n`.
    for ligne in texte.lines() {
        match ligne.trim().split_once(": ") {
            None => liaison = None,
            Some(("connection_type", "USB")) => liaison = Some(Liaison::Cable),
            Some(("connection_type", "SOCKET")) => liaison = Some(Liaison::Reseau),
            Some(("transport_id", numero)) => toutes.extend(numero.parse().ok().zip(liaison)),
            Some(_) => {}
        }
    }
    toutes
}

/// Demande au téléphone sa [`Presentation`].
pub const SE_PRESENTER: &str =
    "exec:getprop ro.product.marketname; cat /proc/sys/kernel/random/boot_id";

/// Ce qu'un téléphone dit de lui.
#[derive(Default)]
pub struct Presentation {
    /// Celui que son fabricant lui donne.
    pub nom: Option<String>,
    /// Le numéro que Linux tire à chaque démarrage : deux liaisons qui le partagent mènent au même téléphone.
    pub demarrage: Option<String>,
}

/// Sans rien de lui.
impl fmt::Debug for Presentation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Presentation")
    }
}

/// La réponse à [`SE_PRESENTER`] : une ligne pour chaque chose, vide ou absente s'il ne la dit pas.
pub fn presentation(octets: &[u8]) -> Presentation {
    let texte = String::from_utf8_lossy(octets);
    let mut lignes = texte.lines().map(str::trim);
    let nom = lignes.next().filter(|nom| !nom.is_empty());
    let demarrage = lignes.next().filter(|ligne| est_un_uuid(ligne));
    Presentation {
        nom: nom.map(str::to_owned),
        demarrage: demarrage.map(str::to_owned),
    }
}

/// Et non la phrase d'une erreur.
fn est_un_uuid(texte: &str) -> bool {
    let groupes = texte.split('-');
    groupes.clone().map(str::len).eq([8, 4, 4, 4, 12])
        && groupes
            .flat_map(str::bytes)
            .all(|octet| octet.is_ascii_hexdigit())
}

/// Pourquoi le serveur adb refuse un service, d'après sa phrase ; une phrase inconnue n'accuse personne.
pub fn refus(phrase: &[u8]) -> Panne {
    let phrase = String::from_utf8_lossy(phrase);
    if phrase.starts_with("device '") && phrase.ends_with("' not found") {
        Panne::TelephoneParti
    } else if phrase == "no devices/emulators found" {
        Panne::AucunAppareil
    } else if phrase.starts_with("device unauthorized") {
        Panne::NonAutorise
    } else if phrase.starts_with("device offline") {
        Panne::HorsLigne
    } else {
        Panne::ConnexionEchouee
    }
}

/// Vrai si un téléphone qui annonce ces fonctions dit des tailles et des dates justes (R2209).
pub fn dit_les_grandes_tailles(fonctions: &str) -> bool {
    let dites: Vec<_> = fonctions.split(',').collect();
    ["ls_v2", "stat_v2"].iter().all(|f| dites.contains(f))
}

/// Vrai si le téléphone sait dire comment finit une commande : sans cela, il ne se change rien chez lui.
pub fn dit_la_fin_d_une_commande(fonctions: &str) -> bool {
    fonctions.split(',').any(|f| f == "shell_v2")
}

/// Ce qui se demande dans `sync:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Geste {
    Lister,
    /// L'état de l'élément lui-même, même d'un lien.
    Etat,
    /// L'état de ce à quoi il mène.
    EtatSuivi,
    Lire,
}

impl Geste {
    /// Ce qui commence la demande ; et sa réponse, pour un état.
    pub fn marque(self) -> [u8; 4] {
        *match self {
            Self::Lister => b"LIS2",
            Self::Etat => b"LST2",
            Self::EtatSuivi => b"STA2",
            Self::Lire => b"RECV",
        }
    }
}

/// La demande de ce geste ; un chemin trop long ne part pas.
pub fn demande(geste: Geste, chemin: &CheminDistant) -> Result<Vec<u8>, Panne> {
    let octets = chemin.octets();
    if octets.len() > CHEMIN_MAX {
        return Err(Panne::CheminTropLong);
    }
    let longueur = octets.len() as u32;
    Ok([&geste.marque()[..], &longueur.to_le_bytes(), octets].concat())
}

/// Annonce un fichier à écrire, avec ses droits. Le téléphone efface d'abord ce qui porte ce nom : l'appelant n'en donne donc
/// jamais un autre que celui d'un provisoire absent (R2210).
pub fn envoi(chemin: &CheminDistant, droits: u32) -> Result<Vec<u8>, Panne> {
    if !chemin.est_provisoire() {
        return Err(Panne::Interne);
    }
    // Le genre d'un fichier ordinaire : sans lui, ce pourrait être un lien.
    let mode = format!(",{}", 0o100_000 | (droits & 0o777));
    let octets = [chemin.octets(), mode.as_bytes()].concat();
    match octets.len() <= CHEMIN_MAX {
        true => Ok([&b"SEND"[..], &(octets.len() as u32).to_le_bytes(), &octets].concat()),
        false => Err(Panne::CheminTropLong),
    }
}

/// Un morceau du fichier annoncé, [`BLOC_MAX`] octets au plus.
pub fn bloc(octets: &[u8]) -> Vec<u8> {
    [
        &marque::DONNEES[..],
        &(octets.len() as u32).to_le_bytes(),
        octets,
    ]
    .concat()
}

/// La fin du fichier annoncé, et sa date en secondes Unix.
pub fn fin_d_envoi(modifie: u32) -> Vec<u8> {
    [marque::FIN, modifie.to_le_bytes()].concat()
}

/// La taille d'un état, après sa marque. Celui d'un élément de liste est suivi de la longueur de son nom.
pub const ETAT: usize = 68;

/// Ce que dit un état : celui de l'élément, ou pourquoi il n'y en a pas.
pub fn etat(octets: &[u8; ETAT]) -> Result<Etat, Panne> {
    fn a<const N: usize>(octets: &[u8; ETAT], place: usize) -> [u8; N] {
        std::array::from_fn(|i| octets[place + i])
    }
    let nombre = |place| u32::from_le_bytes(a(octets, place));
    // L'erreur, deux numéros de disque, le mode, les noms, le compte et le groupe, la taille, puis trois dates.
    match nombre(0) {
        0 => {}
        erreur => return Err(panne(erreur)),
    }
    let attributs = Attributs {
        mode: Some(nombre(20)),
        proprietaires: Some((nombre(28), nombre(32))),
        ..Attributs::default()
    };
    Ok(Etat {
        taille: u64::from_le_bytes(a(octets, 36)),
        modifie: Some(i64::from_le_bytes(a(octets, 52))),
        ..attributs.etat()
    })
}

/// Le numéro du disque qui porte l'élément de cet état.
pub fn volume(octets: &[u8; ETAT]) -> u64 {
    u64::from_le_bytes(std::array::from_fn(|i| octets[4 + i]))
}

/// Ce que dit un numéro d'erreur de Linux.
fn panne(erreur: u32) -> Panne {
    match erreur {
        1 | 13 => Panne::DroitRefuse,
        2 => Panne::Introuvable,
        20 => Panne::PasUnDossier,
        36 => Panne::NomRefuse,
        40 => Panne::LienSansFin,
        _ => Panne::Autre,
    }
}

/// Pourquoi un geste a échoué, d'après la phrase du téléphone, ou ce qu'une commande a écrit.
pub fn refus_d_un_geste(phrase: &[u8]) -> Panne {
    let phrase = phrase.trim_ascii_end();
    let fins = [
        (": Permission denied", Panne::DroitRefuse),
        (": Operation not permitted", Panne::DroitRefuse),
        (": Read-only file system", Panne::DroitRefuse),
        (": No such file or directory", Panne::Introuvable),
        (": Is a directory", Panne::PasUnFichier),
        // La même chose, dans les mots de `toybox`.
        ("' is a directory", Panne::PasUnFichier),
        (": Not a directory", Panne::PasUnDossier),
        (": File exists", Panne::NomPris),
        (": Directory not empty", Panne::PasVide),
        (": No space left on device", Panne::PlacePleine),
        (": File name too long", Panne::NomRefuse),
        (": Invalid argument", Panne::NomRefuse),
    ];
    let connue = fins
        .iter()
        .find(|(fin, _)| phrase.ends_with(fin.as_bytes()));
    connue.map_or(Panne::Autre, |(_, panne)| *panne)
}

#[cfg(test)]
mod tests;
