//! Les infos d'un fichier tirées du système de propriétés de Windows (R266, R278) : celles d'une
//! photo (données EXIF), d'une vidéo et d'un son, que l'Explorateur montre aussi.

use std::cell::LazyCell;
use std::path::Path;

use recif_core::apercu::{
    Info, date_et_heure, debit, dimensions, duree_lisible, exposition, focale, images_par_seconde,
    ouverture,
};
use recif_core::entree::DateLocale;
use windows::Win32::Foundation::{PROPERTYKEY, SYSTEMTIME};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_Audio_EncodingBitrate, PKEY_Image_HorizontalSize, PKEY_Image_VerticalSize,
    PKEY_Media_Duration, PKEY_Photo_CameraManufacturer, PKEY_Photo_CameraModel,
    PKEY_Photo_DateTaken, PKEY_Photo_ExposureTime, PKEY_Photo_FNumber, PKEY_Photo_FocalLength,
    PKEY_Photo_ISOSpeed, PKEY_Photo_LensModel, PKEY_Video_FourCC, PKEY_Video_FrameHeight,
    PKEY_Video_FrameRate, PKEY_Video_FrameWidth, PKEY_Video_HorizontalAspectRatio,
    PKEY_Video_Orientation, PKEY_Video_VerticalAspectRatio,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PropVariantClear, PropVariantToDouble, PropVariantToFileTime,
    PropVariantToStringAlloc, PropVariantToUInt32, PropVariantToUInt64,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::System::Variant::{PSTF_UTC, VT_EMPTY};
use windows::Win32::UI::Shell::PropertiesSystem::{
    GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName,
};
use windows::core::HSTRING;

use crate::image::ImageLue;

/// Ce que la fiche d'une image en dit : tout ce qu'on sait d'une photo, ou ses seules
/// dimensions (un GIF, que son genre borne à une ligne lue, R350).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fiche {
    Photo,
    Dimensions,
}

/// Les infos d'une image pour sa `fiche`, dans cet ordre et seulement ce qui est connu :
/// Dimensions (telles qu'on la voit), puis pour une photo Prise le, Appareil, Objectif, Prise de
/// vue. `lue`, l'image que WIC vient de décoder, en donne la taille et la date sans rouvrir le
/// fichier ; le système de propriétés de Windows, ouvert seulement s'il sert, donne le reste, et
/// la taille ou la date quand WIC ne les a pas lues.
pub fn infos_d_une_image(chemin: &Path, lue: Option<&ImageLue>, fiche: Fiche) -> Vec<Info> {
    let proprietes = LazyCell::new(|| Proprietes::ouvrir(chemin));
    let lire = |cle: &PROPERTYKEY| proprietes.as_ref().map(|p| p.lire(cle)).unwrap_or_default();
    let mut infos = Vec::new();
    // Celles du Shell sont déjà redressées.
    let taille = lue.map(|l| l.taille_reelle).or_else(|| {
        let largeur = lire(&PKEY_Image_HorizontalSize).entier()?;
        Some((largeur, lire(&PKEY_Image_VerticalSize).entier()?))
    });
    if let Some((l, h)) = taille {
        infos.push(Info::new("Dimensions", dimensions(l, h)));
    }
    if fiche == Fiche::Dimensions {
        return infos;
    }
    let date = lue
        .and_then(|l| l.prise_le)
        .or_else(|| lire(&PKEY_Photo_DateTaken).date());
    if let Some(date) = date {
        infos.push(Info::new("Prise le", date_et_heure(&date)));
    }
    let Some(proprietes) = proprietes.as_ref() else {
        return infos;
    };
    let marque = proprietes.lire(&PKEY_Photo_CameraManufacturer).texte();
    let modele = proprietes.lire(&PKEY_Photo_CameraModel).texte();
    if let Some(appareil) = appareil(marque.as_deref(), modele.as_deref()) {
        infos.push(Info::new("Appareil", appareil));
    }
    if let Some(objectif) = proprietes.lire(&PKEY_Photo_LensModel).texte() {
        infos.push(Info::new("Objectif", objectif));
    }
    if let Some(prise) = prise_de_vue(
        proprietes.lire(&PKEY_Photo_ExposureTime).reel(),
        proprietes.lire(&PKEY_Photo_FNumber).reel(),
        proprietes.lire(&PKEY_Photo_ISOSpeed).entier(),
        proprietes.lire(&PKEY_Photo_FocalLength).reel(),
    ) {
        infos.push(Info::new("Prise de vue", prise));
    }
    infos
}

/// Ce que l'aperçu sait d'une vidéo avant de la lire.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Film {
    /// Sa taille telle qu'on la voit, si Windows la connaît.
    pub taille: Option<(u32, u32)>,
    /// En secondes ; 0 si Windows ne la connaît pas.
    pub duree: f64,
}

/// Ce que Windows sait d'une vidéo, et ses infos (R278) : Durée,
/// Dimensions, Format, Images par seconde, seulement ce qui est connu.
pub fn infos_d_une_video(chemin: &Path) -> (Film, Vec<Info>) {
    let Some(proprietes) = Proprietes::ouvrir(chemin) else {
        return (Film::default(), Vec::new());
    };
    let entier = |cle: &PROPERTYKEY| proprietes.lire(cle).entier();
    let taille = entier(&PKEY_Video_FrameWidth)
        .zip(entier(&PKEY_Video_FrameHeight))
        .map(|taille| {
            let pixel = entier(&PKEY_Video_HorizontalAspectRatio)
                .zip(entier(&PKEY_Video_VerticalAspectRatio));
            let angle = entier(&PKEY_Video_Orientation).unwrap_or(0);
            vue_a_l_ecran(taille, pixel.unwrap_or((1, 1)), angle)
        });
    let duree = proprietes.duree();
    let infos = [
        duree.map(info_de_la_duree),
        taille.map(|(l, h)| Info::new("Dimensions", dimensions(l, h))),
        entier(&PKEY_Video_FourCC)
            .and_then(codage)
            .map(|nom| Info::new("Format", nom)),
        // En images pour mille secondes.
        entier(&PKEY_Video_FrameRate).map(|n| {
            Info::new(
                "Images par seconde",
                images_par_seconde(f64::from(n) / 1000.0),
            )
        }),
    ];
    let film = Film {
        taille,
        duree: duree.map_or(0.0, en_secondes),
    };
    (film, infos.into_iter().flatten().collect())
}

/// La durée d'un son en secondes (0 si Windows ne la connaît pas), et ses infos (R278) : Durée,
/// Débit, seulement ce qui est connu.
pub fn infos_d_un_son(chemin: &Path) -> (f64, Vec<Info>) {
    let Some(proprietes) = Proprietes::ouvrir(chemin) else {
        return (0.0, Vec::new());
    };
    let duree = proprietes.duree();
    let debit_moyen = proprietes.lire(&PKEY_Audio_EncodingBitrate).entier();
    let infos = [
        duree.map(info_de_la_duree),
        debit_moyen
            .filter(|&d| d > 0)
            .map(|d| Info::new("Débit", debit(d.into()))),
    ];
    let infos = infos.into_iter().flatten().collect();
    (duree.map_or(0.0, en_secondes), infos)
}

fn info_de_la_duree(duree: u64) -> Info {
    Info::new("Durée", duree_lisible(duree / 10_000))
}

/// Une durée des propriétés de Windows, en centaines de nanosecondes.
fn en_secondes(duree: u64) -> f64 {
    duree as f64 / 1e7
}

/// Le nom courant du codage d'une vidéo, d'après ses quatre lettres ; elles-mêmes s'il n'en a pas.
fn codage(quatre: u32) -> Option<String> {
    let lettres = quatre.to_le_bytes();
    let lettres = std::str::from_utf8(&lettres).ok()?.trim_end();
    if lettres.is_empty() || !lettres.chars().all(|c| c.is_ascii_graphic()) {
        return None;
    }
    let lettres = lettres.to_uppercase();
    let nom = match lettres.as_str() {
        "H264" | "AVC1" | "X264" => "H.264",
        "HEVC" | "HVC1" | "HEV1" | "H265" => "H.265 (HEVC)",
        "AV01" => "AV1",
        "VP80" => "VP8",
        "VP90" | "VP09" => "VP9",
        "MP4V" => "MPEG-4",
        autre => autre,
    };
    Some(nom.to_owned())
}

/// La taille à laquelle se voit une vidéo de `taille` pixels, dont un pixel fait `pixel` (largeur,
/// hauteur), tournée de `angle` degrés.
fn vue_a_l_ecran((l, h): (u32, u32), pixel: (u32, u32), angle: u32) -> (u32, u32) {
    let l = match pixel {
        (0, _) | (_, 0) => l,
        (large, haut) => (f64::from(l) * f64::from(large) / f64::from(haut)).round() as u32,
    };
    if angle % 180 == 90 { (h, l) } else { (l, h) }
}

/// L'appareil : son modèle seul quand il dit déjà la marque (« Canon EOS R6 »), sinon le
/// premier mot de la marque devant lui (« Apple iPhone 15 Pro » ; « NIKON D850 », non
/// « NIKON CORPORATION D850 »). Une marque sans modèle ne dit pas l'appareil.
fn appareil(marque: Option<&str>, modele: Option<&str>) -> Option<String> {
    let modele = modele?;
    let Some(premier) = marque.and_then(|m| m.split_whitespace().next()) else {
        return Some(modele.to_owned());
    };
    if modele.to_lowercase().contains(&premier.to_lowercase()) {
        Some(modele.to_owned())
    } else {
        Some(format!("{premier} {modele}"))
    }
}

/// « 1/250 s, f/2,8, ISO 100, 35 mm », de ce qui est connu.
fn prise_de_vue(
    temps: Option<f64>,
    diaphragme: Option<f64>,
    iso: Option<u32>,
    longueur: Option<f64>,
) -> Option<String> {
    let parties: Vec<String> = [
        temps.map(exposition),
        diaphragme.map(ouverture),
        iso.map(|iso| format!("ISO {iso}")),
        longueur.map(focale),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parties.is_empty()).then(|| parties.join(", "))
}

/// Les propriétés d'un fichier, ouvertes une fois.
struct Proprietes(IPropertyStore);

impl Proprietes {
    /// Le Shell refuse un chemin qui garde des `..` ou des `/` (`E_INVALIDARG`) : il est
    /// d'abord mis au propre, sans toucher au disque (`GetFullPathNameW`).
    fn ouvrir(chemin: &Path) -> Option<Self> {
        let chemin = std::path::absolute(chemin).ok()?;
        // SAFETY: chemin en UTF-16 terminé, vivant pendant l'appel ; pas de contexte de liaison.
        unsafe {
            SHGetPropertyStoreFromParsingName(&HSTRING::from(chemin.as_os_str()), None, GPS_DEFAULT)
        }
        .ok()
        .map(Self)
    }

    /// La valeur de `cle`, vide si elle n'est pas connue.
    fn lire(&self, cle: &PROPERTYKEY) -> Valeur {
        // SAFETY: la clé vit pendant l'appel ; la valeur rendue est à nous (rendue par `Valeur`).
        Valeur(unsafe { self.0.GetValue(cle) }.unwrap_or_default())
    }

    /// La durée d'une vidéo ou d'un son, en centaines de nanosecondes.
    fn duree(&self) -> Option<u64> {
        self.lire(&PKEY_Media_Duration).long()
    }
}

/// Une valeur du système de propriétés (ou des métadonnées WIC), rendue par
/// `PropVariantClear` à sa destruction.
#[derive(Default)]
pub(crate) struct Valeur(pub(crate) PROPVARIANT);

impl Drop for Valeur {
    fn drop(&mut self) {
        // SAFETY: la valeur est à nous, vide ou remplie par Windows.
        let _ = unsafe { PropVariantClear(&mut self.0) };
    }
}

impl Valeur {
    fn vide(&self) -> bool {
        // SAFETY: `vt` est toujours le premier champ d'une PROPVARIANT, quelle que soit sa forme.
        unsafe { self.0.Anonymous.Anonymous.vt == VT_EMPTY }
    }

    /// Un nombre entier non nul.
    pub(crate) fn entier(&self) -> Option<u32> {
        if self.vide() {
            return None;
        }
        // SAFETY: la valeur est une PROPVARIANT valide.
        unsafe { PropVariantToUInt32(&self.0) }
            .ok()
            .filter(|&n| n > 0)
    }

    /// Le même, sur 64 bits.
    fn long(&self) -> Option<u64> {
        if self.vide() {
            return None;
        }
        // SAFETY: la valeur est une PROPVARIANT valide.
        unsafe { PropVariantToUInt64(&self.0) }
            .ok()
            .filter(|&n| n > 0)
    }

    /// Un nombre réel strictement positif.
    fn reel(&self) -> Option<f64> {
        if self.vide() {
            return None;
        }
        // SAFETY: la valeur est une PROPVARIANT valide.
        unsafe { PropVariantToDouble(&self.0) }
            .ok()
            .filter(|&x| x.is_finite() && x > 0.0)
    }

    /// Un texte, sans les espaces et les zéros qui le bordent (EXIF en laisse), non vide.
    pub(crate) fn texte(&self) -> Option<String> {
        if self.vide() {
            return None;
        }
        // SAFETY: la valeur est une PROPVARIANT valide ; la chaîne rendue est à nous, rendue
        // par `CoTaskMemFree` après sa copie.
        let texte = unsafe {
            let brut = PropVariantToStringAlloc(&self.0).ok()?;
            let texte = brut.to_string();
            CoTaskMemFree(Some(brut.0.cast()));
            texte.ok()?
        };
        let texte = texte.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        (!texte.is_empty()).then(|| texte.to_owned())
    }

    /// Une date (UTC dans le système de propriétés), en heure locale : celle qu'affichait
    /// l'appareil, aux règles d'heure d'été d'aujourd'hui (le repli quand WIC ne lit pas la
    /// date EXIF elle-même).
    fn date(&self) -> Option<DateLocale> {
        if self.vide() {
            return None;
        }
        // SAFETY: la valeur est une PROPVARIANT valide ; les structures locales vivent pendant
        // chaque appel ; fuseau `None` = celui du PC.
        let local = unsafe {
            let utc = PropVariantToFileTime(&self.0, PSTF_UTC).ok()?;
            let mut systeme = SYSTEMTIME::default();
            FileTimeToSystemTime(&utc, &mut systeme).ok()?;
            let mut local = SYSTEMTIME::default();
            SystemTimeToTzSpecificLocalTime(None, &systeme, &mut local).ok()?;
            local
        };
        Some(DateLocale {
            annee: local.wYear,
            mois: local.wMonth as u8,
            jour: local.wDay as u8,
            heure: local.wHour as u8,
            minute: local.wMinute as u8,
        })
    }
}

#[cfg(test)]
mod tests;
