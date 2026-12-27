//! Le menu contextuel de Windows (« Plus d'options », Maj+clic droit) : celui des éléments
//! choisis ou du fond d'un dossier, rempli par le shell et ses extensions (7-Zip, PowerToys…),
//! montré au point du clic.
//!
//! Tout se fait sur le fil de l'interface, déjà en STA (R121) : préparer, remplir, montrer et
//! exécuter un verbe. C'est une exception à R78 : rien n'y lit de dossier, et les extensions
//! demandent le fil de la fenêtre qui porte le menu. `TrackPopupMenuEx` est modal : il ne rend
//! la main qu'à la fermeture du menu. Pendant ce temps, les messages des sous-menus
//! (`WM_INITMENUPOPUP`, `WM_DRAWITEM`…) arrivent à cette fenêtre ; sa procédure (`chrome`) les
//! relaie au menu montré ([`relayer`]), sans quoi « Nouveau » et les sous-menus des extensions
//! resteraient vides.
//!
//! Les verbes que Récif fait lui-même (renommer, supprimer, couper, copier, coller : R59)
//! reviennent à l'appelant ([`Choix::Verbe`]) ; Windows exécute les autres. Le temps du menu et
//! de son entrée, le fil est en boucle modale ([`BoucleModale`]) : aucune fenêtre ne dessine, et
//! la boucle de l'interface attend. Un arrêt demandé (`--quit`) ferme le menu montré depuis un
//! autre fil ([`fermer_le_menu_montre`], R255).

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, CMF_CANRENAME, CMF_EXTENDEDVERBS, CMF_ITEMMENU, CMF_NORMAL,
    CMIC_MASK_CONTROL_DOWN, CMIC_MASK_PTINVOKE, CMIC_MASK_SHIFT_DOWN, CMINVOKECOMMANDINFO,
    CMINVOKECOMMANDINFOEX, GCS_VERBA, GCS_VERBW, IContextMenu, IContextMenu2, IContextMenu3,
    IShellFolder, SEE_MASK_UNICODE, SHBindToObject, SHGetDesktopFolder,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, GetMenuItemCount, GetMenuStringW, HMENU, MF_BYCOMMAND,
    PostMessageW, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_CANCELMODE,
    WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_MENUSELECT,
};
use windows_core::{Interface, PCSTR, PCWSTR, PSTR, w};

use crate::chrome::{BoucleModale, ModeDesApplis};
use crate::donnees::{ListeIds, tableau_du_shell};
use crate::erreurs::erreur_io;
use crate::liste::vers_wide;
#[cfg(any(test, feature = "garde-essais"))]
use crate::ouvrir::garde_des_lancements;
use crate::ouvrir::{chemin_pour_le_shell, exiger_present, sans_annulation};
use crate::presse_papiers;

/// Le premier et le dernier identifiant que le shell peut donner aux entrées du menu. 0 est
/// réservé : `TrackPopupMenuEx` le rend quand le menu se ferme sans choix.
const PREMIER: u32 = 1;
const DERNIER: u32 = 0x7FFF;

/// `CMIC_MASK_UNICODE`, que `windows` ne nomme pas : la même valeur que `SEE_MASK_UNICODE`
/// (`shobjidl_core.h`).
const CMIC_MASK_UNICODE: u32 = SEE_MASK_UNICODE;

/// Les verbes que Récif fait lui-même (R59) : il ne les laisse pas à Windows.
const VERBES_REPRIS: [&str; 5] = ["rename", "delete", "cut", "copy", "paste"];

/// Les autres noms que Windows donne aux verbes qui déplacent, suppriment, coupent ou renomment ; et le
/// formatage, qui efface tout d'un disque.
const VERBES_QUI_ENLEVENT: [&str; 8] = [
    "moveto",
    "windows.moveto",
    "windows.recycle",
    "windows.delete",
    "windows.permanentdelete",
    "windows.cut",
    "windows.rename",
    "format",
];

/// Ce que la personne a fait du menu de Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choix {
    /// Fermé sans rien choisir.
    Rien,
    /// Un verbe que Récif fait lui-même ([`repris`], en minuscules) ; `maj` : Maj était tenue au choix (`delete` supprime alors pour de bon).
    Verbe { verbe: String, maj: bool },
    /// Windows a exécuté l'entrée choisie.
    Fait,
    /// Windows n'a pas pu exécuter l'entrée choisie : son libellé (sans sa lettre soulignée),
    /// s'il se lit, et l'erreur. Une annulation (une boîte du verbe fermée) n'en est pas une.
    Rate {
        entree: Option<String>,
        erreur: String,
    },
}

/// Un menu de Windows préparé : son menu contextuel, le menu Win32 qu'il remplit, le dossier
/// où ses verbes s'exécutent et le nombre de ses éléments (0 : le fond). Le menu Win32 est
/// détruit avec lui.
pub struct MenuWindows {
    menu: IContextMenu,
    hmenu: Cell<HMENU>,
    dossier: PathBuf,
    elements: usize,
}

/// Prépare le menu des éléments `chemins` (`BindToHandler(BHID_SFUIObject)` sur leur tableau),
/// d'un ou de plusieurs dossiers (une vue à plat). Un élément parti est vu avant tout appel au shell
/// (`Absent`).
pub fn preparer(chemins: &[PathBuf]) -> io::Result<MenuWindows> {
    for chemin in chemins {
        exiger_present(chemin)?;
    }
    let pour_le_shell: Vec<PathBuf> = chemins
        .iter()
        .map(|chemin| PathBuf::from(chemin_pour_le_shell(chemin)))
        .collect();
    let mut dossiers = chemins.iter().map(|chemin| chemin.parent());
    let premier = dossiers.next().flatten();
    let menu = if dossiers.all(|dossier| dossier == premier) {
        let tableau = tableau_du_shell(&pour_le_shell, "le menu de Windows")?;
        // SAFETY: tableau valide, sans contexte de liaison.
        unsafe { tableau.BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject) }.map_err(erreur_io)?
    } else {
        objet_du_bureau(&pour_le_shell)?
    };
    let dossier = chemins
        .first()
        .and_then(|chemin| chemin.parent())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    Ok(MenuWindows::nouveau(menu, dossier, chemins.len()))
}

/// Le menu (`IContextMenu`) d'éléments de plusieurs dossiers. Leur tableau n'en a pas (`E_FAIL`) ; le
/// bureau, dont tout chemin du shell descend, en a un.
fn objet_du_bureau<T: Interface>(chemins: &[PathBuf]) -> io::Result<T> {
    let listes = chemins.iter().map(|chemin| ListeIds::de(chemin));
    let listes = listes.collect::<io::Result<Vec<_>>>()?;
    let pointeurs: Vec<_> = listes.iter().map(ListeIds::pointeur).collect();
    // SAFETY: listes absolues, donc relatives au bureau, valides tant que `listes` vit ; la fenêtre peut
    // être nulle.
    unsafe {
        SHGetDesktopFolder()
            .and_then(|bureau| bureau.GetUIObjectOf(HWND::default(), &pointeurs, None))
    }
    .map_err(erreur_io)
}

/// Prépare le menu du fond de `dossier` (`IShellFolder::CreateViewObject(IContextMenu)`) :
/// Nouveau, Coller, les commandes du fond ajoutées par les applis. La fenêtre `hwnd` porte ce
/// que le menu montrerait pendant sa préparation.
pub fn preparer_fond(dossier: &Path, hwnd: Option<isize>) -> io::Result<MenuWindows> {
    exiger_present(dossier)?;
    let liste = ListeIds::de(Path::new(&chemin_pour_le_shell(dossier)))?;
    // SAFETY: liste valide tant que `liste` vit ; lien depuis le bureau, sans contexte.
    let dossier_du_shell: IShellFolder =
        unsafe { SHBindToObject(None::<&IShellFolder>, liste.pointeur(), None::<&IBindCtx>) }
            .map_err(erreur_io)?;
    let proprietaire = HWND(hwnd.unwrap_or(0) as *mut c_void);
    // SAFETY: dossier valide ; la fenêtre peut être nulle.
    let menu: IContextMenu =
        unsafe { dossier_du_shell.CreateViewObject(proprietaire) }.map_err(erreur_io)?;
    Ok(MenuWindows::nouveau(menu, dossier.to_path_buf(), 0))
}

impl MenuWindows {
    fn nouveau(menu: IContextMenu, dossier: PathBuf, elements: usize) -> Self {
        Self {
            menu,
            hmenu: Cell::new(HMENU::default()),
            dossier,
            elements,
        }
    }

    /// Remplit un nouveau menu Win32 (`QueryContextMenu`, avec [`drapeaux`]), avec les verbes
    /// étendus (ceux de Maj+clic droit) si `etendu`. Rend son nombre d'entrées du premier niveau.
    pub fn remplir(&self, etendu: bool) -> io::Result<u32> {
        // SAFETY: simple création ; détruit par `Drop` ou au remplissage suivant.
        let hmenu = unsafe { CreatePopupMenu() }.map_err(erreur_io)?;
        detruire(self.hmenu.replace(hmenu));
        let drapeaux = drapeaux(self.elements, etendu);
        // SAFETY: menu Win32 vivant ; les identifiants restent dans `PREMIER..=DERNIER`.
        unsafe {
            self.menu
                .QueryContextMenu(hmenu, 0, PREMIER, DERNIER, drapeaux)
        }
        .ok()
        .map_err(erreur_io)?;
        // SAFETY: menu Win32 vivant.
        let n = unsafe { GetMenuItemCount(Some(hmenu)) };
        u32::try_from(n).map_err(|_| io::Error::last_os_error())
    }

    /// Le verbe de l'entrée `id`, tel que le shell le nomme (« properties », « rename »…), en
    /// Unicode, ou à défaut en ANSI, que de vieilles extensions sont seules à rendre ; `None` pour
    /// une entrée sans verbe, ou dont l'identifiant n'est pas de ceux donnés au shell (un sous-menu
    /// porte souvent 0 ou `0xFFFFFFFF`, que certaines extensions ne supportent pas de se voir
    /// demander).
    pub fn verbe(&self, id: u32) -> Option<String> {
        if !(PREMIER..=DERNIER).contains(&id) {
            return None;
        }
        let decalage = id - PREMIER;
        self.verbe_unicode(decalage)
            .or_else(|| self.verbe_ansi(decalage))
    }

    fn verbe_ansi(&self, decalage: u32) -> Option<String> {
        let mut tampon = [0u8; 256];
        // SAFETY: tampon vivant pendant l'appel, sa longueur en octets passée avec lui.
        unsafe {
            self.menu.GetCommandString(
                decalage as usize,
                GCS_VERBA,
                None,
                PSTR(tampon.as_mut_ptr()),
                tampon.len() as u32,
            )
        }
        .ok()?;
        let n = tampon.iter().position(|&c| c == 0).unwrap_or(tampon.len());
        // Un verbe est un nom de programme : hors de l'ASCII, il n'est aucun de ceux que Récif connaît.
        (n > 0).then(|| String::from_utf8_lossy(&tampon[..n]).into_owned())
    }

    fn verbe_unicode(&self, decalage: u32) -> Option<String> {
        let mut tampon = [0u16; 256];
        // SAFETY: tampon vivant pendant l'appel, sa longueur en caractères passée avec lui
        // (GCS_VERBW : des caractères larges, dans un tampon vu comme `PSTR`).
        unsafe {
            self.menu.GetCommandString(
                decalage as usize,
                GCS_VERBW,
                None,
                PSTR(tampon.as_mut_ptr().cast()),
                tampon.len() as u32,
            )
        }
        .ok()?;
        let n = tampon.iter().position(|&c| c == 0).unwrap_or(tampon.len());
        (n > 0).then(|| String::from_utf16_lossy(&tampon[..n]))
    }

    /// Le libellé de l'entrée `id` (`GetMenuStringW`, sous-menus compris), tel que le menu le
    /// montre, sans sa lettre soulignée ni son raccourci ; `None` hors des identifiants du shell
    /// ou sans texte.
    pub fn libelle(&self, id: u32) -> Option<String> {
        if !(PREMIER..=DERNIER).contains(&id) {
            return None;
        }
        let mut tampon = [0u16; 256];
        // SAFETY: menu Win32 vivant (ou nul : 0 rendu), tampon vivant pendant l'appel.
        let n = unsafe { GetMenuStringW(self.hmenu.get(), id, Some(&mut tampon), MF_BYCOMMAND) };
        let n = usize::try_from(n).ok()?.min(tampon.len());
        let libelle = sans_marques(&String::from_utf16_lossy(&tampon[..n]));
        (!libelle.is_empty()).then_some(libelle)
    }

    /// Exécute l'entrée `id` (`InvokeCommand`), au point `ecran`, avec Ctrl et Maj tels qu'au
    /// choix, dans le dossier du menu ; `hwnd` porte ce que le verbe montre. Une annulation
    /// (une boîte du verbe fermée) n'est pas une erreur.
    fn executer(
        &self,
        id: u32,
        hwnd: isize,
        ecran: (i32, i32),
        ctrl: bool,
        maj: bool,
    ) -> io::Result<()> {
        let decalage = (id - PREMIER) as usize;
        let dossier = vers_wide(&chemin_pour_le_shell(&self.dossier));
        let mut masque = CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE;
        if ctrl {
            masque |= CMIC_MASK_CONTROL_DOWN;
        }
        if maj {
            masque |= CMIC_MASK_SHIFT_DOWN;
        }
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: masque,
            hwnd: HWND(hwnd as *mut c_void),
            // Un rang plutôt qu'un nom : `MAKEINTRESOURCE(decalage)`.
            lpVerb: PCSTR(decalage as *const u8),
            lpVerbW: PCWSTR(decalage as *const u16),
            lpDirectoryW: PCWSTR(dossier.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: POINT {
                x: ecran.0,
                y: ecran.1,
            },
            ..Default::default()
        };
        #[cfg(any(test, feature = "garde-essais"))]
        garde_des_lancements(format_args!(
            "l'entrée {id} du menu de Windows ({})",
            self.dossier.display()
        ));
        // SAFETY: `info` est complet, sa taille posée, et sa chaîne vit pendant l'appel ;
        // `CMINVOKECOMMANDINFOEX` commence comme `CMINVOKECOMMANDINFO`.
        sans_annulation(unsafe {
            self.menu
                .InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>())
        })
    }
}

impl Drop for MenuWindows {
    fn drop(&mut self) {
        detruire(self.hmenu.get());
    }
}

/// Détruit le menu Win32 `hmenu`, s'il y en a un.
fn detruire(hmenu: HMENU) {
    if !hmenu.is_invalid() {
        // SAFETY: menu créé par `remplir`, détruit une seule fois. Un échec ne laisse qu'une
        // poignée perdue.
        let _ = unsafe { DestroyMenu(hmenu) };
    }
}

/// Montre le menu rempli au point `ecran` (pixels de l'écran), porté par la fenêtre `hwnd` du
/// fil courant, jusqu'à sa fermeture. Un verbe que Récif fait lui-même revient en
/// [`Choix::Verbe`] ; les autres sont exécutés par Windows ([`Choix::Fait`], ou
/// [`Choix::Rate`]). Le menu et son entrée tournent en boucle modale sur `hwnd`. `tout_garder` : voir
/// [`repris`].
pub fn montrer(
    menu: &MenuWindows,
    hwnd: isize,
    ecran: (i32, i32),
    tout_garder: bool,
) -> io::Result<Choix> {
    let hmenu = menu.hmenu.get();
    if hmenu.is_invalid() {
        return Err(io::Error::other("le menu de Windows n'a pas été rempli"));
    }
    #[cfg(any(test, feature = "garde-essais"))]
    garde_des_lancements(format_args!(
        "le menu de Windows ({})",
        menu.dossier.display()
    ));
    // Jusqu'à la fin de l'entrée choisie, qui peut montrer une boîte modale dans ce fil (R195).
    let _modale = BoucleModale::commencer();
    let id = {
        let _relais = Relais::poser(&menu.menu);
        let _montre = MenuMontre::poser(hwnd);
        // SAFETY: menu Win32 vivant, fenêtre de ce fil ; modal, il rend l'entrée choisie (0 :
        // aucune, ou menu fermé par `fermer_le_menu_montre`).
        unsafe {
            TrackPopupMenuEx(
                hmenu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                ecran.0,
                ecran.1,
                HWND(hwnd as *mut c_void),
                None,
            )
        }
        .0 as u32
    };
    // 0 : fermé sans choix. Les entrées du shell ont toutes un identifiant de sa plage.
    if !(PREMIER..=DERNIER).contains(&id) {
        return Ok(Choix::Rien);
    }
    // L'état des touches au moment du choix : celui du dernier message lu par le menu.
    let (ctrl, maj) = (tenue(VK_CONTROL), tenue(VK_SHIFT));
    if let Some(verbe) = menu.verbe(id).map(|v| v.to_lowercase())
        && repris(&verbe, tout_garder, presse_papiers::a_des_fichiers)
    {
        return Ok(Choix::Verbe { verbe, maj });
    }
    Ok(issue(menu.executer(id, hwnd, ecran, ctrl, maj), || {
        menu.libelle(id)
    }))
}

/// La fenêtre qui porte le menu montré, le temps de `TrackPopupMenuEx` ; 0 sans menu. Un seul
/// à la fois : tous se montrent sur le fil de l'interface, et le menu est modal.
static PORTEUR_DU_MENU: AtomicIsize = AtomicIsize::new(0);

/// Le menu montré, que [`fermer_le_menu_montre`] peut fermer d'un autre fil ; la garde l'efface
/// à sa destruction, même après une panique.
pub(crate) struct MenuMontre;

impl MenuMontre {
    /// Note que la fenêtre `hwnd` porte le menu montré.
    pub(crate) fn poser(hwnd: isize) -> Self {
        PORTEUR_DU_MENU.store(hwnd, Ordering::SeqCst);
        Self
    }
}

impl Drop for MenuMontre {
    fn drop(&mut self) {
        PORTEUR_DU_MENU.store(0, Ordering::SeqCst);
    }
}

/// Ferme le menu de Windows montré, s'il y en a un, depuis n'importe quel fil (R255) :
/// `WM_CANCELMODE` posté à la fenêtre qui le porte, que sa procédure par défaut traite en
/// fermant le menu (ce que la documentation d'`EndMenu` conseille hors du fil du menu, `EndMenu`
/// ne fermant que celui du fil appelant). `TrackPopupMenuEx` rend alors 0, comme un menu fermé
/// sans choix : rien n'est exécuté. Ni touche ni clic simulés. Vrai si un menu était montré.
/// Une entrée déjà choisie, et la boîte qu'elle montre peut-être (R195), ne se ferment pas.
pub fn fermer_le_menu_montre() -> bool {
    let hwnd = PORTEUR_DU_MENU.load(Ordering::SeqCst);
    if hwnd == 0 {
        return false;
    }
    // SAFETY: simple message posté, sans pointeur ; fermé entre-temps, le menu n'en voit rien,
    // et sa fenêtre traite le message comme un abandon de capture.
    unsafe {
        PostMessageW(
            Some(HWND(hwnd as *mut c_void)),
            WM_CANCELMODE,
            WPARAM(0),
            LPARAM(0),
        )
    }
    .is_ok()
}

/// Ce que devient l'entrée exécutée : faite, ou ratée avec son libellé (`entree`, lu seulement
/// alors) et l'erreur.
fn issue(execution: io::Result<()>, entree: impl FnOnce() -> Option<String>) -> Choix {
    match execution {
        Ok(()) => Choix::Fait,
        Err(erreur) => Choix::Rate {
            entree: entree(),
            erreur: erreur.to_string(),
        },
    }
}

/// Le libellé d'une entrée de menu tel qu'il se lit : sans le « & » qui souligne sa lettre
/// (« && » est un « & »), ni le raccourci qui suit la tabulation.
fn sans_marques(libelle: &str) -> String {
    let avant_le_raccourci = libelle.split('\t').next().unwrap_or_default();
    let mut lu = String::with_capacity(avant_le_raccourci.len());
    let mut caracteres = avant_le_raccourci.chars();
    while let Some(c) = caracteres.next() {
        match c {
            '&' => lu.extend(caracteres.next()),
            autre => lu.push(autre),
        }
    }
    lu.trim().to_owned()
}

/// Vrai si la touche `touche` était tenue au dernier message lu.
fn tenue(touche: VIRTUAL_KEY) -> bool {
    // SAFETY: simple lecture.
    let etat = unsafe { GetKeyState(i32::from(touche.0)) };
    etat < 0
}

/// Le point `client` de la fenêtre `hwnd` (pixels physiques), sur l'écran ; tel quel si la
/// fenêtre n'est plus.
pub fn a_l_ecran(hwnd: isize, client: (i32, i32)) -> (i32, i32) {
    let mut point = POINT {
        x: client.0,
        y: client.1,
    };
    // SAFETY: simple conversion dans une variable locale.
    if unsafe { ClientToScreen(HWND(hwnd as *mut c_void), &mut point) }.as_bool() {
        (point.x, point.y)
    } else {
        client
    }
}

/// Le menu montré, pour le relais de ses messages : ses interfaces 3 et 2, s'il les a.
struct Relais {
    trois: Option<IContextMenu3>,
    deux: Option<IContextMenu2>,
}

thread_local! {
    /// Le menu montré sur ce fil, le temps de `TrackPopupMenuEx`.
    static RELAIS: RefCell<Option<Relais>> = const { RefCell::new(None) };
}

impl Relais {
    /// Pose `menu` à relayer ; la garde rendue l'efface à sa destruction.
    fn poser(menu: &IContextMenu) -> GardeDuRelais {
        let relais = Relais {
            trois: menu.cast().ok(),
            deux: menu.cast().ok(),
        };
        RELAIS.with(|r| *r.borrow_mut() = Some(relais));
        GardeDuRelais
    }
}

/// Efface le menu à relayer à sa destruction, même après une panique.
struct GardeDuRelais;

impl Drop for GardeDuRelais {
    fn drop(&mut self) {
        RELAIS.with(|r| *r.borrow_mut() = None);
    }
}

/// Relaie au menu montré un message de ses sous-menus (`WM_INITMENUPOPUP`, `WM_DRAWITEM`,
/// `WM_MEASUREITEM`, `WM_MENUCHAR`, `WM_MENUSELECT`), arrivé à la fenêtre qui le porte : par
/// `IContextMenu3::HandleMenuMsg2`, sinon `IContextMenu2::HandleMenuMsg`. `None` sans menu
/// montré, pour un autre message, ou si le menu ne l'a pas traité : la fenêtre le traite alors
/// elle-même. Appelée par la procédure de `chrome`.
pub(crate) fn relayer(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if !matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR | WM_MENUSELECT
    ) {
        return None;
    }
    // Les interfaces sortent de la cellule avant l'appel : le menu peut envoyer d'autres
    // messages pendant qu'il traite celui-ci.
    let (trois, deux) = RELAIS.with(|r| {
        r.borrow()
            .as_ref()
            .map(|relais| (relais.trois.clone(), relais.deux.clone()))
    })?;
    if let Some(trois) = trois {
        let mut resultat = LRESULT(0);
        // SAFETY: message en cours, transmis tel quel ; le résultat va dans une variable locale.
        unsafe { trois.HandleMenuMsg2(msg, wparam, lparam, Some(&mut resultat)) }.ok()?;
        return Some(resultat);
    }
    // SAFETY: message en cours, transmis tel quel.
    unsafe { deux?.HandleMenuMsg(msg, wparam, lparam) }.ok()?;
    Some(LRESULT(0))
}

/// Les drapeaux de `QueryContextMenu` pour un menu de `elements` éléments (0 : le fond), avec
/// les verbes étendus si `etendu` (R191). Celui des éléments est demandé comme l'Explorateur le
/// fait (`CMF_ITEMMENU`) ; « Renommer » (`CMF_CANRENAME`) seulement pour un élément seul, comme
/// dans le menu maison : pour plusieurs, le `rename` de Windows chercherait la vue de la
/// fenêtre propriétaire, que Récif n'a pas. Le fond n'a rien à renommer.
fn drapeaux(elements: usize, etendu: bool) -> u32 {
    let des_elements = if elements > 0 { CMF_ITEMMENU } else { 0 };
    let renommer = if elements == 1 { CMF_CANRENAME } else { 0 };
    CMF_NORMAL | des_elements | renommer | if etendu { CMF_EXTENDEDVERBS } else { 0 }
}

/// Vrai si Récif reprend le verbe `verbe` (R59). Coller seulement si le presse-papiers porte
/// des fichiers (`fichiers_a_coller`, demandé pour lui seul) : sinon (une pièce jointe
/// d'Outlook ou de Discord, des fichiers virtuels sans `CF_HDROP`), Windows sait les coller, et
/// Récif non (R199).
///
/// `tout_garder` : rien de ce que le menu vise ne doit quitter sa place ni changer de nom (R1201), et les
/// autres verbes de Windows qui le feraient sont repris aussi.
pub fn repris(verbe: &str, tout_garder: bool, fichiers_a_coller: impl FnOnce() -> bool) -> bool {
    (tout_garder && VERBES_QUI_ENLEVENT.contains(&verbe))
        || (VERBES_REPRIS.contains(&verbe) && (verbe != "paste" || fichiers_a_coller()))
}

/// Les Windows où les fonctions sans nom du mode sombre des menus sont connues : du premier (10 1903), avant lequel
/// leurs numéros sont d'autres fonctions, ou rien, au dernier où elles ont été essayées
/// (`le_fond_d_un_menu_suit_la_teinte_forcee`). Au-delà, elles doivent encore répondre comme prévu.
const BUILDS_CONNUS: RangeInclusive<u32> = 18_362..=26_300;

/// `RtlGetVersion` de ntdll.dll : la vraie version du système (`GetVersionExW` ment aux
/// programmes que leur manifeste ne déclare pas compatibles).
type LireLaVersion = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;

/// Le numéro de version (build) de Windows, ou `None` s'il ne se lit pas.
fn build_de_windows() -> Option<u32> {
    // SAFETY: ntdll.dll est chargée dans tout processus ; sa poignée n'est pas à libérer.
    let ntdll = unsafe { GetModuleHandleW(w!("ntdll.dll")) }.ok()?;
    // SAFETY: module chargé, nom terminé par 0.
    let lire = unsafe { GetProcAddress(ntdll, PCSTR(c"RtlGetVersion".as_ptr().cast())) }?;
    // SAFETY: signature documentée de `RtlGetVersion`.
    let lire =
        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, LireLaVersion>(lire) };
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: structure complète, sa taille posée ; 0 : STATUS_SUCCESS.
    (unsafe { lire(&mut version) } == 0).then_some(version.dwBuildNumber)
}

/// `SetPreferredAppMode`, `FlushMenuThemes` et `RefreshImmersiveColorPolicyState` d'uxtheme.dll,
/// sans nom : par leur numéro (135, 136 et 104, depuis Windows 10 1903). Interface non
/// documentée (R185).
type PreferredAppMode = unsafe extern "system" fn(i32) -> i32;
type SansArgument = unsafe extern "system" fn();

/// Les valeurs de `PreferredAppMode`, relevées dans win32-darkmode de ysc3839 (`DarkMode.h`) et vérifiées sur
/// Windows 11 en dessinant le fond d'un menu en mémoire (R2870). `AllowDark` : les menus suivent le mode
/// des applis de Windows.
const AUTORISER_LE_SOMBRE: i32 = 1;
/// `ForceDark` et `ForceLight` : sombres ou clairs, quel que soit ce mode.
const FORCER_LE_SOMBRE: i32 = 2;
const FORCER_LE_CLAIR: i32 = 3;

/// La teinte des menus de Windows : celle que l'appli veut, et la valeur posée.
#[derive(Debug, Default)]
struct Teinte {
    sombre: Option<bool>,
    posee: Option<i32>,
}

/// Les fonctions du mode sombre des menus.
#[derive(Clone, Copy)]
struct ModeSombre {
    /// `SetPreferredAppMode` (n° 135).
    preferer: PreferredAppMode,
    /// `FlushMenuThemes` (n° 136) : les menus suivants relisent leur thème.
    vider: SansArgument,
    /// `RefreshImmersiveColorPolicyState` (n° 104) : relit le mode des applis.
    relire: SansArgument,
}

impl ModeSombre {
    /// Vrai si `preferer` rend le mode d'avant, comme `SetPreferredAppMode`. Les menus suivent alors Windows.
    ///
    /// # Safety
    /// Les fonctions ont leur signature ([`fonctions_du_mode_sombre`]).
    unsafe fn repond_comme_prevu(&self) -> bool {
        // SAFETY: voir plus haut.
        let [avant, puis] = [(); 2].map(|()| unsafe { (self.preferer)(AUTORISER_LE_SOMBRE) });
        // Une fonction qui rendrait toujours 1 passerait ici ; un troisième mode la démasque.
        // SAFETY: idem.
        let [avant_le_clair, clair] =
            [FORCER_LE_CLAIR, AUTORISER_LE_SOMBRE].map(|mode| unsafe { (self.preferer)(mode) });
        (0..=FORCER_LE_CLAIR).contains(&avant)
            && [puis, avant_le_clair, clair]
                == [AUTORISER_LE_SOMBRE, AUTORISER_LE_SOMBRE, FORCER_LE_CLAIR]
    }
}

impl Teinte {
    /// La valeur à poser. Avec le contraste élevé, les menus restent à Windows (R2827).
    fn voulue(&self, contraste_eleve: bool) -> i32 {
        match self.sombre {
            Some(true) if !contraste_eleve => FORCER_LE_SOMBRE,
            Some(false) if !contraste_eleve => FORCER_LE_CLAIR,
            _ => AUTORISER_LE_SOMBRE,
        }
    }

    /// Ce qu'il faut poser pour accorder les menus suivants à la teinte voulue ; `None` si elle l'est déjà.
    fn accorder(&mut self, contraste_eleve: bool) -> Option<i32> {
        let voulue = self.voulue(contraste_eleve);
        (self.posee.replace(voulue) != Some(voulue)).then_some(voulue)
    }

    /// De même quand le mode des applis de Windows a changé : des menus qui le suivent se revident (R196).
    fn suivre_windows(&mut self, contraste_eleve: bool) -> Option<i32> {
        if self.voulue(contraste_eleve) == AUTORISER_LE_SOMBRE {
            self.posee = None;
        }
        self.accorder(contraste_eleve)
    }
}

/// Pose ce que `calcul` demande, une fois `teinte` rendue : un message que Windows enverrait pendant ces appels
/// ramènerait ici, sur le même fil. Le mode est posé, relu, puis les thèmes des menus sont vidés (R185) ; sans relire,
/// le premier menu garderait le mode lu au démarrage du processus.
///
/// # Safety
/// Les fonctions de `mode` ont leur signature ([`fonctions_du_mode_sombre`]).
unsafe fn appliquer(
    teinte: &Mutex<Teinte>,
    mode: &ModeSombre,
    calcul: impl FnOnce(&mut Teinte) -> Option<i32>,
) {
    let a_poser = calcul(&mut teinte.lock().unwrap_or_else(PoisonError::into_inner));
    if let Some(valeur) = a_poser {
        // SAFETY: voir plus haut.
        unsafe {
            (mode.preferer)(valeur);
            (mode.relire)();
            (mode.vider)();
        }
    }
}

/// Les fonctions du mode sombre des menus, ou ce qui manque.
fn fonctions_du_mode_sombre() -> Result<ModeSombre, String> {
    let build = build_de_windows().ok_or("la version de Windows ne se lit pas")?;
    let premier = BUILDS_CONNUS.start();
    if build < *premier {
        return Err(format!(
            "Windows {build} n'a pas le mode sombre des menus (build {premier} au moins)"
        ));
    }
    // SAFETY: bibliothèque du système, chargée depuis System32 seulement ; jamais libérée (elle
    // l'est déjà par Windows pour toute fenêtre à thème).
    let module = unsafe { LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(|e| format!("uxtheme.dll ne se charge pas ({e})"))?;
    let numero = |n: usize, nom: &str| {
        // SAFETY: module chargé ; un numéro, pas un nom (`MAKEINTRESOURCEA`).
        unsafe { GetProcAddress(module, PCSTR(n as *const u8)) }
            .ok_or_else(|| format!("uxtheme.dll n'a pas {nom} (n° {n})"))
    };
    let preferer = numero(135, "SetPreferredAppMode")?;
    let vider = numero(136, "FlushMenuThemes")?;
    let relire = numero(104, "RefreshImmersiveColorPolicyState")?;
    // SAFETY: signatures de ces numéros depuis Windows 10 1903 (R185), vérifié ci-dessus.
    let mode = unsafe {
        ModeSombre {
            preferer: std::mem::transmute::<unsafe extern "system" fn() -> isize, PreferredAppMode>(
                preferer,
            ),
            vider: std::mem::transmute::<unsafe extern "system" fn() -> isize, SansArgument>(vider),
            relire: std::mem::transmute::<unsafe extern "system" fn() -> isize, SansArgument>(
                relire,
            ),
        }
    };
    // SAFETY: la même signature, supposée d'un Windows plus récent que ceux connus : celle qui rend un entier.
    if !BUILDS_CONNUS.contains(&build) && !unsafe { mode.repond_comme_prevu() } {
        return Err(format!(
            "le mode sombre des menus de Windows {build} n'est plus celui que Récif connaît"
        ));
    }
    Ok(mode)
}

/// Les fonctions du mode sombre des menus, une fois cherchées ; `None` s'il manque quelque chose.
static MODE_SOMBRE: OnceLock<Option<ModeSombre>> = OnceLock::new();
static TEINTE: Mutex<Teinte> = Mutex::new(Teinte {
    sombre: None,
    posee: None,
});

/// Cherche de quoi teindre les menus, une fois. Rend alors ce qui manque pour cela, à écrire au journal : leur teinte
/// reste celle de Windows.
fn chercher_le_mode_sombre() -> Option<String> {
    let mut manque = None;
    MODE_SOMBRE.get_or_init(|| {
        fonctions_du_mode_sombre()
            .inspect_err(|e| {
                manque = Some(format!(
                    "Menu de Windows : {e} ; il garde la teinte de Windows"
                ));
            })
            .ok()
    });
    manque
}

/// Pose ce que `calcul` demande, si l'on a de quoi.
fn avec_la_teinte(calcul: impl FnOnce(&mut Teinte) -> Option<i32>) {
    if let Some(Some(mode)) = MODE_SOMBRE.get() {
        // SAFETY: fonctions trouvées par leur numéro, appelées avec leur signature.
        unsafe { appliquer(&TEINTE, mode, calcul) };
    }
}

/// Avant chaque menu de Windows. Rend ce qui manque pour le teindre, la première fois.
pub fn preparer_la_teinte() -> Option<String> {
    let manque = chercher_le_mode_sombre();
    let contraste_eleve = ModeDesApplis::lire().contraste_eleve;
    avec_la_teinte(|teinte| teinte.accorder(contraste_eleve));
    manque
}

/// Les menus suivants, et ce que Windows teint comme eux dans ce processus, sont sombres ou clairs quel que soit le mode
/// des applis de Windows (R2826). Dès maintenant sur un Windows connu ; sur un plus récent, au premier menu, dont un
/// échec ne coûterait que lui. Rend ce qui manque, la première fois.
pub fn teindre(sombre: bool) -> Option<String> {
    TEINTE.lock().unwrap_or_else(PoisonError::into_inner).sombre = Some(sombre);
    let connu = build_de_windows().is_some_and(|build| BUILDS_CONNUS.contains(&build));
    let manque = connu.then(chercher_le_mode_sombre).flatten();
    let contraste_eleve = ModeDesApplis::lire().contraste_eleve;
    avec_la_teinte(|teinte| teinte.accorder(contraste_eleve));
    manque
}

/// Le mode des applis de Windows a changé, ou son contraste élevé.
pub(crate) fn revoir_la_teinte(contraste_eleve: bool) {
    avec_la_teinte(|teinte| teinte.suivre_windows(contraste_eleve));
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::thread;

    use windows::Win32::Foundation::E_NOTIMPL;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::UI::Shell::IContextMenu_Impl;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetMenuItemInfoW, HWND_MESSAGE, MENUITEMINFOW, MIIM_ID,
        MSG, PM_REMOVE, PeekMessageW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_NULL,
    };
    use windows_core::{HRESULT, Result, implement};

    use super::*;
    use crate::com::ComSta;
    use crate::donnees::lire_fichiers;
    use crate::essais::{jamais_au_premier_plan, nom_long};
    use crate::incidents::message_de_panique;
    use crate::ouvrir::{GARDE_FOU_DES_LANCEMENTS, chemin_absent};

    /// Les identifiants des entrées du premier niveau du menu rempli.
    fn ids(menu: &MenuWindows) -> Vec<u32> {
        let hmenu = menu.hmenu.get();
        // SAFETY: menu rempli, vivant tant que `menu` vit.
        let n = unsafe { GetMenuItemCount(Some(hmenu)) };
        (0..u32::try_from(n).unwrap())
            .filter_map(|position| {
                let mut info = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_ID,
                    ..Default::default()
                };
                // SAFETY: `info` est une structure complète, sa taille posée.
                unsafe { GetMenuItemInfoW(hmenu, position, true, &mut info) }.ok()?;
                Some(info.wID)
            })
            .collect()
    }

    /// Les verbes des entrées du premier niveau du menu rempli.
    fn verbes(menu: &MenuWindows) -> Vec<String> {
        ids(menu)
            .into_iter()
            .filter_map(|id| menu.verbe(id))
            .collect()
    }

    /// Un fichier présent dans un dossier temporaire.
    fn fichier() -> (tempfile::TempDir, PathBuf) {
        let racine = tempfile::tempdir().unwrap();
        let fichier = racine.path().join("x.txt");
        std::fs::write(&fichier, "x").unwrap();
        (racine, fichier)
    }

    #[test]
    fn menu_windows_de_plusieurs_dossiers() {
        // Une vue à plat en choisit dans plusieurs sous-dossiers.
        let _com = ComSta::initialiser();
        let (racine, premier) = fichier();
        let second = racine.path().join("sous").join("x.txt");
        std::fs::create_dir(second.parent().unwrap()).unwrap();
        std::fs::write(&second, "x").unwrap();
        let chemins = [premier, second].map(|chemin| nom_long(&chemin));
        // Le menu ne dit pas ses fichiers : l'objet de données tiré des mêmes identifiants les dit.
        let donnees: IDataObject = objet_du_bureau(&chemins).unwrap();
        assert_eq!(lire_fichiers(&donnees).unwrap().unwrap().chemins, chemins);
        let menu = preparer(&chemins).unwrap();
        assert!(menu.remplir(false).unwrap() > 0);
        let verbes = verbes(&menu);
        for verbe in ["properties", "delete", "copy"] {
            assert!(verbes.iter().any(|v| v == verbe), "{verbe} : {verbes:?}");
        }
    }

    #[test]
    fn menu_windows_d_un_fichier() {
        let _com = ComSta::initialiser();
        let (racine, fichier) = fichier();
        let menu = preparer(std::slice::from_ref(&fichier)).unwrap();
        assert_eq!(menu.dossier, racine.path());
        assert!(menu.remplir(false).unwrap() > 0);
        let verbes = verbes(&menu);
        assert!(verbes.iter().any(|v| v == "properties"), "{verbes:?}");
        // « Renommer » n'est là qu'avec `CMF_CANRENAME` : Récif le reprend (R184, R191).
        assert!(verbes.iter().any(|v| v == "rename"), "{verbes:?}");
        // Le libellé d'une entrée, tel que le menu le montre, sans sa lettre soulignée.
        let proprietes = ids(&menu)
            .into_iter()
            .find(|&id| menu.verbe(id).as_deref() == Some("properties"))
            .unwrap();
        let libelle = menu.libelle(proprietes).unwrap();
        assert!(!libelle.is_empty() && !libelle.contains('&'), "{libelle:?}");
        assert_eq!(menu.libelle(0), None);
        // Rempli de nouveau (Maj+clic droit) : un autre menu Win32, l'ancien détruit.
        let avant = menu.hmenu.get();
        assert!(menu.remplir(true).unwrap() > 0);
        assert_ne!(menu.hmenu.get(), avant);
        // Hors de ses identifiants (un sous-menu porte souvent 0 ou -1), aucun verbe, et
        // aucune extension interrogée : certaines ne le supportent pas.
        assert_eq!(menu.verbe(0), None);
        assert_eq!(menu.verbe(u32::MAX), None);
        assert_eq!(menu.verbe(DERNIER + 1), None);
        jamais_au_premier_plan("le menu de Windows");
    }

    /// L'extension d'un autre programme, dont les entrées ne disent leur verbe que sous certaines formes.
    #[implement(IContextMenu)]
    struct MenuDEssai {
        large: Option<&'static str>,
        ansi: Option<&'static [u8]>,
    }

    impl IContextMenu_Impl for MenuDEssai_Impl {
        fn QueryContextMenu(&self, _: HMENU, _: u32, _: u32, _: u32, _: u32) -> HRESULT {
            E_NOTIMPL
        }

        fn InvokeCommand(&self, _: *const CMINVOKECOMMANDINFO) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn GetCommandString(
            &self,
            _: usize,
            forme: u32,
            _: *const u32,
            nom: PSTR,
            place: u32,
        ) -> Result<()> {
            if forme == GCS_VERBW {
                let large = self.large.ok_or(E_NOTIMPL)?;
                let unites: Vec<u16> = large.encode_utf16().chain([0]).collect();
                assert!(unites.len() <= place as usize);
                // SAFETY: tampon de `place` caractères larges, assez long.
                unsafe { nom.0.cast::<u16>().copy_from(unites.as_ptr(), unites.len()) };
            } else {
                assert_eq!(forme, GCS_VERBA);
                let ansi = self.ansi.ok_or(E_NOTIMPL)?;
                assert!(ansi.len() < place as usize);
                // SAFETY: tampon de `place` octets, assez long pour le nom et son zéro.
                unsafe {
                    nom.0.copy_from(ansi.as_ptr(), ansi.len());
                    nom.0.add(ansi.len()).write(0);
                }
            }
            Ok(())
        }
    }

    #[test]
    fn un_verbe_dit_en_ansi_seulement_se_lit() {
        let verbe = |large, ansi| {
            let menu = MenuDEssai { large, ansi }.into();
            MenuWindows::nouveau(menu, PathBuf::new(), 1).verbe(PREMIER)
        };
        let delete = Some(&b"delete"[..]);
        assert_eq!(verbe(None, delete).as_deref(), Some("delete"));
        assert_eq!(verbe(Some(""), delete).as_deref(), Some("delete"));
        assert_eq!(verbe(Some("cut"), delete).as_deref(), Some("cut"));
        assert_eq!(verbe(None, None), None);
        assert_eq!(verbe(Some(""), Some(b"")), None);
    }

    #[test]
    fn menu_windows_de_plusieurs_elements_sans_renommer() {
        // Comme le menu maison, « Renommer » n'est offert que pour un élément seul (R191) : le
        // `rename` de Windows chercherait la vue de la fenêtre propriétaire, qu'il n'y a pas.
        let _com = ComSta::initialiser();
        let (racine, fichier) = fichier();
        let autre = racine.path().join("y.txt");
        std::fs::write(&autre, "y").unwrap();
        let menu = preparer(&[fichier, autre]).unwrap();
        assert!(menu.remplir(false).unwrap() > 0);
        let verbes = verbes(&menu);
        assert!(verbes.iter().any(|v| v == "delete"), "{verbes:?}");
        assert!(!verbes.iter().any(|v| v == "rename"), "{verbes:?}");
        jamais_au_premier_plan("le menu de Windows");
    }

    #[test]
    fn menu_windows_du_fond() {
        let _com = ComSta::initialiser();
        let racine = tempfile::tempdir().unwrap();
        let menu = preparer_fond(racine.path(), None).unwrap();
        assert!(menu.remplir(false).unwrap() > 0);
        // Le fond n'a rien à renommer : ni `CMF_CANRENAME` ni `CMF_ITEMMENU` (R191).
        let verbes = verbes(&menu);
        assert!(!verbes.iter().any(|v| v == "rename"), "{verbes:?}");
        jamais_au_premier_plan("le menu de Windows");
    }

    #[test]
    fn renommer_n_est_demande_que_pour_un_element() {
        // Le fond : rien de plus que `CMF_NORMAL` ; un élément : comme l'Explorateur, Renommer
        // compris ; plusieurs : sans Renommer (R191). Maj ajoute les verbes étendus.
        assert_eq!(drapeaux(0, false), CMF_NORMAL);
        assert_eq!(drapeaux(1, false), CMF_ITEMMENU | CMF_CANRENAME);
        assert_eq!(drapeaux(2, false), CMF_ITEMMENU);
        assert_eq!(drapeaux(2, true), CMF_ITEMMENU | CMF_EXTENDEDVERBS);
        assert_eq!(drapeaux(0, true), CMF_EXTENDEDVERBS);
    }

    #[test]
    fn coller_n_est_repris_que_si_le_presse_papiers_porte_des_fichiers() {
        // Les verbes que Récif reprend, et eux seuls (R59, R184) ; le presse-papiers n'est
        // interrogé que pour Coller.
        let jamais = || -> bool { panic!("le presse-papiers n'est lu que pour Coller") };
        for tout_garder in [false, true] {
            for verbe in ["rename", "delete", "cut", "copy"] {
                assert!(repris(verbe, tout_garder, jamais), "{verbe}");
            }
            assert!(!repris("properties", tout_garder, jamais));
            assert!(!repris("open", tout_garder, jamais));
            // Coller : repris si le presse-papiers porte des fichiers (`CF_HDROP`) ; sinon (une
            // pièce jointe d'Outlook, des fichiers virtuels), laissé à Windows, qui sait les
            // coller (R199).
            assert!(repris("paste", tout_garder, || true));
            assert!(!repris("paste", tout_garder, || false));
        }
    }

    #[test]
    fn depuis_une_page_ce_qui_enleve_ou_renomme_ne_va_pas_a_windows() {
        let jamais = || -> bool { panic!("le presse-papiers n'est lu que pour Coller") };
        for verbe in [
            "moveto",
            "windows.moveto",
            "windows.recycle",
            "windows.delete",
            "windows.permanentdelete",
            "windows.cut",
            "windows.rename",
            "format",
        ] {
            assert!(repris(verbe, true, jamais), "{verbe}");
            assert!(!repris(verbe, false, jamais), "{verbe}");
        }
        assert!(!repris("copyto", true, jamais));
    }

    thread_local! {
        /// Les fonctions du mode sombre appelées par l'essai, dans l'ordre.
        static APPELS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "system" fn preferer_d_essai(mode: i32) -> i32 {
        APPELS.with(|appels| appels.borrow_mut().push(format!("preferer {mode}")));
        0
    }

    unsafe extern "system" fn vider_d_essai() {
        APPELS.with(|appels| appels.borrow_mut().push("vider".into()));
    }

    unsafe extern "system" fn relire_d_essai() {
        APPELS.with(|appels| appels.borrow_mut().push("relire".into()));
    }

    const MODE_D_ESSAI: ModeSombre = ModeSombre {
        preferer: preferer_d_essai,
        vider: vider_d_essai,
        relire: relire_d_essai,
    };

    fn appels() -> Vec<String> {
        APPELS.with(|appels| std::mem::take(&mut *appels.borrow_mut()))
    }

    /// Fait `calcul` sur `teinte` ; les fonctions appelées, dans l'ordre.
    fn appliquee(
        teinte: &Mutex<Teinte>,
        calcul: impl FnOnce(&mut Teinte) -> Option<i32>,
    ) -> Vec<String> {
        // SAFETY: fonctions d'essai, de la bonne signature.
        unsafe { appliquer(teinte, &MODE_D_ESSAI, calcul) };
        appels()
    }

    #[test]
    fn les_menus_prennent_la_teinte_de_recif_une_fois() {
        let teinte = Mutex::default();
        let poser = |sombre, contraste| {
            appliquee(&teinte, |teinte| {
                teinte.sombre = Some(sombre);
                teinte.accorder(contraste)
            })
        };
        assert_eq!(poser(true, false), ["preferer 2", "relire", "vider"]);
        // Une couleur d'accent, un autre menu : rien ne se refait.
        assert_eq!(poser(true, false), [""; 0]);
        assert_eq!(poser(false, false), ["preferer 3", "relire", "vider"]);
        // Contraste élevé : les menus sont à Windows.
        assert_eq!(poser(false, true), ["preferer 1", "relire", "vider"]);
        assert_eq!(poser(true, true), [""; 0]);
    }

    #[test]
    fn windows_change_seuls_les_menus_qui_le_suivent_se_revident() {
        let teinte = Mutex::new(Teinte {
            sombre: Some(true),
            posee: Some(FORCER_LE_SOMBRE),
        });
        assert_eq!(appliquee(&teinte, |t| t.suivre_windows(false)), [""; 0]);
        for _ in 0..2 {
            assert_eq!(
                appliquee(&teinte, |t| t.suivre_windows(true)),
                ["preferer 1", "relire", "vider"]
            );
        }
    }

    /// Un message envoyé par Windows pendant ces appels ramènerait ici, sur le même fil.
    #[test]
    fn la_teinte_est_libre_pendant_les_appels_a_windows() {
        static TENUE: Mutex<Teinte> = Mutex::new(Teinte {
            sombre: Some(true),
            posee: None,
        });
        unsafe extern "system" fn preferer(mode: i32) -> i32 {
            assert_eq!(mode, FORCER_LE_SOMBRE);
            let libre = TENUE.try_lock().is_ok();
            APPELS.with(|appels| appels.borrow_mut().push(format!("libre : {libre}")));
            0
        }
        let mode = ModeSombre {
            preferer,
            ..MODE_D_ESSAI
        };
        // SAFETY: fonctions d'essai, de la bonne signature.
        unsafe { appliquer(&TENUE, &mode, |teinte| teinte.accorder(false)) };
        assert_eq!(appels(), ["libre : true", "relire", "vider"]);
    }

    /// Ce que rend `SetPreferredAppMode` : le mode d'avant. Une autre fonction ne le ferait pas.
    #[test]
    fn un_windows_plus_recent_doit_repondre_comme_les_connus() {
        thread_local! {
            static MODE: Cell<i32> = const { Cell::new(0) };
        }
        unsafe extern "system" fn comme_prevu(mode: i32) -> i32 {
            MODE.replace(mode)
        }
        unsafe extern "system" fn un_pointeur(_: i32) -> i32 {
            0x7FF6_0010
        }
        unsafe extern "system" fn toujours_vrai(_: i32) -> i32 {
            1
        }
        unsafe extern "system" fn rien(_: i32) -> i32 {
            0
        }
        let essayer = |preferer: PreferredAppMode| {
            let mode = ModeSombre {
                preferer,
                ..MODE_D_ESSAI
            };
            // SAFETY: fonctions d'essai, de la bonne signature.
            unsafe { mode.repond_comme_prevu() }
        };
        for depart in [0, FORCER_LE_SOMBRE] {
            MODE.set(depart);
            assert!(essayer(comme_prevu), "{depart}");
            assert_eq!(MODE.get(), AUTORISER_LE_SOMBRE, "les menus suivent Windows");
        }
        for autre in [un_pointeur, toujours_vrai, rien] {
            assert!(!essayer(autre));
        }
        assert_eq!(appels(), [""; 0], "ni relire ni vider");
    }

    /// Le fond qu'uxtheme donne à un menu (`COLORREF`), dessiné en mémoire.
    fn fond_d_un_menu() -> u32 {
        use std::ffi::c_void;
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetPixel,
            HDC, ReleaseDC, SelectObject,
        };
        windows::core::link!("uxtheme.dll" "system" fn OpenThemeData(hwnd: *mut c_void, classes: PCWSTR) -> *mut c_void);
        windows::core::link!("uxtheme.dll" "system" fn CloseThemeData(theme: *mut c_void) -> i32);
        windows::core::link!("uxtheme.dll" "system" fn DrawThemeBackground(theme: *mut c_void, dc: HDC, partie: i32, etat: i32, ou: *const RECT, coupe: *const RECT) -> i32);
        /// `MENU_POPUPBACKGROUND`.
        const FOND: i32 = 9;
        let cadre = RECT {
            right: 40,
            bottom: 40,
            ..Default::default()
        };
        // SAFETY: tout est créé et rendu ici ; le rectangle est local.
        unsafe {
            let ecran = GetDC(None);
            let dc = CreateCompatibleDC(Some(ecran));
            let image = CreateCompatibleBitmap(ecran, 40, 40);
            let avant = SelectObject(dc, image.into());
            let theme = OpenThemeData(std::ptr::null_mut(), w!("Menu"));
            assert!(!theme.is_null(), "aucun thème");
            assert_eq!(
                DrawThemeBackground(theme, dc, FOND, 0, &cadre, std::ptr::null()),
                0
            );
            let lu = GetPixel(dc, 20, 20).0;
            CloseThemeData(theme);
            SelectObject(dc, avant);
            let _ = DeleteObject(image.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, ecran);
            lu
        }
    }

    /// À relancer, seule et à la main, à chaque version de Windows : elle dit si [`BUILDS_CONNUS`] peut aller jusqu'à
    /// elle. Le mode est à tout le processus.
    #[test]
    #[ignore = "une mesure"]
    fn le_fond_d_un_menu_suit_la_teinte_forcee() {
        let mode = fonctions_du_mode_sombre().unwrap();
        // SAFETY: fonctions trouvées par leur numéro, appelées avec leur signature.
        assert!(unsafe { mode.repond_comme_prevu() });
        let teinte = Mutex::default();
        let fonds = [true, false, true].map(|sombre| {
            // SAFETY: idem.
            unsafe {
                appliquer(&teinte, &mode, |teinte| {
                    teinte.sombre = Some(sombre);
                    teinte.accorder(false)
                });
            }
            fond_d_un_menu()
        });
        eprintln!("Windows {:?} : {fonds:06X?}", build_de_windows());
        assert_eq!(fonds, [0x2B_2B2B, 0xF9_F9F9, 0x2B_2B2B]);
    }

    #[test]
    fn le_mode_sombre_des_menus_attend_windows_10_1903() {
        assert!(!BUILDS_CONNUS.contains(&18_361));
        assert!(BUILDS_CONNUS.contains(&18_362));
        assert!(BUILDS_CONNUS.contains(&26_100));
        assert!(!BUILDS_CONNUS.contains(&30_000));
        // Le numéro de version du système, lu par `RtlGetVersion` (sans le mensonge de
        // `GetVersionEx` aux programmes sans manifeste).
        let build = build_de_windows().unwrap();
        assert!(build >= 18_362, "{build}");
    }

    #[test]
    fn une_entree_ratee_se_dit_avec_son_libelle() {
        assert_eq!(issue(Ok(()), || unreachable!("lu sans échec")), Choix::Fait);
        let refus = io::Error::from_raw_os_error(5);
        let attendu = refus.to_string();
        assert_eq!(
            issue(Err(refus), || Some("Analyser".into())),
            Choix::Rate {
                entree: Some("Analyser".into()),
                erreur: attendu,
            }
        );
        assert_eq!(sans_marques("&Propriétés"), "Propriétés");
        assert_eq!(sans_marques("Ouvrir &avec\tCtrl+O"), "Ouvrir avec");
        assert_eq!(sans_marques("Copier && coller"), "Copier & coller");
        assert_eq!(sans_marques("&&"), "&");
    }

    #[test]
    fn un_element_parti_n_a_pas_de_menu() {
        let _com = ComSta::initialiser();
        let racine = tempfile::tempdir().unwrap();
        let parti = racine.path().join("parti.txt");
        let erreur = preparer(std::slice::from_ref(&parti)).err().unwrap();
        assert_eq!(chemin_absent(&erreur), Some(parti.as_path()));
        let erreur = preparer_fond(&parti, None).err().unwrap();
        assert_eq!(chemin_absent(&erreur), Some(parti.as_path()));
        let vide = preparer(&[]).err().unwrap();
        assert_eq!(vide.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn relais_sans_menu() {
        assert_eq!(relayer(WM_INITMENUPOPUP, WPARAM(0), LPARAM(0)), None);
    }

    #[test]
    fn le_relais_ne_vit_que_le_temps_du_menu() {
        let _com = ComSta::initialiser();
        let (_racine, fichier) = fichier();
        let menu = preparer(std::slice::from_ref(&fichier)).unwrap();
        {
            let _relais = Relais::poser(&menu.menu);
            assert!(RELAIS.with(|r| r.borrow().is_some()));
            // Un message qui n'est pas du menu ne lui va pas.
            assert_eq!(relayer(WM_NULL, WPARAM(0), LPARAM(0)), None);
        }
        assert!(RELAIS.with(|r| r.borrow().is_none()));
        assert_eq!(relayer(WM_INITMENUPOPUP, WPARAM(0), LPARAM(0)), None);
    }

    #[test]
    fn le_garde_fou_arrete_le_menu_et_ses_verbes() {
        // Un menu rempli sur un fichier présent : sans le garde-fou, le menu se montrerait, ou
        // son entrée s'exécuterait. Il panique avant l'appel à Windows, et le relais n'est pas
        // resté posé.
        let _com = ComSta::initialiser();
        let (_racine, fichier) = fichier();
        let menu = preparer(std::slice::from_ref(&fichier)).unwrap();
        menu.remplir(false).unwrap();
        let montre = catch_unwind(AssertUnwindSafe(|| montrer(&menu, 0, (0, 0), false)))
            .expect_err("le garde-fou panique");
        let message = message_de_panique(&*montre);
        assert!(message.starts_with(GARDE_FOU_DES_LANCEMENTS), "{message}");
        let execute = catch_unwind(AssertUnwindSafe(|| {
            menu.executer(PREMIER, 0, (0, 0), false, false)
        }))
        .expect_err("le garde-fou panique");
        let message = message_de_panique(&*execute);
        assert!(message.starts_with(GARDE_FOU_DES_LANCEMENTS), "{message}");
        assert_eq!(relayer(WM_INITMENUPOPUP, WPARAM(0), LPARAM(0)), None);
        jamais_au_premier_plan("le menu de Windows");
    }

    #[test]
    fn un_menu_non_rempli_ne_se_montre_pas() {
        let _com = ComSta::initialiser();
        let (_racine, fichier) = fichier();
        let menu = preparer(std::slice::from_ref(&fichier)).unwrap();
        assert!(montrer(&menu, 0, (0, 0), false).is_err());
    }

    #[test]
    fn le_mode_sombre_des_menus_se_trouve() {
        // Les fonctions sans nom d'uxtheme.dll, prises par leur numéro.
        assert_eq!(fonctions_du_mode_sombre().err(), None);
    }

    /// Une fenêtre de messages seulement, sur le fil appelant : elle ne se montre ni ne s'active
    /// jamais.
    fn fenetre_de_messages() -> HWND {
        // SAFETY: classe système, aucun paramètre.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .unwrap()
    }

    /// Vrai si `message` attendait dans la file de `fenetre`, sur ce fil (il en est retiré).
    fn retirer(fenetre: HWND, message: u32) -> bool {
        let mut lu = MSG::default();
        // SAFETY: simple lecture de la file de ce fil, pour sa fenêtre.
        unsafe { PeekMessageW(&mut lu, Some(fenetre), message, message, PM_REMOVE) }.as_bool()
    }

    #[test]
    fn un_autre_fil_ferme_le_menu_montre() {
        // Sans vrai menu (R179) : une fenêtre de messages porte le menu « montré », par la garde
        // que `montrer` pose autour de `TrackPopupMenuEx` ; un autre fil, comme celui de la
        // fenêtre de l'instance à un arrêt, le ferme (R255).
        let fermer = || thread::spawn(fermer_le_menu_montre).join().unwrap();
        let fenetre = fenetre_de_messages();
        assert!(!fermer(), "aucun menu montré");
        {
            let _montre = MenuMontre::poser(fenetre.0 as isize);
            assert!(fermer());
            assert!(
                retirer(fenetre, WM_CANCELMODE),
                "WM_CANCELMODE posté à la fenêtre du menu"
            );
        }
        assert!(!fermer(), "le menu fermé, plus rien à fermer");
        assert!(!retirer(fenetre, WM_CANCELMODE));
        // SAFETY: fenêtre de ce fil.
        unsafe { DestroyWindow(fenetre) }.unwrap();
    }
}
