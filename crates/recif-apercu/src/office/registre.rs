//! Le gestionnaire d'aperçu d'une extension, tel que Windows l'a inscrit.

use std::path::Path;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CLASSES_ROOT, REG_ROUTINE_FLAGS, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY,
    RRF_SUBKEY_WOW6464KEY, RegGetValueW,
};
use windows::core::{GUID, HSTRING};

/// La clé des gestionnaires d'aperçu sous `ShellEx` : `IID_IPreviewHandler`.
const APERCU: &str = r"ShellEx\{8895b1c6-b41f-4c1c-a562-0d564250836f}";
/// L'hôte de Windows quand `DllSurrogate` est vide.
const HOTE_D_OFFICE: &str = "dllhost.exe";

/// Ce qui sert un gestionnaire hors de Récif, sans son dossier et en minuscules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Service {
    /// Le programme du gestionnaire (« winword.exe »).
    Programme(String),
    /// Un hôte de Windows, qui charge sa DLL à la place de Récif (« prevhost.exe ») : les autres applis en
    /// ont du même nom.
    Hote(String),
}

/// La partie du registre où une classe est inscrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bits {
    B64,
    B32,
}

/// Le gestionnaire d'aperçu de `extension` (« .docx ») : celui de l'extension, sinon de son type de
/// fichier, sinon celui que Windows lui associe d'office. Lit le registre : seulement sur le fil
/// « recif-office ».
pub fn gestionnaire_de(extension: &str) -> Option<GUID> {
    if !extension.starts_with('.') || extension.contains('\\') {
        return None;
    }
    let sous = |cle: &str| valeur(&format!(r"{cle}\{APERCU}"));
    let clsid = sous(extension)
        .or_else(|| valeur(extension).and_then(|type_de_fichier| sous(&type_de_fichier)))
        .or_else(|| sous(&format!(r"SystemFileAssociations\{extension}")))?;
    lire_guid(&clsid)
}

/// Ce qui sert `clsid` hors de Récif ; aucun, sa DLL se charge dans Récif.
pub(super) fn service_de(clsid: &GUID) -> Option<Service> {
    service_selon(clsid, lire)
}

/// De même, dans un registre que lit `lire` : la clé, puis le nom de la valeur, vide pour celle par défaut.
pub(super) fn service_selon(
    clsid: &GUID,
    lire: impl Fn(Bits, &str, &str) -> Option<String>,
) -> Option<Service> {
    let classe = format!(r"CLSID\{{{clsid:?}}}");
    [Bits::B64, Bits::B32].into_iter().find_map(|bits| {
        // Comme COM : son programme d'abord, un hôte à défaut.
        let commande = lire(bits, &format!(r"{classe}\LocalServer32"), "");
        if let Some(nom) = commande.as_deref().and_then(nom_du_programme) {
            return Some(Service::Programme(nom));
        }
        let appid = lire(bits, &classe, "AppID").filter(|id| lire_guid(id).is_some())?;
        let hote = lire(bits, &format!(r"AppID\{appid}"), "DllSurrogate")?;
        let nom = nom_du_programme(&hote).unwrap_or_else(|| HOTE_D_OFFICE.into());
        Some(Service::Hote(nom))
    })
}

/// « winword.exe », d'après la commande qui le lance.
fn nom_du_programme(commande: &str) -> Option<String> {
    let commande = commande.trim();
    let chemin = match commande.strip_prefix('"') {
        Some(reste) => reste.split('"').next()?,
        // Sans guillemets, les arguments suivent l'extension.
        None => {
            let fin = commande.to_ascii_lowercase().find(".exe")? + 4;
            &commande[..fin]
        }
    };
    let nom = Path::new(chemin).file_name()?.to_str()?;
    Some(nom.to_lowercase())
}

/// La valeur par défaut de `cle`, sous `HKEY_CLASSES_ROOT` ; une valeur vide n'en est pas une.
fn valeur(cle: &str) -> Option<String> {
    lire(Bits::B64, cle, "").filter(|v| !v.is_empty())
}

/// La valeur `nom` de `cle`, ses variables remplacées ; vide si elle l'est.
fn lire(bits: Bits, cle: &str, nom: &str) -> Option<String> {
    let (cle, nom) = (HSTRING::from(cle), HSTRING::from(nom));
    let partie: REG_ROUTINE_FLAGS = match bits {
        Bits::B64 => RRF_SUBKEY_WOW6464KEY,
        Bits::B32 => RRF_SUBKEY_WOW6432KEY,
    };
    let mut tampon = [0u16; 1024];
    let mut octets = size_of_val(&tampon) as u32;
    // SAFETY: tampon et taille locaux, qui vont ensemble ; `RegGetValueW` termine la chaîne.
    let etat = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            &cle,
            &nom,
            RRF_RT_REG_SZ | partie,
            None,
            Some(tampon.as_mut_ptr().cast()),
            Some(&mut octets),
        )
    };
    if etat != ERROR_SUCCESS {
        return None;
    }
    let fin = tampon.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&tampon[..fin]))
}

/// « {84F66100-FF7C-4fb4-B0C0-02CD7FB668FE} ».
pub(super) fn lire_guid(texte: &str) -> Option<GUID> {
    let chiffres = texte.trim().strip_prefix('{')?.strip_suffix('}')?;
    let bien_formee = chiffres.split('-').map(str::len).eq([8, 4, 4, 4, 12]);
    let nombre = u128::from_str_radix(&chiffres.replace('-', ""), 16).ok()?;
    bien_formee.then(|| GUID::from_u128(nombre))
}
