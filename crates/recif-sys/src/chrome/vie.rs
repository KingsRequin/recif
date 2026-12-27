//! La vie de la fenêtre :
//! - les rappels pour l'appli : sa création (`WM_CREATE`, après winit), la fin d'un déplacement
//!   (`WM_EXITSIZEMOVE`), sa prochaine peinture et les changements du presse-papiers
//!   (`WM_CLIPBOARDUPDATE`, écoute posée à la création et retirée à la destruction) ;
//! - la cible des dépôts, inscrite à la création et retirée au début de la destruction
//!   (`WM_DESTROY`) ;
//! - la fin de la session, signalée (`WM_ENDSESSION`) et retenue pendant une opération
//!   (`WM_QUERYENDSESSION`, `ShutdownBlockReasonCreate`, R127) ;
//! - le voile : une fenêtre masquée par DWM jusqu'à sa prochaine image (blanche avant sa
//!   première, ou de la taille d'avant quand elle a changé de taille cachée) ;
//! - la naissance discrète : une fenêtre créée et peinte une fois sans se voir, pour être gardée
//!   prête dès `--fond` (R28) ;
//! - la visibilité : réduite ou cachée, rétablie ou montrée (`WM_SIZE`, `WM_SHOWWINDOW`), pour
//!   que l'aperçu ne lise rien tant qu'on ne le voit pas (R296).

use std::ffi::c_void;
use std::rc::Rc;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::WindowsAndMessaging::{
    ENDSESSION_CRITICAL, GWL_EXSTYLE, GetWindowLongPtrW, IsIconic, IsWindowVisible, KillTimer,
    SIZE_MAXIMIZED, SIZE_MINIMIZED, SIZE_RESTORED, STYLESTRUCT, SWP_NOACTIVATE, SetTimer,
    SetWindowLongPtrW, WINDOWPOS, WM_SHOWWINDOW, WM_SIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use super::{BarreDeTitre, RappelCreation, RappelPeinture, rappel};
use crate::depot::{self, Hote};
use crate::incidents::signaler;

/// Les styles étendus de la naissance discrète : ni bouton dans la barre des tâches ni place dans
/// Alt+Tab (outil), et pas d'activation.
const DISCRETS: u32 = WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;

/// Au-delà, une fenêtre voilée qui n'a pas encore peint se montre quand même : un voile ne doit
/// jamais la cacher pour de bon.
pub const DELAI_VOILE_MS: u32 = 500;
/// La minuterie du voile (« RV »), une seule par fenêtre.
pub(super) const MINUTERIE_VOILE: usize = 0x5256;

/// Où en est la naissance discrète (voir [`BarreDeTitre::naitre_discrete`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Discretion {
    /// Une fenêtre ordinaire.
    Aucune,
    /// Demandée, la fenêtre pas encore née : masquée et sans activation, mais pas encore outil.
    Demandee,
    /// Née discrète : outil, ses styles sont gardés jusqu'à la sortie de la discrétion.
    Tenue,
}

impl BarreDeTitre {
    /// Appelle `rappel` une fois, à la création de la fenêtre, avec sa HWND : après que winit a
    /// posé sa taille et sa position, avant qu'elle ne se montre. À poser avant la création ;
    /// sans effet ensuite. Comme les autres rappels, il est appelé depuis la procédure de
    /// fenêtre : rien n'y écrit dans Slint ni sur le disque.
    pub fn a_la_creation(&self, rappel: RappelCreation) {
        *self.creation.borrow_mut() = Some(rappel);
    }

    /// Appelle `rappel` quand la session se ferme (`WM_ENDSESSION`, wParam vrai) : le processus
    /// peut être tué dès que la procédure rend la main, ce qui doit survivre est fini avant.
    pub fn a_la_fin_de_session(&self, rappel: Box<dyn Fn()>) {
        *self.fin_de_session.borrow_mut() = Some(rappel.into());
    }

    /// Retient la fin de la session tant que `raison` est donnée (`None` la rend) : Windows la
    /// montre sur son écran de fermeture (`ShutdownBlockReasonCreate`), et la fenêtre répond
    /// non à `WM_QUERYENDSESSION`, sauf fermeture forcée (`ENDSESSION_CRITICAL`). L'utilisateur
    /// peut toujours fermer quand même ; une appli sans fenêtre visible ne retient rien
    /// (Windows la ferme). Posée avant la création, elle prend à la naissance de la fenêtre ;
    /// sur le fil de la fenêtre seulement.
    pub fn retenir_la_fin_de_session(&self, raison: Option<&str>) {
        *self.retenue.borrow_mut() = raison.map(windows::core::HSTRING::from);
        let hwnd = self.hwnd.get();
        if hwnd != 0 {
            poser_la_retenue(self, HWND(hwnd as *mut c_void));
        }
    }

    /// Appelle `rappel` quand l'utilisateur change la disposition du clavier pendant que la fenêtre l'a (Win+Espace). Comme
    /// les autres rappels, il est appelé depuis la procédure de fenêtre.
    pub fn au_changement_de_clavier(&self, rappel: Box<dyn Fn()>) {
        *self.changement_de_clavier.borrow_mut() = Some(rappel.into());
    }

    /// Pour les essais de l'appli, dont les fenêtres ne sont pas à Windows.
    #[cfg(any(test, feature = "garde-essais"))]
    pub fn feindre_un_changement_de_clavier(&self) {
        clavier_change(self);
    }

    /// Appelle `rappel` à la fin de chaque déplacement ou redimensionnement à la souris
    /// (`WM_EXITSIZEMOVE`).
    pub fn apres_deplacement(&self, rappel: Box<dyn Fn()>) {
        *self.deplacement.borrow_mut() = Some(rappel.into());
    }

    /// Appelle `rappel` une fois, à la fin du prochain `WM_PAINT` : l'image est alors remise
    /// à l'écran (winit dessine pendant ce message).
    pub fn apres_la_prochaine_peinture(&self, rappel: Box<dyn FnOnce()>) {
        *self.peinture.borrow_mut() = Some(rappel);
    }

    /// Appelle `rappel(début, fin)` à chaque `WM_PAINT`, jusqu'à [`Self::ne_plus_chronometrer`] :
    /// winit dessine pendant ce message, la fin est donc celle de l'image remise à l'écran. Pour
    /// les mesures de fluidité ; le rappel ne touche ni à Slint ni au disque.
    pub fn chronometrer_les_peintures(&self, rappel: RappelPeinture) {
        *self.chronometre.borrow_mut() = Some(rappel.into());
    }

    /// Arrête [`Self::chronometrer_les_peintures`].
    pub fn ne_plus_chronometrer(&self) {
        self.chronometre.borrow_mut().take();
    }

    /// Appelle `rappel` à chaque changement du presse-papiers (`WM_CLIPBOARDUPDATE`), par
    /// n'importe quelle appli, Récif compris : de quoi savoir si « Coller » a de quoi coller, sans
    /// lire le presse-papiers. L'écoute (`AddClipboardFormatListener`) commence à la création de
    /// la fenêtre, ou tout de suite si elle est née, et finit avec elle. Comme les autres
    /// rappels, il est appelé depuis la procédure de fenêtre : il n'écrit rien dans Slint
    /// directement (passer par `upgrade_in_event_loop`).
    pub fn suivre_le_presse_papiers(&self, rappel: Box<dyn Fn()>) {
        *self.presse_papiers.borrow_mut() = Some(rappel.into());
        if let Some(h) = self.hwnd() {
            ecouter_le_presse_papiers(self, HWND(h as *mut c_void));
        }
    }

    /// Accepte les dépôts dans la fenêtre (glisser-déposer entrant) : sa cible OLE (`depot`)
    /// relaie survol, sortie et dépôt à `hote`. Inscrite auprès de Windows à la création de la
    /// fenêtre, ou tout de suite si elle est née ; retirée au début de sa destruction, avant
    /// tout le reste. Un échec de l'inscription est signalé : la fenêtre refuse alors tout
    /// dépôt, comme une fenêtre sans cible.
    pub fn accepter_les_depots(&self, hote: Rc<dyn Hote>) {
        *self.depots.borrow_mut() = Some(hote);
        if let Some(h) = self.hwnd() {
            inscrire_les_depots(self, HWND(h as *mut c_void));
        }
    }

    /// Appelle `rappel` chaque fois que la fenêtre reprend le clavier (`WM_SETFOCUS`), une fois
    /// winit passé : Slint, qui tient de winit l'activité de la fenêtre, vient de la rendre
    /// active, et le `has-focus` de ses éléments dit de nouveau qui a le clavier. Ce message
    /// plutôt que `WM_ACTIVATE`, qui le précède : c'est de lui que winit tire l'activité, et une
    /// fenêtre activée réduite n'a pas le clavier (`DefWindowProc` ne le donne qu'à une fenêtre
    /// activée non réduite) ; elle ne le reçoit qu'à sa restauration. Comme les autres rappels,
    /// il est appelé depuis la procédure de fenêtre : il n'écrit rien dans Slint directement
    /// (passer par `upgrade_in_event_loop`).
    pub fn au_retour_du_clavier(&self, rappel: Box<dyn Fn()>) {
        *self.retour_du_clavier.borrow_mut() = Some(rappel.into());
    }

    /// Appelle `rappel` chaque fois que la fenêtre perd le clavier (`WM_KILLFOCUS`), une fois
    /// winit passé : Slint vient de la rendre inactive. Le pendant de
    /// [`Self::au_retour_du_clavier`], appelé de même depuis la procédure de fenêtre.
    pub fn au_depart_du_clavier(&self, rappel: Box<dyn Fn()>) {
        *self.depart_du_clavier.borrow_mut() = Some(rappel.into());
    }

    /// Appelle `rappel(visible)` quand la fenêtre se réduit ou se cache (`faux` : `WM_SIZE`
    /// `SIZE_MINIMIZED`, `WM_SHOWWINDOW` faux) et quand elle se rétablit, s'agrandit ou se
    /// montre (`vrai` : `SIZE_RESTORED` ou `SIZE_MAXIMIZED` d'une fenêtre montrée, `WM_SHOWWINDOW`
    /// vrai d'une fenêtre non réduite), une fois winit passé. Une fenêtre cachée qu'on
    /// redimensionne reste invisible (R327). Une même visibilité peut revenir deux fois de suite (montrée puis rétablie) :
    /// l'appli n'agit qu'aux changements. Appelé depuis la procédure de fenêtre, comme les autres
    /// rappels : il n'écrit rien dans Slint directement.
    pub fn a_la_visibilite(&self, rappel: Box<dyn Fn(bool)>) {
        *self.visibilite.borrow_mut() = Some(rappel.into());
    }

    /// La fenêtre naîtra sans se voir, jusqu'à [`Self::sortir_de_la_discretion`] : masquée par
    /// DWM dès `WM_CREATE` (elle est peinte et composée, mais rien n'en paraît à l'écran), outil
    /// sans activation (ni bouton dans la barre des tâches, ni place dans Alt+Tab), et aucun
    /// `ShowWindow` ne l'active. winit réécrit les styles étendus à chaque changement d'état, et
    /// montre une fenêtre agrandie par `SW_MAXIMIZE`, qui active : `WM_STYLECHANGING` et
    /// `WM_WINDOWPOSCHANGING` les gardent. À poser avant la création.
    pub fn naitre_discrete(&self) {
        self.discretion.set(Discretion::Demandee);
    }

    /// La fenêtre est masquée par DWM jusqu'à la fin de sa prochaine peinture : avant sa
    /// première, Windows montrerait un rectangle blanc, et après un changement de taille pendant
    /// qu'elle était cachée, l'image de l'ancienne taille. Si cette peinture ne vient pas, une
    /// minuterie à un coup lève le voile au bout de [`DELAI_VOILE_MS`]. Posé avant la création,
    /// le voile prend à `WM_CREATE` ; sur une fenêtre née, aussitôt : à poser alors quand elle
    /// est cachée, avant de la montrer.
    pub fn voiler_jusqu_a_la_prochaine_peinture(&self) {
        self.voilee.set(true);
        if let Some(h) = self.hwnd() {
            armer_le_voile(self, HWND(h as *mut c_void));
        }
    }

    /// La fenêtre, née, redevient discrète comme à sa naissance (voir [`Self::naitre_discrete`]),
    /// jusqu'à [`Self::sortir_de_la_discretion`] : masquée par DWM, outil sans activation. Montrée
    /// ainsi, elle se peint sans que rien ne paraisse à l'écran, ni dans la barre des tâches, et
    /// sans prendre le premier plan : l'appli la rapetisse et la peint ainsi avant de la garder
    /// cachée. Un voile en cours est levé sans la démasquer, et sa minuterie arrêtée : il n'a
    /// plus à la montrer. Sans fenêtre, rien ne se passe.
    pub fn redevenir_discrete(&self) {
        let Some(h) = self.hwnd() else {
            return;
        };
        let hwnd = HWND(h as *mut c_void);
        if self.voilee.replace(false) {
            // SAFETY: notre fenêtre ; une minuterie déjà arrêtée rend une erreur sans effet.
            let _ = unsafe { KillTimer(Some(hwnd), MINUTERIE_VOILE) };
        }
        self.discretion.set(Discretion::Tenue);
        // SAFETY: notre fenêtre, vivante ; lecture puis écriture de son style étendu.
        unsafe {
            let etendu = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, etendu | DISCRETS as isize);
        }
        masquer(hwnd, true);
    }

    /// Fin de la naissance discrète, la fenêtre une fois cachée : elle redevient une fenêtre
    /// ordinaire, qui s'active et prend son bouton au prochain affichage.
    pub fn sortir_de_la_discretion(&self) {
        if self.discretion.replace(Discretion::Aucune) == Discretion::Aucune {
            return;
        }
        let Some(h) = self.hwnd() else {
            return;
        };
        let hwnd = HWND(h as *mut c_void);
        // SAFETY: notre fenêtre, vivante ; lecture puis écriture de son style étendu.
        unsafe {
            let etendu = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, etendu & !(DISCRETS as isize));
        }
        masquer(hwnd, false);
    }
}

/// Masque la fenêtre par DWM, ou la démasque.
fn masquer(hwnd: HWND, masquee: bool) {
    let valeur = BOOL::from(masquee);
    // SAFETY: notre fenêtre ; `valeur` vit pendant l'appel, à sa taille.
    let fait = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            &valeur as *const BOOL as *const c_void,
            size_of::<BOOL>() as u32,
        )
    };
    if let Err(e) = fait {
        signaler(format_args!(
            "Masquage DWM de la fenêtre ({}) refusé : {e}",
            if masquee { "masquer" } else { "démasquer" }
        ));
    }
}

/// Masque la fenêtre voilée et arme la minuterie qui lèvera le voile si la peinture ne vient
/// pas (une minuterie déjà armée repart de zéro).
fn armer_le_voile(barre: &BarreDeTitre, hwnd: HWND) {
    masquer(hwnd, true);
    // SAFETY: notre fenêtre ; minuterie sans rappel, qui arrive en WM_TIMER à la procédure.
    if unsafe { SetTimer(Some(hwnd), MINUTERIE_VOILE, DELAI_VOILE_MS, None) } == 0 {
        // Sans minuterie, le voile ne tient pas le risque de cacher la fenêtre pour de bon.
        signaler(format_args!(
            "Minuterie du voile refusée : fenêtre montrée sans voile"
        ));
        lever_le_voile(barre, hwnd);
    }
}

/// `WM_CREATE`, après winit : la fenêtre est masquée (voile ou naissance discrète), puis le
/// rappel de l'appli pose sa place, puis les styles d'outil de la naissance discrète. Une
/// fenêtre outil compterait la place de `SetWindowPlacement` en coordonnées d'écran, et non
/// depuis la zone de travail.
pub(super) fn creee(barre: &BarreDeTitre, hwnd: HWND) {
    if barre.voilee.get() {
        armer_le_voile(barre, hwnd);
    } else if barre.discretion.get() != Discretion::Aucune {
        masquer(hwnd, true);
    }
    let rappel = barre.creation.borrow_mut().take();
    if let Some(rappel) = rappel {
        rappel(hwnd.0 as isize);
    }
    ecouter_le_presse_papiers(barre, hwnd);
    inscrire_les_depots(barre, hwnd);
    if barre.retenue.borrow().is_some() {
        poser_la_retenue(barre, hwnd);
    }
    if barre.discretion.get() == Discretion::Demandee {
        barre.discretion.set(Discretion::Tenue);
        // SAFETY: notre fenêtre, en cours de création ; lecture puis écriture de son style.
        unsafe {
            let etendu = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, etendu | DISCRETS as isize);
        }
    }
}

/// `WM_STYLECHANGING` : une fois la fenêtre née discrète, les styles étendus d'outil restent.
/// Pas avant : winit réécrit ses styles étendus pendant la création, et la fenêtre serait déjà un
/// outil quand le rappel de création pose sa place.
///
/// # Safety
/// Arguments d'un `WM_STYLECHANGING` en cours de traitement.
pub(super) unsafe fn garder_les_styles(barre: &BarreDeTitre, wparam: WPARAM, lparam: LPARAM) {
    if barre.discretion.get() == Discretion::Tenue && wparam.0 as i32 == GWL_EXSTYLE.0 {
        // SAFETY: lParam pointe un STYLESTRUCT valide pendant tout le message.
        let styles = unsafe { &mut *(lparam.0 as *mut STYLESTRUCT) };
        styles.styleNew |= DISCRETS;
    }
}

/// `WM_WINDOWPOSCHANGING` : pendant la naissance discrète, rien n'active la fenêtre.
///
/// # Safety
/// `lparam` est celui d'un `WM_WINDOWPOSCHANGING` en cours de traitement.
pub(super) unsafe fn sans_activation(barre: &BarreDeTitre, lparam: LPARAM) {
    if barre.discretion.get() != Discretion::Aucune {
        // SAFETY: lParam pointe un WINDOWPOS valide pendant tout le message.
        let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
        pos.flags |= SWP_NOACTIVATE;
    }
}

/// `WM_EXITSIZEMOVE`.
pub(super) fn deplacee(barre: &BarreDeTitre) {
    if let Some(rappel) = rappel(&barre.deplacement) {
        rappel();
    }
}

/// `WM_QUERYENDSESSION` : vrai si la fenêtre retient la fin de la session (une raison est
/// posée, et Windows ne la force pas).
pub(super) fn session_retenue(barre: &BarreDeTitre, lparam: LPARAM) -> bool {
    let forcee = lparam.0 as u32 & ENDSESSION_CRITICAL != 0;
    barre.retenue.borrow().is_some() && !forcee
}

/// Pose, ou retire, la raison de la retenue auprès de Windows. Un échec ne change que l'écran de
/// fermeture (sans raison dite) : le journal le dit.
fn poser_la_retenue(barre: &BarreDeTitre, hwnd: HWND) {
    let retenue = barre.retenue.borrow();
    // SAFETY: notre fenêtre, sur son fil (règle des deux fonctions).
    let resultat = unsafe {
        match retenue.as_ref() {
            Some(raison) => ShutdownBlockReasonCreate(hwnd, raison),
            None => ShutdownBlockReasonDestroy(hwnd),
        }
    };
    if let Err(e) = resultat
        && retenue.is_some()
    {
        signaler(format_args!(
            "Raison de la fin de session retenue non posée : {}",
            e.message()
        ));
    }
}

/// `WM_ENDSESSION`, la session se fermant.
pub(super) fn session_finie(barre: &BarreDeTitre) {
    if let Some(rappel) = rappel(&barre.fin_de_session) {
        rappel();
    }
}

/// Inscrit la fenêtre auprès de Windows pour les changements du presse-papiers, si un rappel les
/// attend et qu'elle ne l'est pas déjà.
fn ecouter_le_presse_papiers(barre: &BarreDeTitre, hwnd: HWND) {
    if barre.ecoute.get() || barre.presse_papiers.borrow().is_none() {
        return;
    }
    // SAFETY: notre fenêtre, vivante ; l'écoute ne lit pas le presse-papiers.
    match unsafe { AddClipboardFormatListener(hwnd) } {
        Ok(()) => barre.ecoute.set(true),
        Err(e) => signaler(format_args!("Écoute du presse-papiers refusée : {e}")),
    }
}

/// Inscrit la cible des dépôts de la fenêtre auprès de Windows, si un hôte les attend et
/// qu'elle ne l'est pas déjà.
fn inscrire_les_depots(barre: &BarreDeTitre, hwnd: HWND) {
    if barre.depots_inscrits.get() {
        return;
    }
    let Some(hote) = rappel(&barre.depots) else {
        return;
    };
    match depot::inscrire(hwnd.0 as isize, hote) {
        Ok(()) => barre.depots_inscrits.set(true),
        Err(e) => signaler(format_args!("Dépôt dans la fenêtre impossible : {e}")),
    }
}

/// `WM_DESTROY` : la cible des dépôts est retirée avant tout le reste.
pub(super) fn refuser_les_depots(barre: &BarreDeTitre, hwnd: HWND) {
    if barre.depots_inscrits.replace(false) {
        depot::retirer(hwnd.0 as isize);
    }
}

/// `WM_INPUTLANGCHANGE`.
pub(super) fn clavier_change(barre: &BarreDeTitre) {
    if let Some(rappel) = rappel(&barre.changement_de_clavier) {
        rappel();
    }
}

/// `WM_CLIPBOARDUPDATE`.
pub(super) fn presse_papiers_change(barre: &BarreDeTitre) {
    if let Some(rappel) = rappel(&barre.presse_papiers) {
        rappel();
    }
}

/// `WM_SETFOCUS`, après winit.
pub(super) fn clavier_revenu(barre: &BarreDeTitre) {
    if let Some(rappel) = rappel(&barre.retour_du_clavier) {
        rappel();
    }
}

/// `WM_KILLFOCUS`, après winit.
pub(super) fn clavier_parti(barre: &BarreDeTitre) {
    if let Some(rappel) = rappel(&barre.depart_du_clavier) {
        rappel();
    }
}

/// `WM_SIZE` et `WM_SHOWWINDOW`, après winit : voir [`BarreDeTitre::a_la_visibilite`]. Windows
/// envoie aussi `WM_SIZE` `SIZE_RESTORED` à une fenêtre cachée qu'on redimensionne (la réserve
/// lui rend sa taille une fois cachée) : elle n'est visible que si `WS_VISIBLE` est posé. De
/// même, une fenêtre montrée réduite ne se voit pas (R327).
pub(super) fn visibilite(barre: &BarreDeTitre, hwnd: HWND, msg: u32, wparam: WPARAM) {
    // SAFETY: simples lectures de l'état de notre fenêtre, vivante pendant son message.
    let visible = match msg {
        WM_SHOWWINDOW => wparam.0 != 0 && !unsafe { IsIconic(hwnd) }.as_bool(),
        WM_SIZE => match wparam.0 as u32 {
            SIZE_MINIMIZED => false,
            SIZE_RESTORED | SIZE_MAXIMIZED => unsafe { IsWindowVisible(hwnd) }.as_bool(),
            _ => return,
        },
        _ => return,
    };
    if let Some(rappel) = rappel(&barre.visibilite) {
        rappel(visible);
    }
}

/// `WM_NCDESTROY` : l'écoute du presse-papiers finit avec la fenêtre.
pub(super) fn ne_plus_ecouter(barre: &BarreDeTitre, hwnd: HWND) {
    if barre.ecoute.replace(false) {
        // SAFETY: notre fenêtre, pas encore détruite (son dernier message).
        let _ = unsafe { RemoveClipboardFormatListener(hwnd) };
    }
}

/// Lève le voile : la fenêtre a peint (ou la minuterie du voile a sonné).
fn lever_le_voile(barre: &BarreDeTitre, hwnd: HWND) {
    if !barre.voilee.replace(false) {
        return;
    }
    // SAFETY: notre fenêtre ; une minuterie déjà arrêtée rend une erreur sans effet.
    let _ = unsafe { KillTimer(Some(hwnd), MINUTERIE_VOILE) };
    if barre.discretion.get() == Discretion::Aucune {
        masquer(hwnd, false);
    }
}

/// `WM_TIMER` de la minuterie du voile : la peinture attendue n'est pas venue à temps.
pub(super) fn voile_echu(barre: &BarreDeTitre, hwnd: HWND) {
    lever_le_voile(barre, hwnd);
}

/// Après un `WM_PAINT` commencé à `debut`.
pub(super) fn peinte(barre: &BarreDeTitre, hwnd: HWND, debut: Instant) {
    if let Some(chronometre) = rappel(&barre.chronometre) {
        chronometre(debut, Instant::now());
    }
    barre.image_d_avant.set(false);
    // Voilée : son image est faite, elle peut paraître.
    lever_le_voile(barre, hwnd);
    let rappel = barre.peinture.borrow_mut().take();
    if let Some(rappel) = rappel {
        rappel();
    }
}

/// `WM_NCDESTROY` : les rappels tiennent peut-être l'appli, ils partent avec la fenêtre.
pub(super) fn oublier(barre: &BarreDeTitre) {
    barre.creation.borrow_mut().take();
    barre.deplacement.borrow_mut().take();
    barre.fin_de_session.borrow_mut().take();
    barre.peinture.borrow_mut().take();
    barre.chronometre.borrow_mut().take();
    barre.presse_papiers.borrow_mut().take();
    barre.retour_du_clavier.borrow_mut().take();
    barre.depart_du_clavier.borrow_mut().take();
    barre.visibilite.borrow_mut().take();
    barre.changement_de_mode.borrow_mut().take();
    barre.changement_de_clavier.borrow_mut().take();
    barre.depots.borrow_mut().take();
}
