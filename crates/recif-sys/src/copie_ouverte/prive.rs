//! Un dossier que les autres comptes de ce PC ne lisent ni ne changent : `%LOCALAPPDATA%` peut leur être ouvert, et une copie venue
//! d'un serveur peut porter une clé.

use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1,
    SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, OBJECT_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES,
};
use windows::Win32::Storage::FileSystem::{CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT};
use windows::core::{BOOL, HSTRING, PCWSTR};

use crate::jeton::{ecrire_le_sid, sid_de_l_utilisateur};
use crate::liste::vers_wide;

const SYSTEME: &str = "S-1-5-18";
const ADMINISTRATEURS: &str = "S-1-5-32-544";

/// Un descripteur alloué par Windows, rendu à sa destruction.
struct Descripteur(PSECURITY_DESCRIPTOR);

impl Drop for Descripteur {
    fn drop(&mut self) {
        // SAFETY: alloué par Windows avec `LocalAlloc`, rendu une seule fois.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// Tout pour cet utilisateur, le système et les administrateurs ; rien pour les autres, et rien qui vienne du dossier parent.
fn a_nous_seuls(nous: &str) -> io::Result<Descripteur> {
    lire_les_droits(&format!(
        "D:P(A;OICI;FA;;;{nous})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"
    ))
}

/// Le propriétaire d'un dossier en change les droits quand il veut : ceux qu'on y pose ne tiennent que s'il est des nôtres.
fn est_des_notres(proprietaire: &str, nous: &str) -> bool {
    [nous, SYSTEME, ADMINISTRATEURS].contains(&proprietaire)
}

/// Le SID du propriétaire du dossier `nom`, terminé par 0.
fn proprietaire(nom: &[u16]) -> io::Result<String> {
    let mut sid = PSID::default();
    let mut descripteur = PSECURITY_DESCRIPTOR::default();
    // SAFETY: lecture seule ; `sid` pointe dans le descripteur que Windows alloue, gardé jusqu'à ce qu'il soit lu.
    unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(nom.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut sid),
            None,
            None,
            None,
            &mut descripteur,
        )
        .ok()?;
        let _descripteur = Descripteur(descripteur);
        match sid.is_invalid() {
            true => Err(io::Error::other(
                "Windows ne dit pas à qui est le dossier des copies.",
            )),
            false => Ok(ecrire_le_sid(sid)),
        }
    }
}

/// `droits` : tels que Windows les écrit (SDDL).
fn lire_les_droits(droits: &str) -> io::Result<Descripteur> {
    let mut descripteur = PSECURITY_DESCRIPTOR::default();
    // SAFETY: la chaîne vit pendant l'appel ; Windows alloue ce qu'il rend, libéré par `Descripteur`.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(droits),
            SDDL_REVISION_1,
            &mut descripteur,
            None,
        )
    }?;
    Ok(Descripteur(descripteur))
}

/// Donne au dossier `nom`, terminé par 0, et à ce qu'il contient, les droits de `descripteur`.
fn poser(
    nom: &[u16],
    descripteur: &Descripteur,
    quoi: OBJECT_SECURITY_INFORMATION,
) -> io::Result<()> {
    let mut presente = BOOL(0);
    let mut acl: *mut ACL = std::ptr::null_mut();
    let mut d_office = BOOL(0);
    // SAFETY: le descripteur est valide ; `acl` pointe dedans, et il vit pendant les deux appels. `nom` est terminé par 0.
    unsafe {
        GetSecurityDescriptorDacl(descripteur.0, &mut presente, &mut acl, &mut d_office)?;
        SetNamedSecurityInfoW(
            PCWSTR(nom.as_ptr()),
            SE_FILE_OBJECT,
            quoi,
            None,
            None,
            Some(acl),
            None,
        )
    }
    .ok()?;
    Ok(())
}

/// Crée `dossier`, avec ses propres droits, s'il n'y est pas ; déjà là, il les reçoit, et ce qu'il contient aussi. Ses parents gardent
/// les leurs.
pub fn dossier_prive(dossier: &Path) -> io::Result<()> {
    if let Some(parent) = dossier.parent() {
        fs::create_dir_all(parent)?;
    }
    let sid = sid_de_l_utilisateur()
        .ok_or_else(|| io::Error::other("Windows ne dit pas quel est ton compte."))?;
    let nous = a_nous_seuls(sid)?;
    let attributs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: nous.0.0,
        bInheritHandle: BOOL(0),
    };
    let nom = vers_wide(dossier.as_os_str());
    // SAFETY: `nom` est terminé par 0 ; les attributs et leur descripteur vivent pendant l'appel.
    match unsafe { CreateDirectoryW(PCWSTR(nom.as_ptr()), Some(&attributs)) } {
        Ok(()) => return Ok(()),
        Err(e) if e.code() == ERROR_ALREADY_EXISTS.to_hresult() => {}
        Err(e) => return Err(e.into()),
    }
    // Un autre compte a pu mettre à sa place un lien, qui mènerait les copies chez lui.
    let vu = fs::symlink_metadata(dossier)?;
    if !vu.is_dir() || vu.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(io::Error::other(
            "autre chose qu'un dossier a pris la place de celui des copies.",
        ));
    }
    if !est_des_notres(&proprietaire(&nom)?, sid) {
        return Err(io::Error::other(
            "le dossier des copies appartient à un autre compte de ce PC.",
        ));
    }
    poser(
        &nom,
        &nous,
        DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
    )
}

/// Donne à `dossier` les droits écrits `droits` (SDDL), pour un essai.
#[cfg(any(test, feature = "garde-essais"))]
pub(crate) fn imposer(dossier: &Path, droits: &str) -> io::Result<()> {
    poser(
        &vers_wide(dossier.as_os_str()),
        &lire_les_droits(droits)?,
        DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
    )
}

#[cfg(test)]
mod tests {
    use windows::Win32::Security::Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW;
    use windows::core::PWSTR;

    use super::*;

    fn droits(chemin: &Path) -> String {
        let nom = vers_wide(chemin.as_os_str());
        let mut descripteur = PSECURITY_DESCRIPTOR::default();
        // SAFETY: lecture seule ; Windows alloue le descripteur, rendu par Descripteur.
        unsafe {
            GetNamedSecurityInfoW(
                PCWSTR(nom.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                &mut descripteur,
            )
            .ok()
            .unwrap();
        }
        en_texte(&Descripteur(descripteur))
    }

    fn en_texte(descripteur: &Descripteur) -> String {
        let mut texte = PWSTR::null();
        // SAFETY: le descripteur reste valide ; Windows alloue le texte, rendu ci-dessous.
        unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                descripteur.0,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut texte,
                None,
            )
            .unwrap();
            let dit = texte.to_string().unwrap();
            LocalFree(Some(HLOCAL(texte.0.cast())));
            dit
        }
    }

    fn comptes(droits: &str) -> Vec<&str> {
        let mut permis: Vec<_> = (droits.split('(').skip(1))
            .map(|ace| ace.trim_end_matches(')').rsplit(';').next().unwrap())
            .collect();
        permis.sort_unstable();
        permis
    }

    /// Un dossier qu'un autre compte a posé là avant nous ne garde rien de privé.
    #[test]
    fn le_dossier_d_un_autre_compte_se_refuse() {
        let nous = sid_de_l_utilisateur().unwrap();
        for sien in [nous, SYSTEME, ADMINISTRATEURS] {
            assert!(est_des_notres(sien, nous), "{sien}");
        }
        // Un voisin, « Tout le monde », « Utilisateurs authentifiés ».
        for autre in [format!("{nous}9").as_str(), "S-1-1-0", "S-1-5-11", ""] {
            assert!(!est_des_notres(autre, nous), "{autre}");
        }
        let ici = tempfile::tempdir().unwrap();
        let sien = proprietaire(&vers_wide(ici.path().as_os_str())).unwrap();
        assert!(est_des_notres(&sien, nous), "{sien}");
        // Celui de Windows appartient à « TrustedInstaller ».
        let windows = std::env::var_os("SystemRoot").unwrap();
        let windows = proprietaire(&vers_wide(&windows)).unwrap();
        assert!(!est_des_notres(&windows, nous), "{windows}");
    }

    /// Ouvert à tous les comptes, le parent garde ses droits ; le dossier n'en prend aucun, ni ce qu'on y met.
    #[test]
    fn les_autres_comptes_n_y_entrent_pas() {
        let ici = tempfile::tempdir().unwrap();
        let parent = ici.path().join("Recif");
        fs::create_dir(&parent).unwrap();
        let a_tous = lire_les_droits("D:(A;OICI;FA;;;WD)(A;OICI;0x1301bf;;;AU)").unwrap();
        let nom = vers_wide(parent.as_os_str());
        poser(&nom, &a_tous, DACL_SECURITY_INFORMATION).unwrap();
        let avant = droits(&parent);
        assert!(avant.contains(";;;AU)"), "{avant}");

        // Windows abrège certains SID en SDDL (« LA » pour l'administrateur local).
        // Lui faire écrire le compte courant de la même façon, sans autoriser « LA » pour tous.
        let sid = sid_de_l_utilisateur().unwrap();
        let courant = en_texte(&lire_les_droits(&format!("D:(A;;FA;;;{sid})")).unwrap());
        let mut attendus = [comptes(&courant)[0], "SY", "BA"];
        attendus.sort_unstable();

        // Neuf ; puis déjà là, avec une copie qui avait hérité.
        for deja in [false, true] {
            let dossier = parent.join(format!("ailleurs-{deja}"));
            let copie = dossier.join("17").join("notes.md");
            if deja {
                fs::create_dir_all(copie.parent().unwrap()).unwrap();
                fs::write(&copie, "abc").unwrap();
                assert!(droits(&copie).contains(";;;AU)"));
            }
            dossier_prive(&dossier).unwrap();
            assert!(droits(&dossier).starts_with("D:P"), "{}", droits(&dossier));
            fs::create_dir_all(copie.parent().unwrap()).unwrap();
            fs::write(&copie, "abc").unwrap();
            for chemin in [&dossier, &dossier.join("17"), &copie] {
                assert_eq!(comptes(&droits(chemin)), attendus);
            }
            // Encore, sans rien changer.
            dossier_prive(&dossier).unwrap();
            assert_eq!(fs::read_to_string(&copie).unwrap(), "abc");
        }
        assert_eq!(droits(&parent), avant);
    }
}
