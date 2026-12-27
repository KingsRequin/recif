//! Conversion des dates de fichiers Windows, et l'heure locale du journal.

use recif_core::entree::{DateLocale, filetime_de_ms, millisecondes_unix};
use recif_core::groupes::Jour;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// Une heure locale, à la milliseconde.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeureLocale {
    pub annee: u16,
    pub mois: u8,
    pub jour: u8,
    pub heure: u8,
    pub minute: u8,
    pub seconde: u8,
    pub milli: u16,
}

/// L'heure locale du PC : une lecture en mémoire, sans attente, possible sur tout fil.
pub fn heure_locale() -> HeureLocale {
    // SAFETY: aucun argument ; Windows rend une structure complète.
    let t = unsafe { GetLocalTime() };
    HeureLocale {
        annee: t.wYear,
        mois: t.wMonth as u8,
        jour: t.wDay as u8,
        heure: t.wHour as u8,
        minute: t.wMinute as u8,
        seconde: t.wSecond as u8,
        milli: t.wMilliseconds,
    }
}

/// Le jour du PC.
pub fn aujourd_hui() -> Jour {
    let HeureLocale {
        annee, mois, jour, ..
    } = heure_locale();
    Jour { annee, mois, jour }
}

/// La date locale d'un instant en millisecondes Unix UTC, comme [`date_locale`].
pub fn date_locale_de_ms(ms: i64) -> DateLocale {
    date_locale(filetime_de_ms(ms)).1
}

/// Convertit un `FILETIME` (intervalles de 100 ns depuis 1601, UTC) en millisecondes Unix UTC
/// et en date locale, avec l'heure d'été en vigueur à cette date.
pub fn date_locale(filetime_utc: u64) -> (i64, DateLocale) {
    let ms = millisecondes_unix(filetime_utc);
    let ft = FILETIME {
        dwLowDateTime: filetime_utc as u32,
        dwHighDateTime: (filetime_utc >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    // SAFETY: `ft` et `utc` sont des structures locales valides pour la durée de l'appel.
    if unsafe { FileTimeToSystemTime(&ft, &mut utc) }.is_err() {
        return (ms, DateLocale::default());
    }
    let mut local = SYSTEMTIME::default();
    // SAFETY: fuseau `None` = fuseau du PC ; `utc` et `local` sont valides pendant l'appel.
    let heure = match unsafe { SystemTimeToTzSpecificLocalTime(None, &utc, &mut local) } {
        Ok(()) => local,
        Err(_) => utc,
    };
    (
        ms,
        DateLocale {
            annee: heure.wYear,
            mois: heure.wMonth as u8,
            jour: heure.wDay as u8,
            heure: heure.wHour as u8,
            minute: heure.wMinute as u8,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_date_locale_part_aussi_des_millisecondes() {
        let filetime = 133_800_000_000_000_000;
        let (ms, date) = date_locale(filetime);
        assert_ne!(date, DateLocale::default());
        assert_eq!(date_locale_de_ms(ms), date);
        assert_eq!(date_locale_de_ms(i64::MIN), date_locale(0).1);
    }
}
