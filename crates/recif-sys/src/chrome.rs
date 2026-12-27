//! La barre de titre maison, posée sur la fenêtre de winit (essai E1, voie A).
//!
//! - Un crochet CBT propre au fil de l'interface sous-classe la fenêtre dès sa création
//!   (`HCBT_CREATEWND`), avant son premier `WM_NCCALCSIZE` : la barre de titre de Windows
//!   n'apparaît jamais, même une image. winit crée la fenêtre dans sa boucle, après `show()` :
//!   on ne peut pas la sous-classer avant autrement.
//! - `WM_NCCALCSIZE` rend la barre de titre au client ; les bords gauche, droit et bas restent
//!   ceux de Windows (redimensionnement, ombre, accrochage). Agrandie, la fenêtre laisse 1 px
//!   de client du côté d'une barre des tâches masquée : une fenêtre qui couvre tout l'écran
//!   passe pour plein écran, et la barre ne ressort plus.
//! - `WM_NCHITTEST` déplace la fenêtre par le vide de la bande de titre, rend le bouton Agrandir
//!   à Windows (`HTMAXBUTTON`, pour le menu Snap Layouts) et redimensionne par le bord haut.
//! - Le bouton Agrandir est donc en zone non cliente : son survol et son appui sont suivis ici,
//!   puis signalés à l'appli, qui les transmet à Slint.
//! - `WM_GETMINMAXINFO` reste à Windows : sa place agrandie décrit l'écran principal, et Windows
//!   l'adapte à l'écran où la fenêtre s'agrandit, zone de travail comprise.
//! - `WM_WINDOWPOSCHANGING` écarte les tailles absurdes, comme Windows pour toute fenêtre (winit ne
//!   le fait pas, et une fenêtre démesurée arrête le moteur logiciel), et pose une fenêtre agrandie
//!   qui déborde de sa place sur la zone de travail de son écran, position comprise, cadre
//!   compris ; `WM_DPICHANGED` replace une fenêtre agrandie au cadre de son nouveau DPI et annonce
//!   de nouveau son client, pour que Slint le recompte.
//! - Les boutons Précédent et Suivant de la souris sont pris ici, dans toute la fenêtre, bande de
//!   titre comprise (zone non cliente), avant que Slint ne les donne à l'élément survolé.
//! - La vie de la fenêtre passe aussi par ici : sa création (`WM_CREATE`, après winit), la fin d'un
//!   déplacement (`WM_EXITSIZEMOVE`), sa prochaine peinture, le retour et le départ du clavier
//!   (`WM_SETFOCUS`, `WM_KILLFOCUS`, après winit : l'activité de la fenêtre pour Slint), sa
//!   visibilité (`WM_SIZE`, `WM_SHOWWINDOW`), la fin de la session (`WM_ENDSESSION`) et les
//!   changements du presse-papiers
//!   (`WM_CLIPBOARDUPDATE`) et de la disposition du clavier (`WM_INPUTLANGCHANGE`) sont signalés à l'appli ; la fin de la session peut être retenue
//!   pendant une opération (`WM_QUERYENDSESSION`, R127). La cible des dépôts de la fenêtre
//!   (`depot`) est inscrite à sa création et retirée au début de sa destruction (`WM_DESTROY`).
//! - Pendant que la fenêtre montre le menu de Windows (« Plus d'options »), les messages de ses
//!   sous-menus (`WM_INITMENUPOPUP`, `WM_DRAWITEM`, `WM_MEASUREITEM`, `WM_MENUCHAR`,
//!   `WM_MENUSELECT`) sont relayés à ses extensions (`menu_windows::relayer`). Pendant une boucle
//!   modale du shell ouverte dans un rappel de winit ([`BoucleModale`] : ce menu), les `WM_PAINT`
//!   de toutes ses fenêtres ne vont pas à winit, qui ne peut pas dessiner : chacune est validée,
//!   puis repeinte à la fin.
//! - Le cadre a la teinte et le fond que l'appli demande ([`BarreDeTitre::habiller`]) ; un changement du mode
//!   clair ou sombre des applis lui est signalé, et winit n'en sait rien (voir `theme`).
//! - Les travaux à faire hors de tout rappel de winit (le glisser sortant, tâche 13) arrivent par
//!   un message posté à la fenêtre (`differe`, R222).
//!
//! La procédure ne fait que des calculs et des messages : jamais d'écriture sur disque ni
//! d'attente (règle du fil de l'interface). L'état des barres des tâches, qui demande à
//! l'Explorateur, est donc lu sur un ouvrier, au premier besoin et aux changements des réglages
//! de la barre ou des écrans ; chaque fenêtre en reçoit la dernière lecture.
//!
//! Ici, la barre et l'aiguillage des messages ; le reste par responsabilité : `crochet` (le
//! crochet CBT et la file des barres préparées), `geometrie` (client, bornes, barres des
//! tâches), `barres` (lecture des barres des tâches masquées), `souris` (test de position,
//! bouton Agrandir, Précédent et Suivant), `vie` (rappels pour l'appli) et `differe` (travaux
//! hors des rappels de winit).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Instant;

use recif_core::chrome::ZonesTitre;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, HTMAXBUTTON, WM_APPCOMMAND, WM_CLIPBOARDUPDATE, WM_CREATE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DRAWITEM, WM_ENDSESSION, WM_EXITSIZEMOVE, WM_INITMENUPOPUP,
    WM_INPUTLANGCHANGE, WM_KILLFOCUS, WM_MEASUREITEM, WM_MENUCHAR, WM_MENUSELECT, WM_MOUSEMOVE,
    WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
    WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCXBUTTONDBLCLK, WM_NCXBUTTONDOWN,
    WM_NCXBUTTONUP, WM_PAINT, WM_QUERYENDSESSION, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SHOWWINDOW,
    WM_SIZE, WM_STYLECHANGING, WM_TIMER, WM_WINDOWPOSCHANGING, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN,
    WM_XBUTTONUP,
};

use crate::depot::Hote;
use crate::menu_windows;

mod barres;
mod crochet;
mod differe;
mod geometrie;
mod souris;
#[cfg(test)]
mod tests;
mod theme;
mod vie;

use barres::{Bord, barres_connues, barres_lues, message_barres, relire_les_barres};
pub use differe::Travail;
use differe::message_travaux;
use geometrie::{
    agrandie_a_son_nouveau_dpi, borner_position, calculer_client, concerne_les_barres, poser_barres,
};
use souris::{
    basculer_agrandissement, point_du_client, sens_de_la_commande, sens_du_bouton,
    suivre_sortie_non_cliente, tester_zone,
};
pub use theme::{Habit, ModeDesApplis};

/// Classe de la fenêtre principale, donnée à winit (`with_class_name`) : le crochet CBT ne
/// touche qu'elle.
pub const CLASSE_FENETRE: &str = "Recif.Fenetre";

/// Identifiant de notre sous-classement (« RECF »), à côté de celui de Slint.
const ID_SOUS_CLASSE: usize = 0x5245_4346;
/// Un geste de navigation reçu par la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sens {
    Precedent,
    Suivant,
}

/// Reçoit un geste de navigation, et le point du client, en pixels physiques, où la souris l'a
/// fait ; `None` pour une touche de clavier.
type SuiviNavigation = dyn Fn(Sens, Option<(i32, i32)>);
/// Ce qui reçoit la fenêtre à sa création (voir [`BarreDeTitre::a_la_creation`]).
type RappelCreation = Box<dyn FnOnce(isize)>;
/// Reçoit le début et la fin de chaque peinture.
type RappelPeinture = Box<dyn Fn(Instant, Instant)>;

/// Un rappel gardé pour plusieurs appels. Il est tenu par un `Rc`, cloné hors de la cellule avant
/// d'être appelé ([`rappel`]) : il peut alors en poser un autre ou s'oublier (une boucle de
/// messages imbriquée, une fenêtre détruite) sans emprunt de la cellule en cours.
type Rappel<F> = RefCell<Option<Rc<F>>>;

/// Le rappel gardé dans `cellule`, prêt à être appelé sans la tenir empruntée.
fn rappel<F: ?Sized>(cellule: &Rappel<F>) -> Option<Rc<F>> {
    cellule.borrow().clone()
}

thread_local! {
    /// Le nombre de boucles modales du shell en cours sur ce fil ([`BoucleModale`]).
    static BOUCLES_MODALES: Cell<u32> = const { Cell::new(0) };
    /// Les fenêtres de ce fil dont la peinture a été retenue pendant ces boucles, à repeindre à
    /// la fin de la dernière.
    static PEINTURES_RETENUES: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

/// Une boucle modale du shell en cours sur ce fil, ouverte depuis un rappel de winit : le menu de
/// Windows et l'entrée qu'il exécute (R183). Tant qu'elle vit, aucune fenêtre que `chrome`
/// sous-classe sur ce fil ne dessine, et la peinture de chacune est redemandée à sa fin (R195) ;
/// les travaux hors des rappels attendent aussi sa fin (`differe`). Le glisser sortant n'en est
/// pas une : il part hors de tout rappel de winit, qui dessine pendant sa boucle (R222).
///
/// Pendant une telle boucle, l'appli est dans un rappel de winit, qui ne peut donc donner la
/// peinture à aucune de ses fenêtres : il valide la fenêtre et redemande aussitôt une peinture
/// interne (`RedrawWindow(RDW_INTERNALPAINT)`), que la boucle modale lui rend au tour suivant.
/// Une peinture en attente, de la fenêtre du menu ou d'une autre fenêtre de Récif (toutes vivent
/// sur ce fil), ferait ainsi tourner la boucle sur un cœur, à vide. La procédure de `chrome`
/// répond donc elle-même aux `WM_PAINT` de toutes ses fenêtres (`ValidateRect`) le temps de la
/// boucle, et note celles qu'elle a retenues. Des boucles imbriquées se comptent.
#[must_use = "la boucle modale finit quand ce garde est détruit"]
pub struct BoucleModale {
    /// Propre au fil qui l'a commencée.
    _fil: PhantomData<*const ()>,
}

impl BoucleModale {
    /// Commence une boucle modale sur ce fil, jusqu'à la destruction du garde rendu.
    pub fn commencer() -> Self {
        BOUCLES_MODALES.with(|boucles| boucles.set(boucles.get() + 1));
        Self { _fil: PhantomData }
    }
}

impl Drop for BoucleModale {
    fn drop(&mut self) {
        let restantes = BOUCLES_MODALES.with(|boucles| {
            boucles.set(boucles.get().saturating_sub(1));
            boucles.get()
        });
        if restantes > 0 {
            return;
        }
        for hwnd in PEINTURES_RETENUES.with(|retenues| std::mem::take(&mut *retenues.borrow_mut()))
        {
            // SAFETY: simple demande de peinture d'une fenêtre de ce fil, encore vivante (une
            // fenêtre détruite sort de la liste à `WM_NCDESTROY`).
            let _ = unsafe { InvalidateRect(Some(HWND(hwnd as *mut c_void)), None, false) };
        }
        differe::reposter_les_retenus();
    }
}

/// Vrai si une boucle modale du shell tourne sur ce fil ([`BoucleModale`]).
fn en_boucle_modale() -> bool {
    BOUCLES_MODALES.with(Cell::get) > 0
}

/// Note que la peinture de `hwnd` a été retenue, pour la redemander à la fin des boucles.
fn retenir_la_peinture(hwnd: HWND) {
    PEINTURES_RETENUES.with(|retenues| {
        let mut retenues = retenues.borrow_mut();
        if !retenues.contains(&(hwnd.0 as isize)) {
            retenues.push(hwnd.0 as isize);
        }
    });
}

/// Oublie la peinture retenue d'une fenêtre détruite : son numéro pourrait resservir.
fn oublier_la_peinture(hwnd: HWND) {
    PEINTURES_RETENUES.with(|retenues| retenues.borrow_mut().retain(|&h| h != hwnd.0 as isize));
}

/// La barre de titre maison d'une fenêtre : ses zones, et l'état du bouton Agrandir.
pub struct BarreDeTitre {
    /// La fenêtre sous-classée ; 0 avant sa création et après sa destruction.
    hwnd: Cell<isize>,
    zones: RefCell<ZonesTitre>,
    /// Reçoit `(survol, appui)` du bouton Agrandir à chaque changement.
    bouton: Box<dyn Fn(bool, bool)>,
    /// Reçoit les boutons Précédent et Suivant de la souris (voir [`Self::suivre_navigation`]).
    navigation: Rappel<SuiviNavigation>,
    survol: Cell<bool>,
    appui: Cell<bool>,
    /// Les barres des tâches masquées (écran, bord), lues sur un ouvrier : voir
    /// [`barres::lire_barres`] et [`barres::barres_connues`].
    barres_masquees: RefCell<Vec<(isize, Bord)>>,
    /// Voir [`Self::a_la_creation`], [`Self::apres_deplacement`] et
    /// [`Self::apres_la_prochaine_peinture`].
    creation: RefCell<Option<RappelCreation>>,
    deplacement: Rappel<dyn Fn()>,
    fin_de_session: Rappel<dyn Fn()>,
    /// Voir [`Self::retenir_la_fin_de_session`] : la raison montrée par Windows, tant qu'elle
    /// tient.
    retenue: RefCell<Option<windows::core::HSTRING>>,
    peinture: RefCell<Option<Box<dyn FnOnce()>>>,
    /// Voir [`Self::chronometrer_les_peintures`].
    chronometre: Rappel<dyn Fn(Instant, Instant)>,
    /// Voir [`Self::suivre_le_presse_papiers`] ; `ecoute` est vrai tant que la fenêtre est
    /// inscrite auprès de Windows (`AddClipboardFormatListener`).
    presse_papiers: Rappel<dyn Fn()>,
    ecoute: Cell<bool>,
    /// Voir [`Self::au_retour_du_clavier`].
    retour_du_clavier: Rappel<dyn Fn()>,
    /// Voir [`Self::au_depart_du_clavier`].
    depart_du_clavier: Rappel<dyn Fn()>,
    /// Voir [`Self::a_la_visibilite`].
    visibilite: Rappel<dyn Fn(bool)>,
    /// Voir [`Self::voiler_jusqu_a_la_prochaine_peinture`].
    voilee: Cell<bool>,
    /// Voir [`Self::naitre_discrete`].
    discretion: Cell<vie::Discretion>,
    /// Voir [`Self::accepter_les_depots`] ; `depots_inscrits` est vrai tant que la cible de la
    /// fenêtre est inscrite auprès de Windows (`RegisterDragDrop`).
    depots: Rappel<dyn Hote>,
    depots_inscrits: Cell<bool>,
    /// Voir [`Self::faire_hors_des_rappels`] : les travaux qui attendent leur message.
    travaux: RefCell<VecDeque<Travail>>,
    /// Le mode des applis, lu à la dernière annonce de Windows (voir [`theme`]).
    mode: Cell<ModeDesApplis>,
    /// Le message précédent annonçait une couleur, sans changer le mode.
    couleur_annoncee: Cell<bool>,
    /// Voir [`Self::au_changement_de_mode`].
    changement_de_mode: Rappel<dyn Fn()>,
    /// Voir [`vie`] : une autre disposition du clavier.
    changement_de_clavier: Rappel<dyn Fn()>,
    /// Voir [`Self::habiller`].
    habit: Cell<Option<Habit>>,
    /// Voir [`Self::a_une_image_d_avant`].
    image_d_avant: Cell<bool>,
    /// Le client, en pixels, à la dernière annonce de sa taille.
    client: Cell<(i32, i32)>,
}

impl BarreDeTitre {
    /// Prépare la barre de la prochaine fenêtre de classe [`CLASSE_FENETRE`] créée sur ce fil :
    /// à appeler sur le fil de l'interface avant de créer la fenêtre. Plusieurs barres préparées
    /// avant leurs fenêtres sont servies dans l'ordre. `bouton(survol, appui)` signale l'état du
    /// bouton Agrandir ; il est appelé depuis la procédure de fenêtre et ne doit donc rien
    /// écrire dans Slint directement (passer par `upgrade_in_event_loop`).
    ///
    /// Toute fenêtre de Récif doit être créée juste après un `preparer` : une seule fonction
    /// crée les fenêtres (`creer` dans `app/src/fenetre.rs`), et les suivantes passeront par
    /// elle. Le crochet n'est posé que pendant l'attente : une fenêtre de notre classe créée
    /// sans barre préparée n'aurait pas de barre de titre maison.
    pub fn preparer(zones: ZonesTitre, bouton: Box<dyn Fn(bool, bool)>) -> Rc<BarreDeTitre> {
        let barre = Rc::new(BarreDeTitre {
            hwnd: Cell::new(0),
            zones: RefCell::new(zones),
            bouton,
            navigation: RefCell::new(None),
            survol: Cell::new(false),
            appui: Cell::new(false),
            barres_masquees: RefCell::new(barres_connues()),
            creation: RefCell::new(None),
            deplacement: RefCell::new(None),
            fin_de_session: RefCell::new(None),
            retenue: RefCell::new(None),
            peinture: RefCell::new(None),
            chronometre: RefCell::new(None),
            presse_papiers: RefCell::new(None),
            ecoute: Cell::new(false),
            retour_du_clavier: RefCell::new(None),
            depart_du_clavier: RefCell::new(None),
            visibilite: RefCell::new(None),
            voilee: Cell::new(false),
            discretion: Cell::new(vie::Discretion::Aucune),
            depots: RefCell::new(None),
            depots_inscrits: Cell::new(false),
            travaux: RefCell::new(VecDeque::new()),
            mode: Cell::new(ModeDesApplis::lire()),
            couleur_annoncee: Cell::new(false),
            changement_de_mode: RefCell::new(None),
            changement_de_clavier: RefCell::new(None),
            habit: Cell::new(None),
            image_d_avant: Cell::new(false),
            client: Cell::new((0, 0)),
        });
        crochet::attendre(barre.clone());
        barre
    }

    /// Retire une barre préparée dont la fenêtre ne naîtra pas (composant Slint qui n'a pas
    /// pu être créé) : sinon la fenêtre suivante la prendrait.
    pub fn abandonner(self: &Rc<Self>) {
        crochet::abandonner(self);
    }

    /// Remplace les zones annoncées par Slint (pixels logiques).
    pub fn poser_zones(&self, zones: ZonesTitre) {
        *self.zones.borrow_mut() = zones;
    }

    /// La fenêtre sous-classée, une fois créée, et tant qu'elle n'est pas détruite.
    pub fn hwnd(&self) -> Option<isize> {
        Some(self.hwnd.get()).filter(|&h| h != 0)
    }

    /// Signale les boutons Précédent et Suivant de la souris où qu'ils soient dans la fenêtre,
    /// bande de titre comprise, et les touches Précédent et Suivant d'un clavier multimédia.
    /// Ces boutons ne vont plus à Slint. Avec le geste, le point du client où est la souris ;
    /// `None` pour une touche. Comme `bouton` de [`Self::preparer`], `rappel` est
    /// appelé depuis la procédure de fenêtre : il ne doit rien écrire dans Slint directement.
    pub fn suivre_navigation(&self, rappel: Box<SuiviNavigation>) {
        *self.navigation.borrow_mut() = Some(rappel.into());
    }

    /// Vrai si la navigation est suivie : ses boutons sont alors pris ici.
    fn suit_la_navigation(&self) -> bool {
        self.navigation.borrow().is_some()
    }

    /// Signale un geste de navigation ; faux s'il n'est pas suivi.
    fn naviguer(&self, sens: Sens, point: Option<(i32, i32)>) -> bool {
        match rappel(&self.navigation) {
            Some(rappel) => {
                rappel(sens, point);
                true
            }
            None => false,
        }
    }

    /// Pose l'état du bouton Agrandir, et le signale s'il a changé.
    fn poser_bouton(&self, survol: bool, appui: bool) {
        let avant = (self.survol.replace(survol), self.appui.replace(appui));
        if avant != (survol, appui) {
            (self.bouton)(survol, appui);
        }
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    donnees: usize,
) -> LRESULT {
    // SAFETY: `donnees` est le Box<Rc<BarreDeTitre>> posé par `installer`, libéré à
    // WM_NCDESTROY seulement : valide à l'entrée de chaque message. La destruction peut
    // arriver pendant ce message même (une boucle imbriquée, celle du glisser, distribue le
    // `WM_NCDESTROY`) et libérer la dernière référence : une référence forte tient la barre
    // jusqu'au retour de la procédure. Après une telle boucle, `hwnd` n'est plus vivante :
    // rien ne lui est plus transmis.
    let garde = Rc::clone(unsafe { &*(donnees as *const Rc<BarreDeTitre>) });
    let barre: &BarreDeTitre = &garde;
    let sur_agrandir = wparam.0 as u32 == HTMAXBUTTON;
    let couleur_annoncee = barre.couleur_annoncee.take();
    match msg {
        // SAFETY: arguments du WM_NCCALCSIZE en cours, pour notre fenêtre.
        WM_NCCALCSIZE => return unsafe { calculer_client(barre, hwnd, msg, wparam, lparam) },
        WM_NCHITTEST => {
            // SAFETY: message de notre fenêtre, transmis tel quel.
            let defaut = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            return tester_zone(barre, hwnd, defaut, lparam);
        }
        // SAFETY (deux blocs) : arguments du WM_WINDOWPOSCHANGING en cours, pour notre fenêtre.
        WM_WINDOWPOSCHANGING => unsafe {
            if couleur_annoncee {
                theme::sans_recalcul(lparam);
            }
            vie::sans_activation(barre, lparam);
            return borner_position(hwnd, msg, wparam, lparam);
        },
        // SAFETY: arguments du WM_STYLECHANGING en cours.
        WM_STYLECHANGING => unsafe { vie::garder_les_styles(barre, wparam, lparam) },
        // Masquage de la barre des tâches, écrans branchés ou déplacés : l'état se relit sur un
        // ouvrier, rarement, et non à chaque dimensionnement.
        // SAFETY: arguments du WM_SETTINGCHANGE en cours.
        WM_SETTINGCHANGE if unsafe { concerne_les_barres(lparam) } => relire_les_barres(),
        WM_DISPLAYCHANGE => relire_les_barres(),
        // Une lecture des barres a fini.
        _ if msg != 0 && msg == message_barres() => {
            poser_barres(barre, hwnd, barres_lues());
            return LRESULT(0);
        }
        // Les travaux hors des rappels de winit : ce message vient de sa boucle, pas de son
        // gestionnaire d'événements (R222).
        _ if msg != 0 && msg == message_travaux() => {
            differe::recu(&garde);
            return LRESULT(0);
        }
        WM_CREATE => {
            // SAFETY: message de notre fenêtre, transmis tel quel : winit y pose sa taille.
            let reponse = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            // Inscrite d'abord : une lecture qui finit ensuite lui sera postée. Une lecture a
            // pu finir depuis la préparation de la barre.
            barres::inscrire(hwnd);
            *barre.barres_masquees.borrow_mut() = barres_lues();
            // winit vient de lui donner la teinte de Windows.
            theme::teindre_le_cadre(barre, hwnd);
            vie::creee(barre, hwnd);
            return reponse;
        }
        WM_DPICHANGED => {
            // SAFETY: message de notre fenêtre, transmis tel quel : winit y suit l'échelle.
            let reponse = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            agrandie_a_son_nouveau_dpi(hwnd, (wparam.0 & 0xFFFF) as u32);
            return reponse;
        }
        WM_EXITSIZEMOVE => vie::deplacee(barre),
        WM_QUERYENDSESSION if vie::session_retenue(barre, lparam) => return LRESULT(0),
        WM_ENDSESSION if wparam.0 != 0 => vie::session_finie(barre),
        WM_CLIPBOARDUPDATE => vie::presse_papiers_change(barre),
        WM_INPUTLANGCHANGE => vie::clavier_change(barre),
        WM_SETFOCUS => {
            // SAFETY: message de notre fenêtre, transmis tel quel : winit y rend Slint actif.
            let reponse = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            vie::clavier_revenu(barre);
            return reponse;
        }
        WM_KILLFOCUS => {
            // SAFETY: message de notre fenêtre, transmis tel quel : winit y rend Slint inactif.
            let reponse = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            vie::clavier_parti(barre);
            return reponse;
        }
        WM_SIZE | WM_SHOWWINDOW => {
            // SAFETY: message de notre fenêtre, transmis tel quel : winit y suit sa taille.
            let reponse = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if msg == WM_SIZE {
                theme::couvrir_le_decouvert(barre, hwnd, lparam);
            }
            vie::visibilite(barre, hwnd, msg, wparam);
            return reponse;
        }
        // La minuterie est à nous : winit ne la voit pas.
        WM_TIMER if wparam.0 == vie::MINUTERIE_VOILE => {
            vie::voile_echu(barre, hwnd);
            return LRESULT(0);
        }
        // Pendant une boucle modale du shell sur ce fil, winit ne peut pas dessiner : la
        // peinture attend sa fin ([`BoucleModale`]).
        WM_PAINT if en_boucle_modale() => {
            // SAFETY: notre fenêtre, validée entière.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            retenir_la_peinture(hwnd);
            return LRESULT(0);
        }
        WM_PAINT => {
            // SAFETY: message de notre fenêtre, transmis tel quel : winit y dessine.
            let debut = Instant::now();
            let reponse = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            vie::peinte(barre, hwnd, debut);
            // Pendant un glisser, le dessin a pu poser une minuterie de Slint (la limitation des
            // images) : le battement la suit (R223).
            crate::glisser::reveiller();
            return reponse;
        }
        WM_NCMOUSEMOVE => {
            if sur_agrandir {
                barre.poser_bouton(true, barre.appui.get());
                suivre_sortie_non_cliente(hwnd);
            } else {
                // Appui puis glissement hors du bouton : il se relâche, et un relâché revenu
                // dessus n'agrandit pas.
                barre.poser_bouton(false, false);
            }
        }
        WM_NCMOUSELEAVE | WM_MOUSEMOVE => barre.poser_bouton(false, false),
        // Le clic sur Agrandir est traité ici, sans DefWindowProc, qui suivrait le bouton
        // système à sa façon : appui à la descente, bascule au relâché dessus.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if sur_agrandir => {
            barre.poser_bouton(true, true);
            return LRESULT(0);
        }
        WM_NCLBUTTONUP if sur_agrandir => {
            if barre.appui.get() {
                basculer_agrandissement(hwnd);
            }
            barre.poser_bouton(true, false);
            return LRESULT(0);
        }
        // Précédent et Suivant de la souris : pris à l'appui (Slint ne doit voir ni l'appui ni
        // le relâché, sans quoi l'élément survolé garderait la souris), signalés au relâché.
        WM_XBUTTONDOWN | WM_XBUTTONDBLCLK | WM_NCXBUTTONDOWN | WM_NCXBUTTONDBLCLK
            if barre.suit_la_navigation() && sens_du_bouton(wparam).is_some() =>
        {
            return LRESULT(1);
        }
        WM_XBUTTONUP | WM_NCXBUTTONUP => {
            let point = point_du_client(hwnd, lparam, msg == WM_NCXBUTTONUP);
            if let Some(sens) = sens_du_bouton(wparam)
                && barre.naviguer(sens, Some(point))
            {
                return LRESULT(1);
            }
        }
        WM_APPCOMMAND => {
            if let Some(sens) = sens_de_la_commande(lparam)
                && barre.naviguer(sens, None)
            {
                return LRESULT(1);
            }
        }
        // Le menu de Windows montré par cette fenêtre (« Plus d'options ») : ses sous-menus et
        // leurs dessins vont à ses extensions.
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR | WM_MENUSELECT => {
            if let Some(reponse) = menu_windows::relayer(msg, wparam, lparam) {
                return reponse;
            }
        }
        // Avant tout le reste : plus aucun dépôt n'arrive à une fenêtre qui se défait.
        WM_DESTROY => vie::refuser_les_depots(barre, hwnd),
        WM_NCDESTROY => {
            barres::desinscrire(hwnd);
            oublier_la_peinture(hwnd);
            vie::ne_plus_ecouter(barre, hwnd);
            barre.hwnd.set(0);
            differe::abandonner(barre);
            vie::oublier(barre);
            // SAFETY: dernier message de la fenêtre : le sous-classement part, puis `donnees`
            // est libéré ; plus rien ne le lira.
            unsafe {
                let reponse = DefSubclassProc(hwnd, msg, wparam, lparam);
                let _ = RemoveWindowSubclass(hwnd, Some(procedure), ID_SOUS_CLASSE);
                drop(Box::from_raw(donnees as *mut Rc<BarreDeTitre>));
                return reponse;
            }
        }
        _ => {}
    }
    // winit n'en tire que le thème de la fenêtre, qui est à l'appli (voir `theme`).
    if msg == WM_SETTINGCHANGE {
        let meme_mode = theme::relire(barre, hwnd);
        // SAFETY: message de notre fenêtre, à qui winit donnerait la même réponse.
        let reponse = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        // SAFETY: arguments du WM_SETTINGCHANGE en cours.
        let couleur = unsafe { theme::annonce_une_couleur(lparam) };
        barre.couleur_annoncee.set(meme_mode && couleur);
        return reponse;
    }
    // SAFETY: message de notre fenêtre, transmis tel quel.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
