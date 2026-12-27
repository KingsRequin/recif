//! Aides aux essais : fenêtres Windows d'essai, noms et dossiers temporaires, jonctions, fiches de
//! corbeille. Les essais de ce paquet voient tout ; ceux des autres paquets (l'exe, les tests
//! d'intégration), qui prennent la fonctionnalité `garde-essais`, voient les aides publiques.

mod profil;

use std::ffi::{OsString, c_void};
#[cfg(test)]
use std::fs;

use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use recif_core::corbeille::Fiche;
use recif_core::entree::millisecondes_unix;

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Storage::FileSystem::GetShortPathNameW;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenThread, SuspendThread, THREAD_SUSPEND_RESUME,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GW_CHILD, GetForegroundWindow, GetWindow,
    GetWindowThreadProcessId, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

pub(crate) use profil::deplace;
pub use profil::{ProfilDEssai, disque_absent, fait_a_part};

/// Les essais se lancent pendant que l'utilisateur travaille : la fenêtre au premier plan du
/// système n'appartient jamais au processus de test. À vérifier juste après chaque affichage,
/// agrandissement ou changement de place d'une fenêtre d'essai. Ce que fait l'utilisateur (passer
/// d'une fenêtre à l'autre) n'y change rien.
#[track_caller]
pub fn jamais_au_premier_plan(quoi: &str) {
    let mut processus = 0;
    // SAFETY: simples lectures ; sans fenêtre au premier plan, le processus lu reste 0.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut processus)) };
    // SAFETY: simple lecture.
    let nous = unsafe { GetCurrentProcessId() };
    assert_ne!(
        processus, nous,
        "{quoi} : une fenêtre du processus de test a pris le premier plan du système"
    );
}

/// Une fenêtre de premier niveau de 800 × 600, jamais montrée, pour porter une fenêtre enfant
/// d'essai : rien de ce qui se dessine dessous ne paraît. Détruite à son lâcher.
pub struct ParentCache(HWND);

impl ParentCache {
    pub fn nouveau() -> Self {
        // SAFETY: classe du système, chaînes statiques, ni parent ni menu.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Récif — essai"),
                WS_POPUP,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
        }
        .expect("fenêtre d'essai");
        Self(hwnd)
    }

    pub fn hwnd(&self) -> isize {
        self.0.0 as isize
    }

    pub fn a_un_enfant(&self) -> bool {
        // SAFETY: simple lecture de notre fenêtre.
        unsafe { GetWindow(self.0, GW_CHILD) }.is_ok()
    }
}

impl Drop for ParentCache {
    fn drop(&mut self) {
        // SAFETY: notre fenêtre, sur son fil.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Sert les fenêtres de ce fil, comme celui de l'interface, en attendant leurs messages 2 ms au plus.
pub fn pomper() {
    let mut message = MSG::default();
    // SAFETY: pompe ordinaire des messages de ce fil, structure locale.
    unsafe {
        MsgWaitForMultipleObjectsEx(None, 2, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

/// Suspend pour toujours le fil de la fenêtre que porte `parent`, celle d'un processus d'essai :
/// elle se fige, comme prise dans un pilote graphique.
pub fn figer_la_fenetre_portee(parent: isize) {
    // SAFETY: des numéros que Windows vérifie ; la poignée du fil, laissée ouverte, finit avec
    // l'essai.
    unsafe {
        let portee = GetWindow(HWND(parent as *mut c_void), GW_CHILD).expect("une fenêtre portée");
        let fil = GetWindowThreadProcessId(portee, None);
        let fil = OpenThread(THREAD_SUSPEND_RESUME, false, fil).expect("son fil");
        assert_ne!(SuspendThread(fil), u32::MAX);
    }
}

/// Les octets de la fiche `$I…` qu'écrit Windows (version 2) pour un élément jeté de `origine` le
/// `filetime` : de quoi fabriquer une fausse corbeille.
pub fn fiche_de_corbeille(origine: &Path, filetime: u64, taille: u64) -> Vec<u8> {
    let fiche = Fiche {
        origine: origine.to_path_buf(),
        supprime_ms: millisecondes_unix(filetime),
        taille,
    };
    fiche.octets()
}

/// Un nom qui n'est pas de l'Unicode valide (une moitié de paire isolée).
#[cfg(test)]
pub(crate) fn nom_casse() -> OsString {
    OsString::from_wide(&[
        u16::from(b'c'),
        0xD800,
        u16::from(b'.'),
        u16::from(b't'),
        u16::from(b'x'),
        u16::from(b't'),
    ])
}

/// Donne `taille` à ce fichier, creux : ce qui n'y est pas écrit n'occupe rien sur le disque.
pub fn creuser(chemin: &Path, taille: u64) {
    /// Rend creux un fichier ouvert (winioctl.h).
    const FSCTL_SET_SPARSE: u32 = 0x9_00C4;
    let fichier = std::fs::OpenOptions::new()
        .write(true)
        .open(chemin)
        .unwrap();
    let mut rendus = 0;
    // SAFETY: poignée vivante ; cette commande ne prend ni ne rend rien.
    unsafe {
        DeviceIoControl(
            HANDLE(fichier.as_raw_handle()),
            FSCTL_SET_SPARSE,
            None,
            0,
            None,
            0,
            Some(&mut rendus),
            None,
        )
    }
    .unwrap();
    fichier.set_len(taille).unwrap();
    fichier.sync_all().unwrap();
}

/// Crée la jonction `lien` vers le dossier `cible`, chemin absolu ([`crate::jonction::creer`]),
/// ou panique.
#[track_caller]
pub fn jonction(lien: &Path, cible: &Path) {
    if let Err(e) = crate::jonction::creer(lien, cible) {
        panic!(
            "la jonction {} vers {} : {e}",
            lien.display(),
            cible.display()
        );
    }
}

/// Désormais, `dossier` accepte un dossier neuf, mais aucun fichier, comme la racine de `C:\` pour un compte ordinaire. Ce qui y
/// est déjà, et ce que portent ses sous-dossiers, n'y perd rien.
#[track_caller]
pub fn refuser_les_fichiers(dossier: &Path) {
    // `FILE_ADD_FILE` refusé à tous, sur ce dossier seul ; le reste permis, et hérité.
    crate::copie_ouverte::imposer(dossier, "D:P(D;;0x2;;;WD)(A;OICI;FA;;;WD)").unwrap();
}

/// Le chemin d'un dossier qui existe, sous son nom long et sans `\\?\` : Windows rend les chemins
/// sous leur nom long, alors que `%TEMP%` peut être un nom court (`PETITR~1`).
#[cfg(test)]
pub(crate) fn nom_long(dossier: &Path) -> PathBuf {
    let canonique = fs::canonicalize(dossier).unwrap();
    let texte = canonique.to_str().unwrap();
    PathBuf::from(texte.strip_prefix(r"\\?\").unwrap_or(texte))
}

/// Le nom court 8.3 que le volume donne à `chemin`, s'il en donne un.
pub fn nom_court(chemin: &Path) -> Option<PathBuf> {
    let large = crate::liste::vers_wide(chemin.as_os_str());
    let mut court = vec![0u16; 1024];
    // SAFETY: `large` est terminé par 0 ; `court` est un tampon de la taille passée.
    let n = unsafe { GetShortPathNameW(PCWSTR(large.as_ptr()), Some(&mut court)) } as usize;
    let court = PathBuf::from(OsString::from_wide(court.get(..n)?));
    (n > 0 && court != chemin).then_some(court)
}
