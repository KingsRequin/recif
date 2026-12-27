//! Les événements de mpv, tirés de leurs structures C (`client.h`) et mis en [`Signal`].

use std::ffi::{CStr, c_char, c_double, c_int, c_void};

use super::super::suivi::{Signal, Valeur};

pub(super) const FORMAT_DRAPEAU: c_int = 3;
const FORMAT_ENTIER: c_int = 4;
pub(super) const FORMAT_REEL: c_int = 5;
const FORMAT_TABLE: c_int = 8;

const EV_RIEN: c_int = 0;
const EV_ARRET: c_int = 1;
const EV_REPONSE: c_int = 5;
const EV_DEBUT: c_int = 6;
const EV_FIN: c_int = 7;
const EV_CHARGE: c_int = 8;
const EV_REPRISE: c_int = 21;
const EV_PROPRIETE: c_int = 22;
const EV_ACCROCHE: c_int = 25;

const FIN_NATURELLE: c_int = 0;
const FIN_ARRETEE: c_int = 2;
const FIN_QUITTEE: c_int = 3;

#[repr(C)]
pub(super) struct Evenement {
    genre: c_int,
    erreur: c_int,
    reponse_a: u64,
    donnees: *mut c_void,
}

#[repr(C)]
struct Propriete {
    nom: *const c_char,
    format: c_int,
    donnees: *mut c_void,
}

#[repr(C)]
struct DebutDeFichier {
    entree: i64,
}

/// Le début de `mpv_event_end_file` ; la suite ne sert pas.
#[repr(C)]
struct FinDeFichier {
    raison: c_int,
    erreur: c_int,
    entree: i64,
}

#[repr(C)]
struct Accroche {
    nom: *const c_char,
    numero: u64,
}

#[repr(C)]
union Contenu {
    entier: i64,
    liste: *mut Liste,
    reel: c_double,
}

#[repr(C)]
struct Noeud {
    contenu: Contenu,
    format: c_int,
}

#[repr(C)]
struct Liste {
    nombre: c_int,
    valeurs: *mut Noeud,
    cles: *mut *mut c_char,
}

/// Le numéro de l'accroche où mpv attend, si `evenement` en est une.
///
/// # Safety
/// `evenement` vient d'être rendu par `mpv_wait_event`.
pub(super) unsafe fn accroche(evenement: &Evenement) -> Option<u64> {
    if evenement.genre != EV_ACCROCHE {
        return None;
    }
    // SAFETY: cet événement porte un `mpv_event_hook`.
    let accroche = unsafe { evenement.donnees.cast::<Accroche>().as_ref() }?;
    Some(accroche.numero)
}

/// L'événement de mpv, mis en [`Signal`].
///
/// # Safety
/// `evenement` vient d'être rendu par `mpv_wait_event`.
pub(super) unsafe fn traduire(evenement: &Evenement) -> Option<Signal> {
    let donnees = evenement.donnees;
    match evenement.genre {
        EV_RIEN => None,
        EV_ARRET => Some(Signal::Arret),
        // Seul un `loadfile` porte un numéro.
        EV_REPONSE if evenement.reponse_a != 0 => {
            let chargement = evenement.reponse_a;
            // SAFETY: une réponse réussie porte un `mpv_event_command`, qui commence par son nœud.
            let entree = (evenement.erreur >= 0 && !donnees.is_null())
                .then(|| unsafe { entree_de(&*donnees.cast::<Noeud>()) })
                .flatten();
            Some(match entree {
                Some(entree) => Signal::Accepte { chargement, entree },
                None => Signal::Refuse {
                    chargement,
                    erreur: evenement.erreur,
                },
            })
        }
        EV_DEBUT if !donnees.is_null() => {
            // SAFETY: cet événement porte un `mpv_event_start_file`.
            let entree = unsafe { &*donnees.cast::<DebutDeFichier>() }.entree;
            Some(Signal::Debut { entree })
        }
        EV_CHARGE => Some(Signal::Charge),
        EV_REPRISE => Some(Signal::Reprise),
        EV_FIN if !donnees.is_null() => {
            // SAFETY: cet événement porte un `mpv_event_end_file`.
            let fin = unsafe { &*donnees.cast::<FinDeFichier>() };
            Some(Signal::Fini {
                entree: fin.entree,
                rate: (!matches!(fin.raison, FIN_NATURELLE | FIN_ARRETEE | FIN_QUITTEE))
                    .then_some(fin.erreur),
                arrete: matches!(fin.raison, FIN_ARRETEE | FIN_QUITTEE),
            })
        }
        EV_PROPRIETE if !donnees.is_null() => {
            // SAFETY: cet événement porte un `mpv_event_property`.
            let propriete = unsafe { &*donnees.cast::<Propriete>() };
            Some(Signal::Propriete {
                chargement: evenement.reponse_a,
                // SAFETY: propriété reçue à l'instant.
                valeur: unsafe { valeur_de(propriete) }?,
            })
        }
        _ => None,
    }
}

/// Le `playlist_entry_id` que rend un `loadfile`.
///
/// # Safety
/// `noeud` vient de mpv, et ses pointeurs valent encore.
unsafe fn entree_de(noeud: &Noeud) -> Option<i64> {
    if noeud.format != FORMAT_TABLE {
        return None;
    }
    // SAFETY: au format table, `liste` pointe `nombre` valeurs et autant de clés.
    unsafe {
        let liste = noeud.contenu.liste.as_ref()?;
        (0..usize::try_from(liste.nombre).ok()?).find_map(|i| {
            let valeur = &*liste.valeurs.add(i);
            let cle = CStr::from_ptr(*liste.cles.add(i));
            (cle == c"playlist_entry_id" && valeur.format == FORMAT_ENTIER)
                .then_some(valeur.contenu.entier)
        })
    }
}

/// La valeur d'une propriété observée ; `None` si elle n'en a pas (rien n'est chargé).
///
/// # Safety
/// `propriete` vient de mpv, et ses pointeurs valent encore.
unsafe fn valeur_de(propriete: &Propriete) -> Option<Valeur> {
    if propriete.donnees.is_null() {
        return None;
    }
    // SAFETY: `nom` est une chaîne de mpv ; `donnees` pointe une valeur du format annoncé.
    unsafe {
        let nom = CStr::from_ptr(propriete.nom);
        match propriete.format {
            FORMAT_REEL => {
                let x = *propriete.donnees.cast::<c_double>();
                match nom {
                    n if n == c"time-pos" => Some(Valeur::Position(x)),
                    n if n == c"duration" => Some(Valeur::Duree(x)),
                    _ => None,
                }
            }
            FORMAT_DRAPEAU => {
                let x = *propriete.donnees.cast::<c_int>() != 0;
                match nom {
                    n if n == c"pause" => Some(Valeur::Pause(x)),
                    n if n == c"eof-reached" => Some(Valeur::Bout(x)),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}
