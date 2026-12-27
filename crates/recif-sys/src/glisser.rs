//! Le glisser depuis Récif (tâche 13) : les éléments choisis partent vers une autre appli, ou
//! vers Récif même, par `SHDoDragDrop` et l'objet de données du shell ([`donnees_a_glisser`]),
//! construit au départ du glisser, sur le fil de l'interface (exception de R78, limitée aux
//! éléments glissés).
//!
//! `SHDoDragDrop` est modal : sa boucle tient la souris jusqu'au dépôt ou à Échap. Il part d'un
//! message posté à la fenêtre ([`partir`], `BarreDeTitre::faire_hors_des_rappels`), hors de tout
//! rappel de winit : winit y dessine, il rend les événements de l'appli, et la cible de Récif
//! même (`depot`) trouve sa fenêtre libre (R222). Les minuteries et les animations de Slint, que
//! winit ne fait avancer qu'entre deux attentes de sa boucle, avancent par un battement
//! (`Battement`, R223) : une minuterie du fil réarmée à l'échéance de la prochaine minuterie de
//! Slint, que le dessin et le survol d'un dépôt avancent ([`reveiller`]). Sans lui, la limitation
//! des images de Slint, elle-même une minuterie, figerait la fenêtre après sa première image.
//!
//! Son image suit la souris ([`ImageDuGlisser`]) ; si elle ne se pose pas, il part quand même.
//!
//! Récif, source, n'efface jamais rien : un déplacement annoncé par la cible a été fait par elle
//! (R224).

mod image;

use std::cell::{Cell, RefCell};
use std::ffi::{OsString, c_void};
use std::io;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::depot::EffetsDepot;
use recif_core::glisser::{BoutonsPhysiques, bouton_de_depart_tenu};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Ole::{DROPEFFECT, IDropSource};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::SHDoDragDrop;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, KillTimer, SM_CXDRAG, SM_CYDRAG, SM_SWAPBUTTON, SetTimer,
};

pub use self::image::ImageDuGlisser;

use crate::chrome::BarreDeTitre;
use crate::donnees::donnees_a_glisser;
use crate::erreurs::erreur_io;
use crate::incidents::{appeler, signaler};
#[cfg(any(test, feature = "garde-essais"))]
use crate::ouvrir::garde_des_lancements;

/// L'issue d'un glisser : l'effet que la cible a annoncé, ou `None` s'il n'est pas parti, son
/// bouton de départ relâché (R228).
pub type IssueDuGlisser = io::Result<Option<EffetsDepot>>;

/// Ce qui part dans un glisser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Depart {
    pub chemins: Vec<PathBuf>,
    /// Le nom sous lequel chacun arrive chez un autre programme ; aucun, s'ils gardent le leur.
    pub noms: Vec<OsString>,
    /// Parti du bouton secondaire.
    pub droit: bool,
    /// Les effets entre lesquels la cible choisit : Windows ne lui en laisse aucun autre.
    pub permis: EffetsDepot,
    /// Ce qui suit la souris ; sans elle, l'image générique de Windows.
    pub image: Option<ImageDuGlisser>,
}

/// Ce qui fait le glisser depuis la fenêtre `hwnd` : [`glisser`] pour de bon, un faux dans les
/// essais.
pub type Glisseur = fn(isize, &Depart) -> IssueDuGlisser;

/// L'horloge de l'interface que le battement fait avancer pendant un glisser (R223) : celle de
/// Slint pour de bon, une fausse dans les essais.
pub struct Horloge {
    /// Fait passer les minuteries et les animations échues
    /// (`slint::platform::update_timers_and_animations`).
    pub avancer: Box<dyn Fn()>,
    /// Dans combien de temps l'horloge aura de nouveau à faire ; `None` : rien d'attendu
    /// (`slint::platform::duration_until_next_timer_update`).
    pub prochaine: Box<dyn Fn() -> Option<Duration>>,
}

/// Le plus long sommeil du battement. Rien d'attendu, il revient voir à ce rythme : une
/// minuterie de l'interface posée sans dessin ni survol d'un dépôt (par la réponse d'un ouvrier)
/// part avec ce retard au plus.
const VEILLE: Duration = Duration::from_millis(250);

/// Le battement de ce fil : sa minuterie, son échéance et son horloge.
struct Etat {
    minuterie: usize,
    echeance: Instant,
    horloge: Rc<Horloge>,
    /// Le dernier délai armé, et le nombre d'armements (essais).
    #[cfg(test)]
    delai: Duration,
    #[cfg(test)]
    armements: u32,
}

thread_local! {
    /// Vrai pendant un glisser sur ce fil : un second ne part pas.
    static EN_COURS: Cell<bool> = const { Cell::new(false) };
    /// Le battement en cours sur ce fil, pendant un glisser.
    static BATTEMENT: RefCell<Option<Etat>> = const { RefCell::new(None) };
    /// Les réveils demandés (essais).
    #[cfg(test)]
    static REVEILS: Cell<u32> = const { Cell::new(0) };
}

/// Le seuil du glisser, en pixels physiques d'un écran de `dpi` points par pouce
/// (`GetSystemMetricsForDpi`, `SM_CXDRAG` et `SM_CYDRAG`) : le pointeur qui s'éloigne de son
/// appui de plus que lui, bouton tenu, fait partir le glisser. Au DPI de l'écran de la fenêtre,
/// et non à celui du système (`GetSystemMetrics`) : une fenêtre sur un écran d'une autre échelle
/// a le seuil de l'Explorateur sur cet écran (R225).
pub fn seuil_de_glisser(dpi: u32) -> (i32, i32) {
    // SAFETY: simples lectures des réglages du système.
    unsafe {
        (
            GetSystemMetricsForDpi(SM_CXDRAG, dpi),
            GetSystemMetricsForDpi(SM_CYDRAG, dpi),
        )
    }
}

/// Glisse `depart` depuis la fenêtre `hwnd` (`SHDoDragDrop`) : rend l'effet que la
/// cible a annoncé, `AUCUN` si le glisser a été abandonné (Échap, dépôt refusé), `None` si son
/// bouton n'est plus tenu (R228). Modal jusqu'au dépôt : à appeler hors de tout rappel de winit
/// ([`partir`]), sur le fil de la fenêtre, OLE initialisé. Un seul à la fois par fil. Un essai
/// ne le lance jamais (R179) : le garde-fou panique avant `SHDoDragDrop`.
pub fn glisser(hwnd: isize, depart: &Depart) -> IssueDuGlisser {
    let chemins = &depart.chemins;
    let _en_cours = EnCours::prendre()?;
    let donnees = donnees_a_glisser(chemins, &depart.noms)?;
    if let Some(image) = &depart.image
        && let Err(e) = image::poser(&donnees, image)
    {
        signaler(format_args!("Glisser sans son image : {e}"));
    }
    #[cfg(any(test, feature = "garde-essais"))]
    garde_des_lancements(format_args!(
        "le glisser de {} élément(s) (SHDoDragDrop)",
        chemins.len()
    ));
    // Le relâché du bouton a pu se perdre (pris par la boucle d'un autre) : la ligne le croit
    // encore tenu. Bouton relâché, la source du shell déposerait aussitôt au point courant,
    // peut-être dans un dossier voisin : rien ne part.
    if !bouton_tenu(depart.droit) {
        return Ok(None);
    }
    // SAFETY: notre fenêtre, sur son fil ; l'objet de données vit pendant tout l'appel ; sans
    // source, le shell pose la sienne.
    let effet = unsafe {
        SHDoDragDrop(
            Some(HWND(hwnd as *mut c_void)),
            &donnees,
            None::<&IDropSource>,
            // Les valeurs de `EffetsDepot` sont celles de `DROPEFFECT`.
            DROPEFFECT(depart.permis.0),
        )
    }
    .map_err(erreur_io)?;
    Ok(Some(EffetsDepot(effet.0)))
}

/// Vrai si le bouton de départ d'un glisser (le secondaire si `droit`) est tenu en ce moment,
/// d'après l'état des boutons physiques (`GetAsyncKeyState`) et leur inversion
/// (`SM_SWAPBUTTON`) : de simples lectures, rien n'est envoyé.
fn bouton_tenu(droit: bool) -> bool {
    // Le bit fort : le bouton est enfoncé maintenant.
    // SAFETY: simple lecture de l'état de la souris.
    let tenu = |bouton: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(bouton.0)) } < 0;
    let physiques = BoutonsPhysiques {
        gauche: tenu(VK_LBUTTON),
        droit: tenu(VK_RBUTTON),
    };
    // SAFETY: simple lecture d'un réglage du système.
    let inverses = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    bouton_de_depart_tenu(droit, physiques, inverses)
}

/// Fait partir le glisser `depart` depuis la fenêtre de `barre`,
/// hors de tout rappel de winit : un message posté à la fenêtre le porte
/// (R222). `glisseur` le fait ([`glisser`] pour de bon) ; pendant sa boucle, le battement fait
/// avancer `horloge` (les minuteries et les animations de Slint, R223) ; `apres` reçoit son
/// issue, une fois, sur le fil de l'interface, hors de tout rappel, ou une erreur si la fenêtre
/// est partie avant (sans glisser). Comme les autres rappels de la fenêtre, `apres` n'écrit rien
/// dans Slint directement.
pub fn partir(
    barre: &BarreDeTitre,
    depart: Depart,
    glisseur: Glisseur,
    horloge: Horloge,
    apres: Box<dyn FnOnce(IssueDuGlisser)>,
) {
    let hwnd = barre.hwnd();
    barre.faire_hors_des_rappels(Box::new(move |hors_des_rappels| {
        let Some(hwnd) = hwnd.filter(|_| hors_des_rappels) else {
            apres(Err(io::Error::other(
                "la fenêtre est partie avant le départ du glisser",
            )));
            return;
        };
        let battement = Battement::commencer(horloge);
        if let Err(e) = &battement {
            signaler(format_args!(
                "Battement du glisser refusé : l'interface ne bouge pas pendant le glisser ({e})"
            ));
        }
        let issue = glisseur(hwnd, &depart);
        drop(battement);
        apres(issue);
    }));
}

/// Le battement revient plus tôt si l'horloge l'attend avant son échéance : le dessin d'une
/// fenêtre ou le survol d'un dépôt peut avoir posé une minuterie de l'interface (la limitation
/// des images de Slint, le défilement d'un dépôt). Rien hors d'un glisser. Un réveil ne recule
/// jamais l'échéance : des survols serrés n'empêchent pas le battement.
pub fn reveiller() {
    #[cfg(test)]
    REVEILS.with(|reveils| reveils.set(reveils.get() + 1));
    reveiller_a(Instant::now());
}

/// [`reveiller`] à l'instant `maintenant`.
fn reveiller_a(maintenant: Instant) {
    let Some(horloge) = horloge_du_battement() else {
        return;
    };
    let prochaine = lire_la_prochaine(&horloge);
    BATTEMENT.with(|battement| {
        if let Some(etat) = battement.borrow_mut().as_mut()
            && let Some(delai) = plus_tot(etat.echeance, maintenant, prochaine)
        {
            armer(etat, delai, maintenant);
        }
    });
}

/// L'horloge du battement en cours sur ce fil, hors de tout emprunt.
fn horloge_du_battement() -> Option<Rc<Horloge>> {
    BATTEMENT.with(|battement| {
        battement
            .borrow()
            .as_ref()
            .map(|etat| Rc::clone(&etat.horloge))
    })
}

/// La prochaine échéance de `horloge`, une panique arrêtée et signalée (rien d'attendu).
fn lire_la_prochaine(horloge: &Horloge) -> Option<Duration> {
    appeler("L'horloge du glisser", || (horloge.prochaine)()).flatten()
}

/// Le délai jusqu'au prochain battement : celui que l'horloge attend, la veille au plus.
fn delai(prochaine: Option<Duration>) -> Duration {
    prochaine.map_or(VEILLE, |prochaine| prochaine.min(VEILLE))
}

/// Le délai à réarmer quand le battement d'échéance `echeance` est réveillé à `maintenant` :
/// seulement s'il bat ainsi plus tôt. Une échéance passée n'est pas reculée : son `WM_TIMER`
/// est en route.
fn plus_tot(
    echeance: Instant,
    maintenant: Instant,
    prochaine: Option<Duration>,
) -> Option<Duration> {
    let delai = delai(prochaine);
    (maintenant + delai < echeance).then_some(delai)
}

/// Réarme la minuterie du battement `etat` pour battre dans `delai` après `maintenant`. Refusé
/// par Windows, l'ancien réglage reste.
fn armer(etat: &mut Etat, delai: Duration, maintenant: Instant) {
    // SAFETY: minuterie de ce fil, sans fenêtre ; `battre` vit autant que le programme. Le même
    // numéro la remplace.
    let minuterie = unsafe { SetTimer(None, etat.minuterie, millisecondes(delai), Some(battre)) };
    if minuterie == 0 {
        signaler(format_args!(
            "Battement du glisser pas réarmé : {}",
            io::Error::last_os_error()
        ));
        return;
    }
    etat.minuterie = minuterie;
    etat.echeance = maintenant + delai;
    #[cfg(test)]
    {
        etat.delai = delai;
        etat.armements += 1;
    }
}

/// `delai` en millisecondes pour `SetTimer` (Windows porte un délai nul à son minimum).
fn millisecondes(delai: Duration) -> u32 {
    u32::try_from(delai.as_millis()).unwrap_or(u32::MAX)
}

/// Le glisser en cours sur ce fil, jusqu'à la destruction du garde.
struct EnCours {
    _fil: PhantomData<*const ()>,
}

impl EnCours {
    fn prendre() -> io::Result<Self> {
        if EN_COURS.with(|en_cours| en_cours.replace(true)) {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "un glisser est déjà en cours",
            ));
        }
        Ok(Self { _fil: PhantomData })
    }
}

impl Drop for EnCours {
    fn drop(&mut self) {
        EN_COURS.with(|en_cours| en_cours.set(false));
    }
}

/// Le battement de ce fil, jusqu'à la destruction du garde : une minuterie du fil (`SetTimer`
/// sans fenêtre, dont la boucle d'OLE distribue les `WM_TIMER`) qui fait avancer l'horloge, puis
/// se réarme à sa prochaine échéance (la veille au plus). Un seul à la fois par fil.
#[must_use = "le battement s'arrête quand ce garde est détruit"]
struct Battement {
    _fil: PhantomData<*const ()>,
}

impl Battement {
    /// Commence à battre pour `horloge` ; une erreur si un battement bat déjà sur ce fil ou si
    /// Windows refuse la minuterie.
    fn commencer(horloge: Horloge) -> io::Result<Self> {
        if BATTEMENT.with(|battement| battement.borrow().is_some()) {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "un battement bat déjà sur ce fil",
            ));
        }
        let delai = delai(lire_la_prochaine(&horloge));
        let maintenant = Instant::now();
        // SAFETY: nouvelle minuterie du fil, sans fenêtre ; `battre` vit autant que le
        // programme.
        let minuterie = unsafe { SetTimer(None, 0, millisecondes(delai), Some(battre)) };
        if minuterie == 0 {
            return Err(io::Error::last_os_error());
        }
        BATTEMENT.with(|battement| {
            *battement.borrow_mut() = Some(Etat {
                minuterie,
                echeance: maintenant + delai,
                horloge: Rc::new(horloge),
                #[cfg(test)]
                delai,
                #[cfg(test)]
                armements: 1,
            });
        });
        Ok(Self { _fil: PhantomData })
    }
}

impl Drop for Battement {
    fn drop(&mut self) {
        let etat = BATTEMENT.with(|battement| battement.borrow_mut().take());
        if let Some(etat) = etat {
            // SAFETY: notre minuterie du fil ; arrêtée, ses `WM_TIMER` en attente partent avec
            // elle.
            let _ = unsafe { KillTimer(None, etat.minuterie) };
        }
    }
}

/// La procédure de la minuterie du battement : l'horloge avance, appelée sans tenir l'état (un
/// réveil peut y arriver), une panique arrêtée et signalée ; puis la minuterie se réarme à la
/// prochaine échéance de l'horloge. Une minuterie qui n'est plus celle du battement s'arrête.
unsafe extern "system" fn battre(_: HWND, _: u32, id: usize, _: u32) {
    let horloge = horloge_du_battement();
    let Some(horloge) = horloge.filter(|_| minuterie_du_battement() == Some(id)) else {
        // SAFETY: minuterie de ce fil, réglée par `battre` : rien d'autre ne l'attend.
        let _ = unsafe { KillTimer(None, id) };
        return;
    };
    appeler("Un battement du glisser", || (horloge.avancer)());
    let prochaine = lire_la_prochaine(&horloge);
    BATTEMENT.with(|battement| {
        if let Some(etat) = battement.borrow_mut().as_mut()
            && etat.minuterie == id
        {
            armer(etat, delai(prochaine), Instant::now());
        }
    });
}

/// La minuterie du battement en cours sur ce fil.
fn minuterie_du_battement() -> Option<usize> {
    BATTEMENT.with(|battement| battement.borrow().as_ref().map(|etat| etat.minuterie))
}

/// Le battement en cours sur ce fil (essais) : sa minuterie, le dernier délai armé et le nombre
/// d'armements.
#[cfg(test)]
pub(crate) fn etat_du_battement() -> Option<(usize, Duration, u32)> {
    BATTEMENT.with(|battement| {
        battement
            .borrow()
            .as_ref()
            .map(|etat| (etat.minuterie, etat.delai, etat.armements))
    })
}

/// L'échéance du battement en cours sur ce fil (essais).
#[cfg(test)]
fn echeance_du_battement() -> Option<Instant> {
    BATTEMENT.with(|battement| battement.borrow().as_ref().map(|etat| etat.echeance))
}

/// Les réveils demandés sur ce fil depuis son début (essais).
#[cfg(test)]
pub(crate) fn reveils() -> u32 {
    REVEILS.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;

    use super::*;
    use crate::com::ComSta;
    use crate::essais::jamais_au_premier_plan;
    use crate::incidents::message_de_panique;
    use crate::ouvrir::GARDE_FOU_DES_LANCEMENTS;

    fn depart(chemins: Vec<PathBuf>) -> Depart {
        Depart {
            chemins,
            droit: false,
            noms: Vec::new(),
            image: None,
            permis: EffetsDepot::TOUS,
        }
    }

    #[test]
    fn seuil_raisonnable() {
        let (x, y) = seuil_de_glisser(96);
        assert!((1..=64).contains(&x) && (1..=64).contains(&y), "{x} × {y}");
        // Un écran de plus grande échelle a un seuil physique au moins aussi grand.
        let (x2, y2) = seuil_de_glisser(192);
        assert!(x2 >= x && y2 >= y, "{x2} × {y2} à 192 ppp, {x} × {y} à 96");
    }

    #[test]
    fn le_garde_fou_arrete_le_glisser() {
        // Un vrai fichier : l'objet de données du shell se construit, puis le garde-fou panique
        // avant `SHDoDragDrop`, qui prendrait la souris de l'utilisateur.
        let _com = ComSta::initialiser();
        let racine = tempfile::tempdir().unwrap();
        let fichier = racine.path().join("x.txt");
        std::fs::write(&fichier, "x").unwrap();
        let glisse = catch_unwind(AssertUnwindSafe(|| glisser(0, &depart(vec![fichier]))))
            .expect_err("le garde-fou panique");
        let message = message_de_panique(&*glisse);
        assert!(message.starts_with(GARDE_FOU_DES_LANCEMENTS), "{message}");
        assert!(
            !EN_COURS.with(Cell::get),
            "le glisser arrêté ne reste pas en cours"
        );
        jamais_au_premier_plan("le glisser");
    }

    /// Il va jusqu'au garde-fou, posé juste avant `SHDoDragDrop`.
    #[test]
    fn sans_son_image_le_glisser_part_quand_meme() {
        let _ole = crate::com::OleSta::initialiser().unwrap();
        let racine = tempfile::tempdir().unwrap();
        let fichier = racine.path().join("x.txt");
        std::fs::write(&fichier, "x").unwrap();
        let mut depart = depart(vec![fichier]);
        let vide = ImageDuGlisser {
            image: recif_core::image::ImageRgba {
                largeur: 0,
                hauteur: 0,
                pixels: Vec::new(),
            },
            prise: (0, 0),
        };
        let donnees = donnees_a_glisser(&depart.chemins, &[]).unwrap();
        assert!(
            image::poser(&donnees, &vide).is_err(),
            "elle ne se pose pas"
        );
        depart.image = Some(vide);
        let parti = catch_unwind(AssertUnwindSafe(|| glisser(0, &depart)))
            .expect_err("le garde-fou panique");
        let message = message_de_panique(&*parti);
        assert!(message.starts_with(GARDE_FOU_DES_LANCEMENTS), "{message}");
        jamais_au_premier_plan("le glisser sans son image");
    }

    #[test]
    fn le_delai_suit_l_horloge_et_un_reveil_ne_recule_jamais() {
        assert_eq!(delai(None), VEILLE, "rien d'attendu : la veille");
        assert_eq!(
            delai(Some(Duration::from_millis(5))),
            Duration::from_millis(5)
        );
        assert_eq!(
            delai(Some(Duration::from_secs(10))),
            VEILLE,
            "la veille au plus"
        );
        let t = Instant::now();
        let seize = Duration::from_millis(16);
        // En veille, une minuterie posée : plus tôt.
        assert_eq!(plus_tot(t + VEILLE, t, Some(seize)), Some(seize));
        assert_eq!(
            plus_tot(
                t + VEILLE,
                t + Duration::from_millis(1),
                Some(Duration::ZERO)
            ),
            Some(Duration::ZERO)
        );
        // Pas plus tôt : rien (des réveils serrés ne repoussent pas le battement).
        assert_eq!(plus_tot(t + seize, t, Some(seize)), None);
        assert_eq!(
            plus_tot(t + seize, t + Duration::from_millis(1), Some(seize)),
            None
        );
        assert_eq!(plus_tot(t + VEILLE, t, None), None);
        // Échéance passée : son `WM_TIMER` est en route.
        assert_eq!(plus_tot(t, t + seize, Some(Duration::ZERO)), None);
    }

    thread_local! {
        static AVANCEES: Cell<u32> = const { Cell::new(0) };
        static PROCHAINE: Cell<Option<Duration>> = const { Cell::new(None) };
    }

    fn horloge_d_essai() -> Horloge {
        Horloge {
            avancer: Box::new(|| AVANCEES.set(AVANCEES.get() + 1)),
            prochaine: Box::new(|| PROCHAINE.get()),
        }
    }

    #[test]
    fn le_battement_se_regle_sur_l_horloge() {
        // Sans attente réelle : chaque battement est appelé ici comme le ferait son `WM_TIMER`.
        let cinq = Duration::from_millis(5);
        PROCHAINE.set(Some(cinq));
        let battement = Battement::commencer(horloge_d_essai()).unwrap();
        let (minuterie, delai_arme, armements) = etat_du_battement().unwrap();
        assert_eq!(
            (delai_arme, armements),
            (cinq, 1),
            "armé à la prochaine échéance"
        );
        assert!(
            Battement::commencer(horloge_d_essai()).is_err(),
            "un seul battement par fil"
        );

        // Un battement : l'horloge avance, puis le battement se réarme ; rien d'attendu, la
        // veille.
        PROCHAINE.set(None);
        // SAFETY: appel direct de la procédure de la minuterie, comme son `WM_TIMER`.
        unsafe { battre(HWND::default(), 0, minuterie, 0) };
        assert_eq!(AVANCEES.get(), 1);
        assert_eq!(etat_du_battement(), Some((minuterie, VEILLE, 2)));

        // Rien d'attendu de plus tôt : un réveil ne réarme pas.
        reveiller();
        assert_eq!(etat_du_battement(), Some((minuterie, VEILLE, 2)));
        // Une minuterie de l'interface posée : le réveil ramène le battement à elle, une fois
        // (les suivants ne sont pas plus tôt). Les instants sont donnés, pas lus à l'horloge.
        PROCHAINE.set(Some(cinq));
        let reveil = echeance_du_battement().unwrap() - Duration::from_millis(100);
        reveiller_a(reveil);
        assert_eq!(etat_du_battement(), Some((minuterie, cinq, 3)));
        assert_eq!(echeance_du_battement(), Some(reveil + cinq));
        reveiller_a(reveil);
        reveiller_a(reveil + Duration::from_millis(1));
        assert_eq!(etat_du_battement(), Some((minuterie, cinq, 3)));

        // Arrêté : plus inscrit, sa minuterie arrêtée, et un `WM_TIMER` égaré ne fait pas
        // avancer l'horloge.
        drop(battement);
        assert_eq!(etat_du_battement(), None, "plus de battement inscrit");
        // SAFETY: simple appel ; la minuterie est déjà arrêtée.
        assert!(
            unsafe { KillTimer(None, minuterie) }.is_err(),
            "la minuterie du battement est arrêtée"
        );
        // SAFETY: appel direct, comme un `WM_TIMER` égaré.
        unsafe { battre(HWND::default(), 0, minuterie, 0) };
        assert_eq!(AVANCEES.get(), 1);
        // Hors d'un glisser, un réveil ne fait rien.
        reveiller();
        assert_eq!(etat_du_battement(), None);
    }

    #[test]
    fn un_glisser_sans_element_ne_part_pas() {
        let _com = ComSta::initialiser();
        let erreur = glisser(0, &depart(Vec::new())).expect_err("rien à glisser");
        assert_eq!(erreur.kind(), std::io::ErrorKind::InvalidInput);
        let racine = tempfile::tempdir().unwrap();
        let absent: PathBuf = racine.path().join("absent.txt");
        let parti = glisser(0, &depart(vec![absent]));
        assert!(parti.is_err(), "un élément introuvable : {parti:?}");
    }

    #[test]
    fn un_second_glisser_du_fil_est_refuse_avant_tout() {
        // Un glisser déjà en cours sur le fil : le suivant est refusé avant de construire son
        // objet de données (l'élément absent n'est pas même regardé).
        let _com = ComSta::initialiser();
        let racine = tempfile::tempdir().unwrap();
        let absent: PathBuf = racine.path().join("absent.txt");
        EN_COURS.with(|en_cours| en_cours.set(true));
        let occupe = glisser(0, &depart(vec![absent]));
        EN_COURS.with(|en_cours| en_cours.set(false));
        assert_eq!(
            occupe.expect_err("déjà en cours").kind(),
            std::io::ErrorKind::ResourceBusy
        );
    }
}
