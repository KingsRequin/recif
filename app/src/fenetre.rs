//! La fenêtre principale : le moteur de rendu, la barre de titre maison et sa liaison avec
//! Slint.

pub mod appuis;
pub mod molette;

use std::cell::RefCell;
use std::rc::Rc;

use recif_core::chrome::{RectLogique, ZonesTitre};
use recif_sys::chrome::{BarreDeTitre, CLASSE_FENETRE};
use recif_ui::{Balise, FenetrePrincipale, Rect};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::dpi::PhysicalSize;
use slint::winit_030::winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use slint::winit_030::winit::window::Icon;
use slint::{ComponentHandle, Model};

use crate::exterieur::{self, Exterieur};
use crate::{incidents, journal, liaison, polices, raccourcis, theme};

/// Le moteur de rendu de Slint (essai E1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Moteur {
    /// Le moteur logiciel, par défaut : 41 Mo, rien au repos.
    Logiciel,
    /// FemtoVG (OpenGL), pour comparer, dans un exe compilé avec l'option `femtovg` seulement (R3029) : plus de marge au
    /// défilement, mais 250 Mo de pilote.
    FemtoVg,
}

impl Moteur {
    /// Son nom pour `BackendSelector::renderer_name`.
    fn nom(self) -> &'static str {
        match self {
            Moteur::Logiciel => "software",
            Moteur::FemtoVg => "femtovg",
        }
    }

    /// Son nom pour le journal.
    fn description(self) -> &'static str {
        match self {
            Moteur::Logiciel => "winit, moteur logiciel",
            Moteur::FemtoVg => "winit, FemtoVG",
        }
    }
}

/// Le moteur demandé par la valeur de `RECIF_RENDU` (sans casse) : absente ou `software`, le
/// logiciel ; `femtovg`, FemtoVG, si cet exe l'a. Toute autre valeur donne le logiciel et un avertissement.
fn moteur_demande(valeur: Option<&str>) -> (Moteur, Option<String>) {
    match valeur.map(str::to_ascii_lowercase).as_deref() {
        None | Some("software") => (Moteur::Logiciel, None),
        Some("femtovg") if cfg!(feature = "femtovg") => (Moteur::FemtoVg, None),
        Some("femtovg") => (
            Moteur::Logiciel,
            Some(
                "RECIF_RENDU=femtovg : cet exe est compilé sans lui (--features femtovg) : moteur logiciel"
                    .into(),
            ),
        ),
        Some(_) => (
            Moteur::Logiciel,
            Some(format!(
                "RECIF_RENDU={:?} inconnu (software ou femtovg) : moteur logiciel",
                valeur.unwrap_or_default()
            )),
        ),
    }
}

/// Installe la plateforme winit de Slint, le moteur demandé par `RECIF_RENDU`, et les attributs
/// de fenêtre dont la barre de titre maison a besoin. Une fois, avant toute fenêtre. Rend le
/// nom du moteur, pour le journal. Sans `activer` (la fenêtre d'essai, R325), winit montre ses
/// fenêtres la première fois par `SW_SHOWNOACTIVATE` : elles ne prennent ni le premier plan ni
/// le clavier.
pub fn choisir_moteur(activer: bool) -> Result<&'static str, slint::PlatformError> {
    let (moteur, avertissement) = moteur_demande(std::env::var("RECIF_RENDU").ok().as_deref());
    if let Some(texte) = avertissement {
        journal::avertissement(texte);
    }
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(moteur.nom().into())
        .with_winit_window_attributes_hook(move |attributs| {
            let (petite, grande) = recif_sys::systeme::tailles_des_icones();
            attributs
                .with_active(activer)
                // Le crochet CBT de la barre de titre reconnaît la fenêtre à sa classe.
                .with_class_name(CLASSE_FENETRE)
                // Opaque : une fenêtre enfant (vidéo, aperçu) laisserait voir le bureau (E2).
                .with_transparent(false)
                // Les fichiers déposés passent par notre propre cible OLE (`depot`, inscrite par la
                // barre de titre) : celle de winit lui prendrait la fenêtre.
                .with_drag_and_drop(false)
                // L'icône de l'exe (`recif.rc`), pour la barre des tâches et Alt+Tab.
                .with_window_icon(icone(petite))
                .with_taskbar_icon(icone(grande))
        })
        .select()?;
    Ok(moteur.description())
}

/// L'icône de l'exe (ressource 1), à la taille `cote` ; aucune si elle manque.
fn icone(cote: u32) -> Option<Icon> {
    Icon::from_resource(1, Some(PhysicalSize::new(cote, cote))).ok()
}

/// Crée la fenêtre principale de numéro `numero` (pris par [`liaison::reserver`]), et rend sa
/// barre de titre maison. Celle-ci est préparée d'abord : winit crée la fenêtre Windows au
/// premier affichage, et le crochet la sous-classe à sa naissance. La fenêtre est donc à
/// montrer aussitôt, avant d'en préparer une autre (voir `vie.rs`).
pub fn creer(numero: u64) -> Result<(FenetrePrincipale, Rc<BarreDeTitre>), slint::PlatformError> {
    // La procédure de fenêtre ne doit jamais écrire dans Slint : l'état du bouton Agrandir passe
    // par la boucle d'événements. Le composant n'existe pas encore : la case se remplit après.
    let ui_faible: Rc<RefCell<slint::Weak<FenetrePrincipale>>> = Rc::default();
    let barre = BarreDeTitre::preparer(
        ZonesTitre::default(),
        Box::new({
            let ui_faible = ui_faible.clone();
            move |survol, appui| {
                let _ = ui_faible.borrow().upgrade_in_event_loop(move |ui| {
                    ui.set_agrandir_survol(survol);
                    ui.set_agrandir_appui(appui);
                });
            }
        }),
    );
    let ui = composer(numero).inspect_err(|_| barre.abandonner())?;
    *ui_faible.borrow_mut() = ui.as_weak();
    theme::cadrer(&ui, &barre);
    // Appelé par la procédure de fenêtre : rien ne s'y écrit dans Slint.
    barre.au_changement_de_clavier(Box::new(|| {
        incidents::sur_la_boucle(|| "l'autre clavier", raccourcis::clavier_change);
    }));

    // Les boutons Précédent et Suivant de la souris, pris par la procédure de fenêtre dans toute
    // la fenêtre : sa navigation, et elle seule, les reçoit au tour suivant de la boucle.
    barre.suivre_navigation(Box::new(move |sens, point| {
        incidents::sur_la_boucle(
            || format!("le geste de navigation de la souris dans la fenêtre {numero}"),
            move || liaison::geste(numero, sens, point),
        );
    }));

    // La fenêtre reprend le clavier : s'il n'est à personne, il revient où il faut (R164). Elle
    // le perd : elle est inactive (le menu d'un dépôt se garde, R220).
    barre.au_retour_du_clavier(Box::new({
        let faible = ui.as_weak();
        move || clavier_revenu(faible.clone(), numero)
    }));
    barre.au_depart_du_clavier(Box::new(move || clavier_parti(numero)));

    // Réduite ou cachée, la fenêtre ne montre plus son aperçu : il ne lit rien (R296).
    barre.a_la_visibilite(Box::new(move |visible| {
        incidents::sur_la_boucle(
            || format!("la visibilité de la fenêtre {numero}"),
            move || liaison::visibilite(numero, visible),
        );
    }));

    ui.on_zones_titre({
        let barre = barre.clone();
        move |hauteur, agrandir, actives| {
            barre.poser_zones(ZonesTitre {
                hauteur,
                agrandir: rect_logique(agrandir),
                actives: actives.iter().map(rect_logique).collect(),
            });
        }
    });
    // Slint n'annonce ses zones qu'à leurs changements : la première fois, maintenant que le
    // rappel est branché.
    ui.invoke_annoncer_zones();
    molette::suivre(ui.window());
    Ok((ui, barre))
}

#[cfg(test)]
thread_local! {
    /// Les fenêtres des essais, sans Windows, passent pour créées malgré le crochet en échec.
    pub static CREEES_SANS_BARRE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Vrai si winit a créé la fenêtre Windows de `ui`, que sa barre de titre l'ait prise ou non.
pub fn est_creee(ui: &FenetrePrincipale) -> bool {
    #[cfg(test)]
    if CREEES_SANS_BARRE.get() {
        return true;
    }
    ui.window().has_winit_window()
}

/// Le composant de la fenêtre principale `numero` et ses rappels, sans barre de titre maison :
/// [`creer`] l'appelle pour une vraie fenêtre, le rendu hors écran pour la sienne. Les rappels
/// de sa navigation se branchent ensuite (`liaison::brancher`) ; `numero` est réservé à ceux de
/// la fenêtre qui en auront besoin.
pub fn composer(_numero: u64) -> Result<FenetrePrincipale, slint::PlatformError> {
    let ui = FenetrePrincipale::new()?;
    polices::completer_le_repli();
    ui.global::<Balise>()
        .set_anime(exterieur::avec(Exterieur::animations_voulues));
    theme::poser(&ui);
    ui.on_reduire(sur_fenetre(&ui, |w| w.set_minimized(true)));
    ui.on_basculer_agrandissement(sur_fenetre(&ui, |w| w.set_maximized(!w.is_maximized())));
    // Le même chemin qu'Alt+F4.
    ui.on_fermer(sur_fenetre(&ui, |w| {
        w.dispatch_event(slint::platform::WindowEvent::CloseRequested)
    }));
    // Le seuil du glisser, en pixels logiques : recalculé à chaque changement d'échelle (la
    // fenêtre passée sur un écran d'un autre DPI), Slint le disant.
    poser_le_seuil_de_glisser(&ui);
    ui.on_echelle_changee({
        let faible = ui.as_weak();
        move || {
            if let Some(ui) = faible.upgrade() {
                poser_le_seuil_de_glisser(&ui);
            }
        }
    });
    Ok(ui)
}

/// Pose le seuil du glisser de `ui` à son échelle : le réglage de Windows au DPI de son écran,
/// ou celui du fictif (R225). Une ligne au journal à chaque fois : à la composition, puis à
/// chaque changement d'échelle.
fn poser_le_seuil_de_glisser(ui: &FenetrePrincipale) {
    let echelle = ui.window().scale_factor();
    let seuil = exterieur::avec(|e| e.seuil_de_glisser(echelle));
    journal::info(format_args!(
        "Seuil du glisser : {} px logiques à l'échelle {}",
        journal::decimale(f64::from(seuil), 2),
        journal::decimale(f64::from(echelle), 2)
    ));
    ui.set_seuil_glisser(seuil);
}

/// La fenêtre `numero` reprend le clavier (`WM_SETFOCUS` de la vraie fenêtre, geste `active` du
/// rendu) : au tour suivant de la boucle, Slint l'a rendue active, et un clavier qui n'est à
/// personne revient au champ de renommage ouvert, ou aux raccourcis (`reprendre-le-clavier`),
/// et la fenêtre est de nouveau active pour sa liaison. Rien n'est emprunté ni attendu : la
/// procédure de fenêtre peut l'appeler.
pub fn clavier_revenu(ui: slint::Weak<FenetrePrincipale>, numero: u64) {
    incidents::sur_la_boucle(
        || format!("le retour du clavier dans la fenêtre {numero}"),
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.invoke_reprendre_le_clavier();
            }
            liaison::activite(numero, true);
        },
    );
}

/// La fenêtre `numero` perd le clavier (`WM_KILLFOCUS` de la vraie fenêtre, geste
/// `active = false` du rendu) : elle est inactive pour sa liaison, au tour suivant de la boucle.
pub fn clavier_parti(numero: u64) {
    incidents::sur_la_boucle(
        || format!("le départ du clavier de la fenêtre {numero}"),
        move || liaison::activite(numero, false),
    );
}

/// Un rappel de bouton qui agit sur la fenêtre de `ui`, sans la garder en vie.
fn sur_fenetre(
    ui: &FenetrePrincipale,
    action: impl Fn(&slint::Window) + 'static,
) -> impl Fn() + 'static {
    let faible = ui.as_weak();
    move || {
        if let Some(ui) = faible.upgrade() {
            action(ui.window());
        }
    }
}

pub(crate) fn rect_logique(r: Rect) -> RectLogique {
    RectLogique {
        x: r.x,
        y: r.y,
        largeur: r.largeur,
        hauteur: r.hauteur,
    }
}

pub(crate) fn rect_ui(r: RectLogique) -> Rect {
    Rect {
        x: r.x,
        y: r.y,
        largeur: r.largeur,
        hauteur: r.hauteur,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moteur_logiciel_par_defaut() {
        assert_eq!(moteur_demande(None), (Moteur::Logiciel, None));
        assert_eq!(moteur_demande(Some("software")), (Moteur::Logiciel, None));
    }

    #[test]
    fn femtovg_pour_comparer_sur_option_de_compilation() {
        for valeur in ["femtovg", "FemtoVG"] {
            let (moteur, avertissement) = moteur_demande(Some(valeur));
            if cfg!(feature = "femtovg") {
                assert_eq!((moteur, avertissement), (Moteur::FemtoVg, None));
            } else {
                assert_eq!(moteur, Moteur::Logiciel);
                assert!(avertissement.is_some_and(|a| a.contains("--features femtovg")));
            }
        }
    }

    #[test]
    fn moteur_inconnu_logiciel_et_avertissement() {
        let (moteur, avertissement) = moteur_demande(Some("skia"));
        assert_eq!(moteur, Moteur::Logiciel);
        assert!(avertissement.is_some_and(|a| a.contains("skia")));
        assert!(moteur_demande(Some("")).1.is_some());
    }
}
