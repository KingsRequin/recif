//! Les dates des archives. Une date impossible n'en est pas une : elle se rend `None`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    TzSpecificLocalTimeToSystemTime,
};

/// De 1601 (Windows) à 1970 (Unix), en dixièmes de microseconde.
const DE_1601_A_1970: u64 = 116_444_736_000_000_000;

/// Une date de Windows, en dixièmes de microseconde depuis 1601.
pub(super) fn du_filetime(date: u64) -> Option<SystemTime> {
    let duree =
        |dixiemes: u64| Duration::new(dixiemes / 10_000_000, (dixiemes % 10_000_000) as u32 * 100);
    match date.checked_sub(DE_1601_A_1970) {
        Some(apres) => UNIX_EPOCH.checked_add(duree(apres)),
        None => UNIX_EPOCH.checked_sub(duree(DE_1601_A_1970 - date)),
    }
}

/// Une date d'Unix, en secondes depuis 1970.
pub(super) fn du_unix(secondes: u64) -> Option<SystemTime> {
    UNIX_EPOCH.checked_add(Duration::from_secs(secondes))
}

/// Une date de MS-DOS, dans l'heure de ce PC.
pub(super) fn du_dos(date: u16, heure: u16) -> Option<SystemTime> {
    let locale = SYSTEMTIME {
        wYear: 1980 + (date >> 9),
        wMonth: date >> 5 & 0xF,
        wDay: date & 0x1F,
        wHour: heure >> 11,
        wMinute: heure >> 5 & 0x3F,
        wSecond: (heure & 0x1F) * 2,
        ..SYSTEMTIME::default()
    };
    let (mut universelle, mut lue) = (SYSTEMTIME::default(), FILETIME::default());
    // SAFETY: les structures vivent le temps des appels, qui refusent une date impossible.
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &locale, &mut universelle).ok()?;
        SystemTimeToFileTime(&universelle, &mut lue).ok()?;
    }
    du_filetime(u64::from(lue.dwHighDateTime) << 32 | u64::from(lue.dwLowDateTime))
}

/// La date et l'heure de MS-DOS, dans l'heure de ce PC, d'une date de Windows ; `None` avant 1980 ou après 2107.
pub(super) fn vers_dos(date: u64) -> Option<(u16, u16)> {
    let date = FILETIME {
        dwLowDateTime: date as u32,
        dwHighDateTime: (date >> 32) as u32,
    };
    let (mut universelle, mut locale) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: les structures vivent le temps des appels, qui refusent une date impossible.
    unsafe {
        FileTimeToSystemTime(&date, &mut universelle).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &universelle, &mut locale).ok()?;
    }
    let annee = locale
        .wYear
        .checked_sub(1980)
        .filter(|annee| *annee < 128)?;
    Some((
        annee << 9 | locale.wMonth << 5 | locale.wDay,
        locale.wHour << 11 | locale.wMinute << 5 | (locale.wSecond / 2),
    ))
}
