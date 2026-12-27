//! Le format privé des éléments d'un lieu distant (R2221), seul de son objet : ni chemin, ni texte, ni fichier virtuel. Un autre
//! programme n'y trouve rien à coller.

use recif_core::distant::OCTETS_AU_PLUS;
use windows::Win32::Foundation::S_OK;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Memory::GlobalSize;
use windows_core::{PCWSTR, w};

use super::{
    DonneesEnMemoire, ErreurPressePapiers, erreur_connue, erreur_du_presse_papiers, format_hglobal,
    inscrire, obtenir, octets_de,
};

const FORMAT: PCWSTR = w!("Recif.Ailleurs");

/// Le numéro de ce format ; `None` si Windows n'en donne plus.
pub(crate) fn numero() -> Option<u16> {
    inscrire(FORMAT)
}

/// Un objet qui ne porte que ces octets, dans ce format.
pub fn donnees_d_ailleurs(octets: &[u8]) -> Result<IDataObject, ErreurPressePapiers> {
    let numero = numero().ok_or_else(|| {
        ErreurPressePapiers::Autre("Windows ne donne plus de format au presse-papiers".to_owned())
    })?;
    let donnees = DonneesEnMemoire::new();
    donnees.poser_octets(numero, octets);
    Ok(donnees.into())
}

/// Les octets de ce format, quel que soit le programme qui les a écrits ; `None` si `donnees` ne le porte pas.
pub fn lire_ailleurs(donnees: &IDataObject) -> Result<Option<Vec<u8>>, ErreurPressePapiers> {
    let Some(numero) = numero() else {
        return Ok(None);
    };
    let format = format_hglobal(numero);
    // SAFETY: objet valide, format vivant pendant l'appel.
    let annonce = unsafe { donnees.QueryGetData(&format) };
    if annonce != S_OK {
        return erreur_connue(annonce).map_or(Ok(None), Err);
    }
    let support = obtenir(donnees, &format).map_err(|e| erreur_du_presse_papiers(e.code()))?;
    // SAFETY: bloc de mémoire globale valide tant que `support` vit.
    let borne = (support.bloc()).filter(|bloc| unsafe { GlobalSize(*bloc) } <= 2 * OCTETS_AU_PLUS);
    // Trop gros, ou illisible, il ne dit rien : comme des octets que Récif n'a pas écrits.
    Ok(Some(borne.and_then(octets_de).unwrap_or_default()))
}
