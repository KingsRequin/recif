//! Les barres des tâches masquées automatiquement : où elles sont, et ce que la fenêtre agrandie
//! doit leur laisser (1 px de leur côté, sinon elle passe pour plein écran et la barre ne
//! ressort plus).
//!
//! `SHAppBarMessage` interroge l'Explorateur et peut attendre : l'état est lu par
//! [`lire_barres`] sur un ouvrier, jamais sur le fil de l'interface, puis la décision est pure
//! ([`barres_masquees`], [`retrait`]). La dernière lecture est partagée par toutes les
//! fenêtres : une fenêtre qui naît la prend telle quelle ([`barres_connues`]), et chaque
//! lecture finie est postée aux fenêtres nées ([`message_barres`]).

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, ABM_GETSTATE,
    ABM_GETTASKBARPOS, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowRect, PostMessageW, RegisterWindowMessageW,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::incidents::signaler;

/// Un bord d'écran, où peut se tenir une barre des tâches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bord {
    Gauche,
    Haut,
    Droite,
    Bas,
}

impl Bord {
    /// Dans l'ordre où l'on cherche le bord d'une barre : le bas d'abord, seul bord de la
    /// barre des tâches de Windows 11.
    const TOUS: [Bord; 4] = [Bord::Bas, Bord::Haut, Bord::Gauche, Bord::Droite];

    fn abe(self) -> u32 {
        match self {
            Bord::Gauche => ABE_LEFT,
            Bord::Haut => ABE_TOP,
            Bord::Droite => ABE_RIGHT,
            Bord::Bas => ABE_BOTTOM,
        }
    }

    fn depuis_abe(abe: u32) -> Option<Bord> {
        Bord::TOUS.into_iter().find(|b| b.abe() == abe)
    }
}

/// Un écran : son identifiant (`HMONITOR`, stable tant que les écrans ne changent pas, et le
/// même quel que soit le DPI du processus) et son rectangle complet.
type Ecran = (isize, RECT);

/// Ce que Windows dit des barres des tâches.
#[derive(Debug, Default)]
pub(super) struct LectureBarres {
    ecrans: Vec<Ecran>,
    /// Les barres masquées déclarées écran par écran (`ABM_GETAUTOHIDEBAREX`).
    declarees: Vec<(isize, Bord)>,
    /// Le masquage automatique est coché (`ABM_GETSTATE`) ; il vaut pour toutes les barres.
    masquage_auto: bool,
    /// La barre principale (`ABM_GETTASKBARPOS`) : son rectangle affiché et son bord.
    principale: Option<(RECT, Bord)>,
    /// Les barres des autres écrans (`Shell_SecondaryTrayWnd`), dont le bord se déduit.
    secondaires: Vec<RECT>,
}

/// L'écran dont la barre `barre` occupe le bord `bord` : même étendue le long de ce bord, et le
/// bord de l'écran dans l'épaisseur de la barre (affichée, elle s'y appuie ; masquée, elle le
/// chevauche).
fn ecran_au_bord(barre: &RECT, bord: Bord, ecrans: &[Ecran]) -> Option<isize> {
    ecrans
        .iter()
        .find(|(_, e)| match bord {
            Bord::Bas | Bord::Haut => {
                let ligne = if bord == Bord::Bas { e.bottom } else { e.top };
                (barre.left, barre.right) == (e.left, e.right)
                    && (barre.top..=barre.bottom).contains(&ligne)
            }
            Bord::Gauche | Bord::Droite => {
                let ligne = if bord == Bord::Gauche {
                    e.left
                } else {
                    e.right
                };
                (barre.top, barre.bottom) == (e.top, e.bottom)
                    && (barre.left..=barre.right).contains(&ligne)
            }
        })
        .map(|&(id, _)| id)
}

/// Les barres masquées, par écran et bord : celles que Windows déclare, puis, si le masquage
/// automatique est coché, celles repérées par leur rectangle. Les barres des autres écrans
/// (`Shell_SecondaryTrayWnd`) sont repérées même quand Windows en déclare : il peut ne déclarer
/// que la principale. La principale, avec son bord, n'est repérée que s'il ne déclare rien
/// (constaté sur Windows 11). Aucune barre n'est comptée deux fois.
pub(super) fn barres_masquees(lecture: &LectureBarres) -> Vec<(isize, Bord)> {
    let mut barres = lecture.declarees.clone();
    if !lecture.masquage_auto {
        return barres;
    }
    let ecrans = &lecture.ecrans;
    let principale = lecture
        .principale
        .filter(|_| lecture.declarees.is_empty())
        .and_then(|(rect, bord)| Some((ecran_au_bord(&rect, bord, ecrans)?, bord)));
    let secondaires = lecture.secondaires.iter().filter_map(|rect| {
        Bord::TOUS
            .into_iter()
            .find_map(|bord| Some((ecran_au_bord(rect, bord, ecrans)?, bord)))
    });
    for barre in principale.into_iter().chain(secondaires) {
        if !barres.contains(&barre) {
            barres.push(barre);
        }
    }
    barres
}

/// Les pixels que le client de la fenêtre agrandie laisse de chaque côté.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Retrait {
    pub(super) gauche: i32,
    pub(super) haut: i32,
    pub(super) droite: i32,
    pub(super) bas: i32,
}

/// 1 px du côté de chaque barre masquée de l'écran `ecran`.
pub(super) fn retrait(barres: &[(isize, Bord)], ecran: isize) -> Retrait {
    let mut retrait = Retrait::default();
    for &(_, bord) in barres.iter().filter(|(e, _)| *e == ecran) {
        match bord {
            Bord::Gauche => retrait.gauche = 1,
            Bord::Haut => retrait.haut = 1,
            Bord::Droite => retrait.droite = 1,
            Bord::Bas => retrait.bas = 1,
        }
    }
    retrait
}

/// Les écrans, dans l'ordre de Windows.
fn ecrans() -> Vec<Ecran> {
    unsafe extern "system" fn ajouter(
        ecran: HMONITOR,
        _: HDC,
        rect: *mut RECT,
        donnees: LPARAM,
    ) -> BOOL {
        // SAFETY: `donnees` est le Vec de `ecrans`, vivant pendant toute l'énumération ;
        // `rect` est fourni par Windows pour la durée de l'appel.
        unsafe { (*(donnees.0 as *mut Vec<Ecran>)).push((ecran.0 as isize, *rect)) };
        true.into()
    }
    let mut ecrans: Vec<Ecran> = Vec::new();
    // SAFETY: énumération synchrone ; le pointeur sur `ecrans` ne sert que pendant l'appel.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(ajouter),
            LPARAM(&mut ecrans as *mut Vec<Ecran> as isize),
        )
    };
    ecrans
}

fn donnees_barre() -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    }
}

/// Lit l'état des barres des tâches. `SHAppBarMessage` interroge l'Explorateur et peut donc
/// attendre : à ne jamais appeler pendant un message de dimensionnement. Le processus doit déjà
/// être conscient du DPI (winit l'est dès `choisir_moteur`) : sinon les écrans à une autre
/// échelle sont virtualisés et leurs barres, en pixels physiques, ne s'y retrouvent pas.
pub(super) fn lire_barres() -> LectureBarres {
    let ecrans = ecrans();
    let mut declarees = Vec::new();
    for &(id, rect) in &ecrans {
        for bord in Bord::TOUS {
            let mut donnees = APPBARDATA {
                uEdge: bord.abe(),
                rc: rect,
                ..donnees_barre()
            };
            // SAFETY: structure locale complète ; le message ne fait que lire.
            if unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut donnees) } != 0 {
                declarees.push((id, bord));
            }
        }
    }
    let mut etat = donnees_barre();
    // SAFETY: structure locale complète ; le message ne fait que lire.
    let masquage_auto = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut etat) } as u32 & ABS_AUTOHIDE;
    let mut position = donnees_barre();
    // SAFETY: structure locale complète ; Windows y écrit le rectangle et le bord.
    let principale = (unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut position) } != 0)
        .then(|| Some((position.rc, Bord::depuis_abe(position.uEdge)?)))
        .flatten();
    let mut secondaires = Vec::new();
    let mut precedente = None;
    // SAFETY: recherche de fenêtres par classe et lecture de leur rectangle : ni message
    // envoyé à l'Explorateur, ni attente.
    while let Ok(barre) = unsafe {
        FindWindowExW(
            None,
            precedente,
            w!("Shell_SecondaryTrayWnd"),
            PCWSTR::null(),
        )
    } {
        let mut rect = RECT::default();
        // SAFETY: fenêtre trouvée à l'instant, structure locale.
        if unsafe { GetWindowRect(barre, &mut rect) }.is_ok() {
            secondaires.push(rect);
        }
        precedente = Some(barre);
    }
    LectureBarres {
        ecrans,
        declarees,
        masquage_auto: masquage_auto != 0,
        principale,
        secondaires,
    }
}

/// Une lecture des barres à la fois, et au plus une de plus, demandée pendant elle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Lectures {
    /// Une lecture a fini : les barres connues valent quelque chose.
    faite: bool,
    en_cours: bool,
    /// Une lecture a été demandée pendant celle en cours : elle la suivra.
    encore: bool,
}

impl Lectures {
    const fn new() -> Self {
        Self {
            faite: false,
            en_cours: false,
            encore: false,
        }
    }

    /// Une lecture est voulue : vrai s'il faut la lancer maintenant.
    fn demander(&mut self) -> bool {
        if self.en_cours {
            self.encore = true;
            return false;
        }
        self.en_cours = true;
        true
    }

    /// La première lecture, si aucune n'a été faite ni demandée : vrai s'il faut la lancer.
    fn demander_la_premiere(&mut self) -> bool {
        !self.faite && !self.en_cours && self.demander()
    }

    /// La lecture en cours a fini : vrai s'il faut en faire une autre tout de suite.
    fn finie(&mut self) -> bool {
        self.faite = true;
        self.en_cours = std::mem::take(&mut self.encore);
        self.en_cours
    }

    /// La lecture n'a pas pu partir.
    fn abandonner(&mut self) {
        self.en_cours = false;
        self.encore = false;
    }
}

/// Ce que les fenêtres et l'ouvrier des lectures se partagent.
struct Partage {
    /// La dernière lecture ; vide tant qu'aucune n'a fini.
    barres: Vec<(isize, Bord)>,
    lectures: Lectures,
    /// Les fenêtres nées, à prévenir de chaque lecture finie.
    fenetres: Vec<isize>,
}

static PARTAGE: Mutex<Partage> = Mutex::new(Partage {
    barres: Vec::new(),
    lectures: Lectures::new(),
    fenetres: Vec::new(),
});

fn partage() -> MutexGuard<'static, Partage> {
    PARTAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Le message posté à une fenêtre quand une lecture des barres a fini ; 0 si Windows le refuse
/// (rien n'est alors posté : la fenêtre garde ce qu'elle a lu à sa naissance).
pub(super) fn message_barres() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: nom constant terminé par 0.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("Recif.BarresDesTaches")) })
}

/// Les barres connues, pour une fenêtre qui naît ; la première fois, leur lecture part.
pub(super) fn barres_connues() -> Vec<(isize, Bord)> {
    let (barres, lancer) = {
        let mut p = partage();
        (p.barres.clone(), p.lectures.demander_la_premiere())
    };
    if lancer {
        lancer_lecture();
    }
    barres
}

/// Les réglages de la barre des tâches ou les écrans ont changé : les barres se relisent.
pub(super) fn relire_les_barres() {
    if partage().lectures.demander() {
        lancer_lecture();
    }
}

/// La fenêtre `hwnd` est née : elle sera prévenue des lectures finies.
pub(super) fn inscrire(hwnd: HWND) {
    let mut p = partage();
    let h = hwnd.0 as isize;
    if !p.fenetres.contains(&h) {
        p.fenetres.push(h);
    }
}

/// La fenêtre `hwnd` est détruite : plus rien ne lui est posté.
pub(super) fn desinscrire(hwnd: HWND) {
    let h = hwnd.0 as isize;
    partage().fenetres.retain(|&f| f != h);
}

/// Lit les barres sur un ouvrier, puis prévient les fenêtres nées ; relit tant qu'une lecture a
/// été demandée pendant la précédente.
fn lancer_lecture() {
    let fil = thread::Builder::new()
        .name("recif-barres".into())
        .spawn(|| {
            loop {
                let barres = barres_masquees(&lire_barres());
                let mut p = partage();
                p.barres = barres;
                let message = message_barres();
                if message != 0 {
                    // Sous le verrou : une fenêtre détruite s'est désinscrite avant, ou le
                    // sera après ce message, qu'elle ignorera.
                    for &h in &p.fenetres {
                        // SAFETY: message sans données ; une fenêtre partie le refuse.
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(h as *mut _)),
                                message,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
                if !p.lectures.finie() {
                    return;
                }
            }
        });
    if let Err(e) = fil {
        signaler(format_args!(
            "Lecture des barres des tâches impossible : {e}"
        ));
        partage().lectures.abandonner();
    }
}

/// Les barres de la dernière lecture.
pub(super) fn barres_lues() -> Vec<(isize, Bord)> {
    partage().barres.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_lecture_a_la_fois_et_une_de_plus_au_plus() {
        let mut l = Lectures::new();
        assert!(l.demander_la_premiere(), "la première part");
        assert!(!l.demander_la_premiere(), "déjà en cours");
        assert!(!l.demander(), "une de plus, après celle-ci");
        assert!(!l.demander(), "pas deux de plus");
        assert!(l.finie(), "celle demandée pendant la lecture part");
        assert!(!l.finie(), "plus rien ensuite");
        assert!(!l.demander_la_premiere(), "une lecture est faite");
        assert!(l.demander(), "un changement de réglage relit");
        l.abandonner();
        assert!(l.demander(), "après un échec, la suivante part");
    }

    #[test]
    fn lecture_des_barres_voit_les_ecrans() {
        assert!(!lire_barres().ecrans.is_empty());
    }

    // ---- La décision, sur des écrans inventés ----

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Trois écrans d'échelles différentes, en pixels physiques : l'un à droite, plus grand, l'autre à gauche de l'origine.
    fn ecrans_essai() -> Vec<Ecran> {
        vec![
            (1, r(0, 0, 1920, 1080)),
            (2, r(1920, 0, 4480, 1440)),
            (3, r(-1920, 0, 0, 1080)),
        ]
    }

    fn lecture(declarees: Vec<(isize, Bord)>, masquage_auto: bool) -> LectureBarres {
        LectureBarres {
            ecrans: ecrans_essai(),
            declarees,
            masquage_auto,
            // `ABM_GETTASKBARPOS` : la barre principale à sa place affichée, en bas de l'écran 1.
            principale: Some((r(0, 1032, 1920, 1080), Bord::Bas)),
            // `Shell_SecondaryTrayWnd`, masquées : elles chevauchent le bas de leur écran.
            secondaires: vec![r(1920, 1438, 4480, 1498), r(-1920, 1078, 0, 1126)],
        }
    }

    #[test]
    fn barres_declarees_puis_secondaires_reperees() {
        // Windows ne déclare que la barre principale : celles des autres écrans sont repérées
        // quand même.
        let l = lecture(vec![(1, Bord::Bas)], true);
        assert_eq!(
            barres_masquees(&l),
            [(1, Bord::Bas), (2, Bord::Bas), (3, Bord::Bas)]
        );
        // Une barre déjà déclarée n'est pas doublée.
        let l = lecture(vec![(3, Bord::Bas)], true);
        assert_eq!(barres_masquees(&l), [(3, Bord::Bas), (2, Bord::Bas)]);
    }

    #[test]
    fn barres_declarees_seules_sans_masquage_automatique() {
        let l = lecture(vec![(2, Bord::Haut)], false);
        assert_eq!(barres_masquees(&l), [(2, Bord::Haut)]);
    }

    #[test]
    fn repli_sur_les_barres_reperees_quand_windows_ne_declare_rien() {
        // Constaté sur Windows 11 : ABM_GETAUTOHIDEBAREX ne déclare aucune barre, masquage coché.
        assert_eq!(
            barres_masquees(&lecture(Vec::new(), true)),
            [(1, Bord::Bas), (2, Bord::Bas), (3, Bord::Bas)]
        );
    }

    #[test]
    fn sans_masquage_automatique_aucune_barre() {
        assert!(barres_masquees(&lecture(Vec::new(), false)).is_empty());
    }

    #[test]
    fn ecran_au_bord_de_chaque_cote_et_barre_perdue() {
        let ecrans = ecrans_essai();
        assert_eq!(
            ecran_au_bord(&r(0, 0, 48, 1080), Bord::Gauche, &ecrans),
            Some(1)
        );
        assert_eq!(
            ecran_au_bord(&r(1872, 0, 1920, 1080), Bord::Droite, &ecrans),
            Some(1)
        );
        assert_eq!(
            ecran_au_bord(&r(0, 0, 1920, 48), Bord::Haut, &ecrans),
            Some(1)
        );
        // Le bord gauche de l'écran 1 est aussi le bord droit de l'écran 3, son voisin : c'est
        // pourquoi le bas est cherché d'abord (`Bord::TOUS`).
        assert_eq!(
            ecran_au_bord(&r(0, 0, 48, 1080), Bord::Droite, &ecrans),
            Some(3)
        );
        assert_eq!(
            ecran_au_bord(&r(100, 0, 148, 1080), Bord::Gauche, &ecrans),
            None
        );
        // Au milieu d'un écran, ou plus étroite que lui : aucun bord.
        assert_eq!(
            ecran_au_bord(&r(500, 500, 600, 548), Bord::Bas, &ecrans),
            None
        );
        assert_eq!(
            ecran_au_bord(&r(0, 1032, 1000, 1080), Bord::Bas, &ecrans),
            None
        );
        let l = LectureBarres {
            secondaires: vec![r(500, 500, 600, 548)],
            ..lecture(Vec::new(), true)
        };
        assert_eq!(barres_masquees(&l), [(1, Bord::Bas)]);
    }

    #[test]
    fn retrait_du_seul_cote_de_la_barre_sur_son_ecran() {
        let barres = [(1, Bord::Bas), (2, Bord::Gauche), (2, Bord::Haut)];
        let bas = Retrait {
            bas: 1,
            ..Default::default()
        };
        let gauche_haut = Retrait {
            gauche: 1,
            haut: 1,
            ..Default::default()
        };
        assert_eq!(retrait(&barres, 1), bas);
        assert_eq!(retrait(&barres, 2), gauche_haut);
        assert_eq!(retrait(&barres, 3), Retrait::default());
    }
}
