//! Le dépôt dans Récif (glisser-déposer entrant) :
//! - la cible OLE de chaque fenêtre ([`CibleDepot`]), inscrite par la barre de titre
//!   (`BarreDeTitre::accepter_les_depots`) : elle traduit ce que `DoDragDrop` lui dit (point de
//!   l'écran, touches de Windows) pour son hôte, l'appli ([`Hote`]), relaie l'image du glissé à
//!   Windows (`IDropTargetHelper`), et pose sur les données ce que le dépôt a fait (déplacement
//!   optimisé, R76) ;
//! - la description montrée sous l'image du glissé (« Copier dans … », [`decrire`]) ;
//! - la cible du shell d'un dossier ([`cible_du_shell`]), pour des données sans fichiers (une
//!   image d'un navigateur, une pièce jointe) : Récif ne sait pas les écrire, le shell si (R55).
//!
//! Tout se passe sur le fil de l'interface, en STA : OLE appelle la cible par la boucle de
//! messages de la fenêtre. Après chaque appel, le battement d'un glisser parti de Récif est
//! réveillé (`glisser::reveiller`) : l'hôte a pu poser une minuterie de l'interface (R223).
//! Aucune méthode ne lit de dossier ni n'attend, sauf ce qui est nommé (R78) : la liste
//! `CF_HDROP` lue sur la source à l'entrée, et la cible du shell, préparée une fois par dossier
//! visé.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::rc::Rc;

use recif_core::citation::{citer, sans_delimiteurs};
use recif_core::depot::{EffetsDepot, Touches};
use windows::Win32::Foundation::{E_ABORT, E_INVALIDARG, HWND, POINT, POINTL, S_OK};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IBindCtx};
use windows::Win32::System::Ole::{
    DROPEFFECT, IDropTarget, IDropTarget_Impl, MK_ALT, RegisterDragDrop, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::{
    MK_CONTROL, MK_LBUTTON, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_ESCAPE, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CFSTR_DROPDESCRIPTION, CLSID_DragDropHelper, DROPDESCRIPTION, DROPIMAGE_COPY,
    DROPIMAGE_INVALID, DROPIMAGE_LINK, DROPIMAGE_MOVE, DROPIMAGE_NONE, DROPIMAGE_WARNING,
    DROPIMAGETYPE, IDataObjectAsyncCapability, IDropTargetHelper, IShellFolder, SHBindToParent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId,
    WindowFromPoint,
};
use windows_core::{Interface, Ref, Result, implement};

use crate::com::ole_pour_le_fil;
use crate::donnees::{FormatEffet, ListeIds, poser_effet, poser_format};
use crate::erreurs::erreur_io;
use crate::glisser;
use crate::incidents::{appeler, signaler};
use crate::ouvrir::chemin_pour_le_shell;

/// L'objet de données d'un glissé, que l'hôte reçoit : l'appli le passe tel quel aux fonctions
/// de ce paquet (`donnees::lire_fichiers`, [`decrire`], [`CibleDuShell`]).
pub use windows::Win32::System::Com::IDataObject;

/// Ce qu'un dépôt a fait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    /// Récif fait le dépôt lui-même (copie ou déplacement de fichiers, lancé après le retour) ;
    /// `AUCUN` : refusé. La cible le dit à la source comme l'explorateur (R76).
    ParRecif(EffetsDepot),
    /// La cible du shell a fait le dépôt, et l'a dit elle-même à la source : son effet est
    /// rendu tel quel.
    ParLeShell(EffetsDepot),
    /// Récif fera le dépôt (ou le proposera dans son menu, au bouton droit), et le dira à une
    /// source asynchrone à sa fin ([`DepotAsynchrone::finir`]) : l'effet rendu tout de suite est
    /// celui de `ParRecif`, mais les formats d'effet attendent la fin.
    Differe(EffetsDepot),
}

/// Ce qu'une fenêtre fait des dépôts que sa cible reçoit. Les points sont en pixels physiques
/// du client de la fenêtre. Appelé sur le fil de l'interface depuis la boucle de messages : rien
/// n'y attend. Le survol ne change rien dans Slint directement (passer par
/// `upgrade_in_event_loop`) ; seul le dépôt agit sur la fenêtre, et seulement si elle est libre.
///
/// En STA, un appel sortant (vers la source, ou la cible du shell) laisse entrer les appels
/// d'OLE : une sortie ou un dépôt peut arriver pendant un survol. L'hôte ne tient donc aucun
/// emprunt (`RefCell`) pendant un appel COM sortant.
pub trait Hote {
    /// Un glissé entre dans la fenêtre `fenetre` (sans fenêtre : les essais), avant son premier
    /// survol : tout ce qui restait d'un glissé précédent (une source morte en plein glissé ne
    /// dit pas sa sortie) est oublié.
    fn entree(&self, fenetre: Option<isize>);
    /// Le glissé entre dans la fenêtre ou s'y déplace : l'effet qu'aurait un dépôt ici, parmi
    /// ceux que la source `permis` (`AUCUN` : refusé).
    fn survol(
        &self,
        donnees: &IDataObject,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> EffetsDepot;
    /// Le glissé est sorti de la fenêtre, ou a été abandonné.
    fn sortie(&self);
    /// Le dépôt, ici : ce qui en est fait. Le travail lui-même part après le retour.
    fn deposer(
        &self,
        donnees: &IDataObject,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> Issue;
}

/// La cible OLE d'une fenêtre. Non agile : OLE ne l'appelle que sur le fil qui l'a inscrite,
/// par sa boucle de messages.
#[implement(IDropTarget, Agile = false)]
pub struct CibleDepot {
    /// La fenêtre : le point de l'écran se ramène à son client, et l'image du glissé y est
    /// dessinée par Windows. Sans fenêtre (les essais), le point reste celui de l'écran.
    hwnd: Option<isize>,
    hote: Rc<dyn Hote>,
    aide: Option<IDropTargetHelper>,
    /// Les données du glissé en cours, de son entrée à sa sortie ou son dépôt : `DragOver` ne
    /// les reçoit pas.
    donnees: RefCell<Option<IDataObject>>,
    /// Le glissé s'est fait au bouton droit : `Drop` ne le voit plus (le bouton vient d'être
    /// lâché), la cible le retient de l'entrée et des survols.
    droit: Cell<bool>,
}

impl CibleDepot {
    /// La cible de la fenêtre `hwnd`, qui relaie à `hote`.
    pub fn nouvelle(hwnd: Option<isize>, hote: Rc<dyn Hote>) -> IDropTarget {
        let aide = hwnd.and_then(|_| {
            // SAFETY: création d'un objet du système, sur un fil où COM est initialisé.
            unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }
                .inspect_err(|e| {
                    signaler(format_args!(
                        "Image du glissé indisponible dans la fenêtre : {e}"
                    ));
                })
                .ok()
        });
        CibleDepot {
            hwnd,
            hote,
            aide,
            donnees: RefCell::new(None),
            droit: Cell::new(false),
        }
        .into()
    }

    /// Le point de l'écran `pt` dans le client de la fenêtre.
    fn dans_le_client(&self, pt: &POINTL) -> (i32, i32) {
        let mut point = POINT { x: pt.x, y: pt.y };
        if let Some(hwnd) = self.hwnd {
            // SAFETY: fenêtre de ce fil, vivante tant qu'elle est inscrite ; point local.
            let _ = unsafe { ScreenToClient(fenetre(hwnd), &mut point) };
        }
        (point.x, point.y)
    }

    /// Demande l'effet d'un survol à l'hôte ; une panique y vaut un refus. Le bouton droit vu
    /// est retenu pour le dépôt.
    fn survoler(
        &self,
        donnees: &IDataObject,
        etat: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        permis: EffetsDepot,
    ) -> EffetsDepot {
        let (x, y) = self.dans_le_client(pt);
        let touches = self.touches(etat);
        appeler("Le survol d'un dépôt", || {
            self.hote.survol(donnees, x, y, touches, permis)
        })
        .unwrap_or(EffetsDepot::AUCUN)
    }

    /// Les touches de `etat`, et le bouton droit s'il a été vu pendant le glissé.
    fn touches(&self, etat: MODIFIERKEYS_FLAGS) -> Touches {
        let touches = touches_de(etat);
        if touches.droit {
            self.droit.set(true);
        }
        Touches {
            droit: self.droit.get(),
            ..touches
        }
    }
}

#[expect(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "signatures de l'interface COM, imposées par `windows` : OLE garantit `pdweffect` \
              pendant l'appel, et `lire_permis` refuse un pointeur nul"
)]
impl IDropTarget_Impl for CibleDepot_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let donnees = pdataobj.ok()?;
        // SAFETY: pointeur donné par OLE pour la durée de l'appel.
        let permis = unsafe { lire_permis(pdweffect) }?;
        // L'ancien objet (un glissé sans sortie) se lâche hors de l'emprunt : le lâcher est un
        // appel vers sa source.
        drop(self.donnees.replace(Some(donnees.clone())));
        self.droit.set(false);
        let _ = appeler("L'entrée d'un dépôt", || self.hote.entree(self.hwnd));
        let effet = self.survoler(donnees, grfkeystate, pt, permis);
        // SAFETY: pointeur vérifié par `lire_permis`.
        unsafe { *pdweffect = DROPEFFECT(effet.0) };
        if let (Some(aide), Some(hwnd)) = (&self.aide, self.hwnd) {
            // SAFETY: fenêtre de ce fil, objet et point valides pendant l'appel.
            let _ =
                unsafe { aide.DragEnter(fenetre(hwnd), donnees, &point(pt), DROPEFFECT(effet.0)) };
        }
        glisser::reveiller();
        Ok(())
    }

    fn DragOver(
        &self,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: pointeur donné par OLE pour la durée de l'appel.
        let permis = unsafe { lire_permis(pdweffect) }?;
        let donnees = self.donnees.borrow().clone();
        let effet = match donnees {
            Some(donnees) => self.survoler(&donnees, grfkeystate, pt, permis),
            // Un survol sans entrée : rien à déposer.
            None => EffetsDepot::AUCUN,
        };
        // SAFETY: pointeur vérifié par `lire_permis`.
        unsafe { *pdweffect = DROPEFFECT(effet.0) };
        if let Some(aide) = &self.aide {
            // SAFETY: point valide pendant l'appel.
            let _ = unsafe { aide.DragOver(&point(pt), DROPEFFECT(effet.0)) };
        }
        glisser::reveiller();
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        let donnees = self.donnees.take();
        let _ = appeler("La sortie d'un dépôt", || self.hote.sortie());
        // La description posée pendant le survol ne vaut plus hors de la fenêtre.
        if let Some(donnees) = &donnees {
            effacer_la_description(donnees);
        }
        if let Some(aide) = &self.aide {
            // SAFETY: simple appel.
            let _ = unsafe { aide.DragLeave() };
        }
        glisser::reveiller();
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let donnees = pdataobj.ok()?;
        // SAFETY: pointeur donné par OLE pour la durée de l'appel.
        let permis = unsafe { lire_permis(pdweffect) }?;
        drop(self.donnees.take());
        let (x, y) = self.dans_le_client(pt);
        let touches = self.touches(grfkeystate);
        self.droit.set(false);
        let issue = appeler("Le dépôt", || {
            self.hote.deposer(donnees, x, y, touches, permis)
        })
        .unwrap_or(Issue::ParRecif(EffetsDepot::AUCUN));
        let rendu = effet_rendu(donnees, issue);
        // SAFETY: pointeur vérifié par `lire_permis`.
        unsafe { *pdweffect = DROPEFFECT(rendu.0) };
        if let Some(aide) = &self.aide {
            // SAFETY: objet et point valides pendant l'appel.
            let _ = unsafe { aide.Drop(donnees, &point(pt), DROPEFFECT(rendu.0)) };
        }
        glisser::reveiller();
        Ok(())
    }
}

/// Les effets que la source permet, lus dans `pdweffect`.
///
/// # Safety
/// `pdweffect` est nul, ou valide pour une lecture.
unsafe fn lire_permis(pdweffect: *mut DROPEFFECT) -> Result<EffetsDepot> {
    if pdweffect.is_null() {
        return Err(E_INVALIDARG.into());
    }
    // SAFETY: pointeur non nul, valide selon l'appelant.
    Ok(EffetsDepot(unsafe { *pdweffect }.0))
}

/// L'effet rendu à la source pour `issue`, et ce que Récif pose sur ses données, comme
/// l'explorateur : un déplacement fait par Récif rend `AUCUN` et pose « Performed DropEffect »
/// à `AUCUN` (la source n'efface rien : les fichiers sont déjà partis) et « Logical Performed
/// DropEffect » à `DEPLACEMENT` (R76) ; une copie pose `COPIE` aux deux. Le shell, lui, a posé
/// ce qu'il a fait.
fn effet_rendu(donnees: &IDataObject, issue: Issue) -> EffetsDepot {
    match issue {
        Issue::ParLeShell(effet) => effet,
        Issue::ParRecif(effet) => poser_l_accompli(donnees, effet),
        Issue::Differe(effet) => formats_d_effet(effet).map_or(EffetsDepot::AUCUN, |f| f.2),
    }
}

/// Les formats d'effet d'un dépôt fait par Récif avec `effet` (accompli, logique) et l'effet
/// rendu à la source ; `None` pour un dépôt refusé, où rien n'est posé.
fn formats_d_effet(effet: EffetsDepot) -> Option<(EffetsDepot, EffetsDepot, EffetsDepot)> {
    use EffetsDepot as E;
    match effet {
        E::DEPLACEMENT => Some((E::AUCUN, E::DEPLACEMENT, E::AUCUN)),
        E::COPIE => Some((E::COPIE, E::COPIE, E::COPIE)),
        _ => None,
    }
}

/// Pose les formats d'effet d'un dépôt fait par Récif avec `effet`, et rend l'effet à rendre.
fn poser_l_accompli(donnees: &IDataObject, effet: EffetsDepot) -> EffetsDepot {
    let Some((accompli, logique, rendu)) = formats_d_effet(effet) else {
        return EffetsDepot::AUCUN;
    };
    // Une source qui refuse ces formats (certains navigateurs) ne s'en sert pas : rien d'autre
    // n'en dépend.
    let _ = poser_effet(donnees, FormatEffet::Accompli, accompli);
    let _ = poser_effet(donnees, FormatEffet::Logique, logique);
    rendu
}

/// Un dépôt qu'une source asynchrone (`IDataObjectAsyncCapability`) laisse finir après son
/// retour de `DoDragDrop` : elle garde ses fichiers (le dossier temporaire d'une archive)
/// jusqu'à [`DepotAsynchrone::finir`]. Lâché sans fin, il se dit raté. Sur le fil de
/// l'interface, et hors de tout emprunt : sa fin est un appel vers la source.
pub struct DepotAsynchrone {
    donnees: IDataObject,
    capacite: Option<IDataObjectAsyncCapability>,
}

/// Commence le dépôt de `donnees` en asynchrone, si sa source le permet (et le veut :
/// `GetAsyncMode`) ; `None` sinon, et le dépôt n'attend pas (R218).
pub fn commencer_asynchrone(donnees: &IDataObject) -> Option<DepotAsynchrone> {
    let capacite: IDataObjectAsyncCapability = donnees.cast().ok()?;
    // SAFETY: simples appels sur une interface valide.
    let voulu = unsafe { capacite.GetAsyncMode() }.ok()?.as_bool();
    if !voulu {
        return None;
    }
    // SAFETY: sans contexte de liaison (réservé).
    unsafe { capacite.StartOperation(None::<&IBindCtx>) }.ok()?;
    Some(DepotAsynchrone {
        donnees: donnees.clone(),
        capacite: Some(capacite),
    })
}

impl DepotAsynchrone {
    /// Le dépôt est fini : `Some(effet)`, fait par Récif avec cet effet (`AUCUN` : rien, comme
    /// le menu du bouton droit annulé), ses formats posés comme au dépôt synchrone (R76) ;
    /// `None`, raté ou arrêté.
    pub fn finir(mut self, effet: Option<EffetsDepot>) {
        self.terminer(effet);
    }

    fn terminer(&mut self, effet: Option<EffetsDepot>) {
        let Some(capacite) = self.capacite.take() else {
            return;
        };
        let (issue, rendu) = match effet {
            Some(effet) => (S_OK, poser_l_accompli(&self.donnees, effet)),
            None => (E_ABORT, EffetsDepot::AUCUN),
        };
        // SAFETY: sans contexte de liaison (réservé).
        let _ = unsafe { capacite.EndOperation(issue, None::<&IBindCtx>, rendu.0) };
    }
}

impl Drop for DepotAsynchrone {
    fn drop(&mut self) {
        self.terminer(None);
    }
}

/// Les touches de Windows en touches du dépôt (Alt : `MK_ALT`, propre au glisser), et le bouton
/// droit s'il est tenu.
fn touches_de(etat: MODIFIERKEYS_FLAGS) -> Touches {
    Touches {
        ctrl: etat.0 & MK_CONTROL.0 != 0,
        maj: etat.0 & MK_SHIFT.0 != 0,
        alt: etat.0 & MK_ALT != 0,
        droit: etat.0 & MK_RBUTTON.0 != 0,
    }
}

/// L'état de Windows de touches tenues pendant un glissé, au bouton droit ou gauche : la cible
/// du shell montre son menu après un glissé au bouton droit.
fn etat_de(touches: Touches) -> MODIFIERKEYS_FLAGS {
    let mut etat = if touches.droit {
        MK_RBUTTON.0
    } else {
        MK_LBUTTON.0
    };
    for (tenue, drapeau) in [
        (touches.ctrl, MK_CONTROL.0),
        (touches.maj, MK_SHIFT.0),
        (touches.alt, MK_ALT),
    ] {
        if tenue {
            etat |= drapeau;
        }
    }
    MODIFIERKEYS_FLAGS(etat)
}

fn fenetre(hwnd: isize) -> HWND {
    HWND(hwnd as *mut c_void)
}

fn point(pt: &POINTL) -> POINT {
    POINT { x: pt.x, y: pt.y }
}

/// La place d'un texte de `DROPDESCRIPTION`, 0 final compris.
const PLACE: usize = 260;
// La description s'écrit champ par champ : sa taille doit être celle de Windows.
const _: () = assert!(size_of::<DROPDESCRIPTION>() == 4 + 2 * 2 * PLACE);

/// Pose sous l'image du glissé ce qu'un dépôt ferait dans le dossier `cible` : « Copier dans
/// « Photos » », « Déplacer vers « Photos » » (le nom entre guillemets, sans les isolants de
/// [`citer`], que Windows dessinerait peut-être en carrés ; en couleur par Windows), ou le
/// curseur interdit, sans texte, pour un dépôt refusé. Windows le montre si la source dessine
/// son image par le shell ; sinon, rien ne change. Une source qui refuse le format est ignorée.
pub fn decrire(donnees: &IDataObject, effet: EffetsDepot, cible: &str) {
    let (genre, message) = if effet == EffetsDepot::DEPLACEMENT {
        (DROPIMAGE_MOVE, "Déplacer vers %1")
    } else if effet == EffetsDepot::COPIE {
        (DROPIMAGE_COPY, "Copier dans %1")
    } else if effet == EffetsDepot::LIEN {
        (DROPIMAGE_LINK, "Créer un lien dans %1")
    } else {
        (DROPIMAGE_NONE, "")
    };
    let insertion = if message.is_empty() {
        String::new()
    } else {
        insertion(cible)
    };
    poser_la_description(donnees, genre, message, &insertion);
}

/// Pose sous l'image du glissé « Ranger ici » : le dépôt changerait l'ordre d'une page.
pub fn decrire_le_rangement(donnees: &IDataObject) {
    poser_la_description(donnees, DROPIMAGE_LINK, "Ranger ici", "");
}

/// Pose sous l'image du glissé « Ajouter à « page » » : le dépôt n'écrirait rien sur le disque.
pub fn decrire_l_ajout(donnees: &IDataObject, page: &str) {
    poser_la_description(donnees, DROPIMAGE_LINK, "Ajouter à %1", &insertion(page));
}

/// Pose sous l'image du glissé que les pages ne se laissent pas encore lire : lâché, il ne s'ajoutera sans doute pas.
pub fn decrire_l_attente_des_pages(donnees: &IDataObject) {
    let texte = "Les pages ne se lisent pas encore";
    poser_la_description(donnees, DROPIMAGE_WARNING, texte, "");
}

/// Pose sous l'image du glissé pourquoi une page refuse ce qui n'est pas encore un fichier du disque (celui d'une
/// archive, une image d'un navigateur).
pub fn decrire_le_refus_d_une_page(donnees: &IDataObject) {
    let texte = "À déposer d'abord dans un dossier";
    poser_la_description(donnees, DROPIMAGE_NONE, texte, "");
}

/// Pose sous l'image du glissé pourquoi un lieu qui n'est pas un dossier le refuse.
pub fn decrire_le_refus_d_un_lieu(donnees: &IDataObject, pourquoi: &str) {
    poser_la_description(donnees, DROPIMAGE_NONE, pourquoi, "");
}

/// Retire la description posée par [`decrire`] : la source reprend ses curseurs.
pub fn effacer_la_description(donnees: &IDataObject) {
    poser_la_description(donnees, DROPIMAGE_INVALID, "", "");
}

fn poser_la_description(
    donnees: &IDataObject,
    genre: DROPIMAGETYPE,
    message: &str,
    insertion: &str,
) {
    let mut octets = Vec::with_capacity(size_of::<DROPDESCRIPTION>());
    octets.extend_from_slice(&genre.0.to_le_bytes());
    for texte in [message, insertion] {
        let mut unites: Vec<u16> = texte.encode_utf16().take(PLACE - 1).collect();
        unites.resize(PLACE, 0);
        octets.extend(unites.iter().flat_map(|u| u.to_le_bytes()));
    }
    let _ = poser_format(donnees, CFSTR_DROPDESCRIPTION, &octets);
}

/// Le nom du dossier entre guillemets (« nom », [`citer`] sans ses isolants), coupé d'un « … »
/// s'il ne tient pas dans la place de Windows : les guillemets restent.
fn insertion(nom: &str) -> String {
    let cite = |nom: &str| sans_delimiteurs(&citer(nom));
    let place = PLACE - 1 - cite("").encode_utf16().count();
    if nom.encode_utf16().count() <= place {
        return cite(nom);
    }
    let mut court = String::new();
    let mut unites = 0;
    for c in nom.chars() {
        if unites + c.len_utf16() > place - 1 {
            break;
        }
        unites += c.len_utf16();
        court.push(c);
    }
    court.push('…');
    cite(&court)
}

/// La cible de dépôt du shell d'un dossier : ce que l'explorateur ferait d'un dépôt sur son
/// icône. Pour les données sans fichiers, que Récif ne sait pas écrire ; ce qu'elle fait
/// n'entre pas dans Ctrl+Z (R55). Clonée hors d'un emprunt pour être appelée : chaque appel
/// peut laisser entrer ceux d'OLE.
#[derive(Clone)]
pub struct CibleDuShell(IDropTarget);

/// Prépare la cible du shell de `dossier` (`GetUIObjectOf` de son dossier parent), pour la
/// fenêtre `hwnd` : ses boîtes (une copie qui demande, le menu du bouton droit) en dépendent.
/// Sur le fil de l'interface, une fois par dossier visé pendant un survol (exception nommée à
/// R78 : rien n'y lit le contenu du dossier).
pub fn cible_du_shell(dossier: &Path, hwnd: Option<isize>) -> io::Result<CibleDuShell> {
    let liste = ListeIds::de(Path::new(&chemin_pour_le_shell(dossier)))?;
    let mut dernier: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: liste valide tant que `liste` vit ; `dernier` pointe dedans.
    let parent: IShellFolder =
        unsafe { SHBindToParent(liste.pointeur(), Some(&mut dernier)) }.map_err(erreur_io)?;
    let proprietaire = hwnd.map_or(HWND::default(), fenetre);
    // SAFETY: `dernier` est l'élément de `liste`, vivante pendant l'appel.
    let cible: IDropTarget =
        unsafe { parent.GetUIObjectOf(proprietaire, &[dernier.cast_const()], None) }
            .map_err(erreur_io)?;
    Ok(CibleDuShell(cible))
}

impl CibleDuShell {
    /// Le glissé entre sur le dossier : l'effet que le shell y aurait, parmi ceux que la
    /// source `permis`. `(x, y)` : pixels du client de `hwnd` (de l'écran, sans fenêtre).
    /// `None` si le shell refuse l'entrée : il n'y a alors rien à quitter.
    pub fn entrer(
        &self,
        donnees: &IDataObject,
        hwnd: Option<isize>,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> Option<EffetsDepot> {
        let mut effet = DROPEFFECT(permis.0);
        // SAFETY: objet et effet valides pendant l'appel.
        let fait = unsafe {
            self.0
                .DragEnter(donnees, etat_de(touches), ecran(hwnd, x, y), &mut effet)
        };
        fait.ok()?;
        Some(effet_du_shell(Ok(()), effet, permis))
    }

    /// Le glissé se déplace sur le dossier.
    pub fn survoler(
        &self,
        hwnd: Option<isize>,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> EffetsDepot {
        let mut effet = DROPEFFECT(permis.0);
        // SAFETY: effet valide pendant l'appel.
        let fait = unsafe {
            self.0
                .DragOver(etat_de(touches), ecran(hwnd, x, y), &mut effet)
        };
        effet_du_shell(fait, effet, permis)
    }

    /// Le glissé quitte le dossier.
    pub fn quitter(&self) {
        // SAFETY: simple appel.
        let _ = unsafe { self.0.DragLeave() };
    }

    /// Le dépôt sur le dossier : le shell le fait, et rend ce qu'il a fait.
    pub fn deposer(
        &self,
        donnees: &IDataObject,
        hwnd: Option<isize>,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> EffetsDepot {
        let mut effet = DROPEFFECT(permis.0);
        // SAFETY: objet et effet valides pendant l'appel.
        let fait = unsafe {
            self.0
                .Drop(donnees, etat_de(touches), ecran(hwnd, x, y), &mut effet)
        };
        effet_du_shell(fait, effet, permis)
    }
}

/// L'effet rendu par le shell, borné à ce que la source permet ; une erreur vaut un refus.
fn effet_du_shell(fait: Result<()>, effet: DROPEFFECT, permis: EffetsDepot) -> EffetsDepot {
    match fait {
        Ok(()) => EffetsDepot(effet.0).inter(permis),
        Err(_) => EffetsDepot::AUCUN,
    }
}

/// Le point `(x, y)` du client de `hwnd` à l'écran (tel quel sans fenêtre).
fn ecran(hwnd: Option<isize>, x: i32, y: i32) -> POINTL {
    let mut point = POINT { x, y };
    if let Some(hwnd) = hwnd {
        // SAFETY: fenêtre de ce fil ; point local.
        let _ = unsafe { ClientToScreen(fenetre(hwnd), &mut point) };
    }
    POINTL {
        x: point.x,
        y: point.y,
    }
}

/// Vrai si un geste vise ailleurs que la fenêtre `hwnd` : un bouton de la souris enfoncé hors
/// d'elle, ou Échap enfoncée alors qu'une autre fenêtre a le clavier. Le menu d'un dépôt au
/// bouton droit s'ouvre la fenêtre inactive (le glissé venait d'une autre appli) : Windows ne
/// lui envoie ni ce clic ni cette touche, elle lit leur état (sans rien envoyer) pour se fermer.
pub fn geste_ailleurs(hwnd: isize) -> bool {
    // Le bit fort : la touche est enfoncée maintenant (les boutons physiques, inversés ou non).
    // SAFETY: simple lecture de l'état du clavier et de la souris.
    let tenue = |touche: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(touche.0)) } < 0;
    let fenetre = fenetre(hwnd);
    // SAFETY: simple appel.
    let echap = tenue(VK_ESCAPE) && unsafe { GetForegroundWindow() } != fenetre;
    let clic =
        [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(tenue) && !pointeur_dans(fenetre);
    echap || clic
}

/// Vrai si le pointeur est sur la fenêtre `hwnd` (une de ses filles comprise), ou s'il est
/// introuvable.
fn pointeur_dans(hwnd: HWND) -> bool {
    let mut point = POINT::default();
    // SAFETY: point local.
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return true;
    }
    // SAFETY: simples appels ; une fenêtre nulle ou disparue rend une fenêtre nulle.
    let dessous = unsafe { WindowFromPoint(point) };
    !dessous.is_invalid() && unsafe { GetAncestor(dessous, GA_ROOT) } == hwnd
}

/// Vrai si le glisser qui vient de finir a été lâché sur une fenêtre d'un autre programme, sans Échap : le pointeur y est encore.
pub fn lache_dehors() -> bool {
    let mut point = POINT::default();
    let mut processus = 0;
    // SAFETY: simples lectures ; une fenêtre nulle ne dit aucun processus.
    unsafe {
        GetAsyncKeyState(i32::from(VK_ESCAPE.0)) >= 0
            && GetCursorPos(&mut point).is_ok()
            && GetWindowThreadProcessId(WindowFromPoint(point), Some(&mut processus)) != 0
            && processus != std::process::id()
    }
}

/// Inscrit auprès de Windows la cible de dépôt de la fenêtre `hwnd`, qui relaie à `hote`.
/// OLE est initialisé sur ce fil s'il ne l'est pas (R110).
pub(crate) fn inscrire(hwnd: isize, hote: Rc<dyn Hote>) -> io::Result<()> {
    ole_pour_le_fil().map_err(erreur_io)?;
    let cible = CibleDepot::nouvelle(Some(hwnd), hote);
    // SAFETY: fenêtre de ce fil, vivante ; OLE initialisé sur ce fil.
    unsafe { RegisterDragDrop(fenetre(hwnd), &cible) }.map_err(erreur_io)
}

/// Retire la cible de dépôt de la fenêtre `hwnd` : Windows la lâche, et plus aucun dépôt ne
/// lui arrive.
pub(crate) fn retirer(hwnd: isize) {
    // SAFETY: fenêtre de ce fil, pas encore détruite.
    let _ = unsafe { RevokeDragDrop(fenetre(hwnd)) };
}

#[cfg(any(test, feature = "garde-essais"))]
pub mod source;
#[cfg(test)]
mod tests;
