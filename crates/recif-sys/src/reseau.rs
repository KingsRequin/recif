//! Les ordinateurs que l'Explorateur montre dans Réseau et les emplacements déjà enregistrés.
//! Appels bloquants, à faire sur un ouvrier. Seul un clic demande les partages d'une machine.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::Duration;

use recif_core::chemin::meme_chemin;
use windows::Win32::Foundation::ERROR_MORE_DATA;
use windows::Win32::NetworkManagement::NetManagement::{MAX_PREFERRED_LENGTH, NetApiBufferFree};
use windows::Win32::Storage::FileSystem::{
    NetShareEnum, SHARE_INFO_1, SHARE_TYPE, STYPE_DISKTREE, STYPE_MASK, STYPE_SPECIAL,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_NetHood, FOLDERID_NetworkFolder, IEnumShellItems, IShellItem,
    IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_DESKTOPABSOLUTEPARSING, SLGP_RAWPATH,
    ShellLink,
};
use windows::core::{HSTRING, Interface};

use crate::com::ComSta;
use crate::patience::{PATIENCE, Partage, borner, partage_de};

/// Racines UNC de la forme `\\machine`. La découverte de Windows peut prendre plusieurs dizaines
/// de secondes même quand les partages répondent immédiatement.
pub fn ordinateurs() -> io::Result<Vec<PathBuf>> {
    borner(&Partage::voisinage(), Duration::from_secs(60), || {
        let _com = ComSta::initialiser();
        let mut vus = Vec::new();
        // SAFETY: COM est prêt sur ce fil. Next rend au plus une interface dans la case fournie.
        // Chaque nom terminé par zéro est copié puis rendu à l'allocateur de la coquille.
        unsafe {
            let reseau: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_NetworkFolder, KF_FLAG_DEFAULT, None)?;
            let elements: IEnumShellItems = reseau.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut case_libre = [None];
                let mut lus = 0;
                elements.Next(&mut case_libre, Some(&mut lus))?;
                let [Some(element)] = case_libre else { break };
                if let Ok(nom) = element.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) {
                    let chemin = PathBuf::from(OsString::from_wide(nom.as_wide()));
                    CoTaskMemFree(Some(nom.0.cast()));
                    if est_ordinateur(&chemin) {
                        ajouter(&mut vus, chemin);
                    }
                }
            }
        }
        Ok(vus)
    })?
}

fn ajouter(vus: &mut Vec<PathBuf>, chemin: PathBuf) {
    if !vus.iter().any(|autre| meme_chemin(autre, &chemin)) {
        vus.push(chemin);
    }
}

fn est_ordinateur(chemin: &Path) -> bool {
    chemin
        .as_os_str()
        .as_encoded_bytes()
        .strip_prefix(br"\\")
        .is_some_and(|nom| {
            !nom.is_empty()
                && nom != b"."
                && nom != b".."
                && !nom.iter().any(|c| *c < 32 || br#"\/:*?"<>|@"#.contains(c))
        })
}

/// Les partages de fichiers visibles de cet ordinateur, avec les droits de la session Windows.
pub fn partages(ordinateur: &Path) -> io::Result<Vec<PathBuf>> {
    if !est_ordinateur(ordinateur) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // L'énumération SMB passe par le canal IPC de la machine.
    let canal = partage_de(&ordinateur.join("IPC$")).ok_or(io::ErrorKind::InvalidInput)?;
    let ordinateur = ordinateur.to_owned();
    borner(&canal, PATIENCE, move || enumerer(&ordinateur))?
}

fn enumerer(ordinateur: &Path) -> io::Result<Vec<PathBuf>> {
    let serveur = HSTRING::from(ordinateur);
    let mut vus = Vec::new();
    let mut reprise = 0;
    loop {
        let (mut tampon, mut lus, mut total) = (std::ptr::null_mut(), 0, 0);
        // SAFETY: toutes les sorties vivent pendant l'appel. Au niveau 1, en cas de succès
        // même partiel, le tampon porte les « lus » SHARE_INFO_1 et leurs noms terminés par
        // zéro. Aucun emprunt ne survit à la libération, y compris entre deux lots.
        unsafe {
            let code = NetShareEnum(
                &serveur,
                1,
                &mut tampon,
                MAX_PREFERRED_LENGTH,
                &mut lus,
                &mut total,
                Some(&mut reprise),
            );
            if !tampon.is_null() {
                if code == 0 || code == ERROR_MORE_DATA.0 {
                    for fiche in
                        std::slice::from_raw_parts(tampon.cast::<SHARE_INFO_1>(), lus as usize)
                    {
                        if !fiche.shi1_netname.is_null() {
                            let nom = OsString::from_wide(fiche.shi1_netname.as_wide());
                            if disque_visible(fiche.shi1_type, &nom) {
                                vus.push(ordinateur.join(nom));
                            }
                        }
                    }
                }
                NetApiBufferFree(Some(tampon.cast()));
            }
            if code == 0 {
                return Ok(vus);
            }
            if code != ERROR_MORE_DATA.0 || lus == 0 {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
        }
    }
}

fn disque_visible(genre: SHARE_TYPE, nom: &OsStr) -> bool {
    let nom = nom.as_encoded_bytes();
    genre.0 & (STYPE_MASK.0 | STYPE_SPECIAL.0) == STYPE_DISKTREE.0
        && !nom.is_empty()
        && nom != b"."
        && nom != b".."
        && !nom.ends_with(b"$")
        && !nom.iter().any(|c| *c < 32 || br#"\/:*?"<>|"#.contains(c))
}

/// Dossiers UNC des emplacements réseau de Windows. Lire la cible brute du raccourci,
/// sans la résoudre ni demander si son disque est allumé.
pub fn raccourcis() -> io::Result<Vec<PathBuf>> {
    let Some(dossier) = crate::dossiers::dossier_connu(&FOLDERID_NetHood) else {
        return Ok(Vec::new());
    };
    match partage_de(&dossier) {
        Some(partage) => borner(&partage, PATIENCE, move || liens(&dossier))?,
        None => liens(&dossier),
    }
}

fn liens(dossier: &Path) -> io::Result<Vec<PathBuf>> {
    let _com = ComSta::initialiser();
    let mut vus = Vec::new();
    for entree in std::fs::read_dir(dossier)?.flatten() {
        let Ok(genre) = entree.file_type() else {
            continue;
        };
        let chemin = entree.path();
        let lien = if genre.is_dir() {
            chemin.join("target.lnk")
        } else if genre.is_file()
            && chemin
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            chemin
        } else {
            continue;
        };
        if let Ok(cible) = lire_lien(&lien)
            && sur_un_partage(&cible)
        {
            ajouter(&mut vus, cible);
        }
    }
    Ok(vus)
}

fn lire_lien(lien: &Path) -> io::Result<PathBuf> {
    let mut tampon = vec![0; 32768];
    // SAFETY: COM est initialisé, le chemin vit pendant Load et GetPath reçoit le tampon
    // entier sans demande des attributs de la cible.
    unsafe {
        let objet: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        objet
            .cast::<IPersistFile>()?
            .Load(&HSTRING::from(lien), STGM_READ)?;
        objet.GetPath(&mut tampon, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
    }
    let fin = tampon
        .iter()
        .position(|&u| u == 0)
        .ok_or(io::ErrorKind::InvalidData)?;
    Ok(PathBuf::from(OsString::from_wide(&tampon[..fin])))
}

fn sur_un_partage(chemin: &Path) -> bool {
    let mut suite = chemin.components();
    let Some(Component::Prefix(prefixe)) = suite.next() else {
        return false;
    };
    matches!(prefixe.kind(), Prefix::UNC(_, nom) if disque_visible(STYPE_DISKTREE, nom))
        && suite.all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}

#[cfg(test)]
mod tests;
