//! Le thème de Récif (R2824, R2825) : sombre, clair, ou celui des applis de Windows, le même dans toutes les
//! fenêtres, montrées ou en réserve. Un changement vaut tout de suite et partout : l'interface, sans fondu, le cadre
//! de Windows, ses menus, et ce que Rust peint dans ces couleurs.
//!
//! Le mode de Windows se lit dans son registre, et jamais ne s'y écrit. Il se relit quand une vraie fenêtre le dit
//! changé ([`windows_a_change`]), à chaque naissance et à chaque affichage ([`relire`]). Rien ne bouge tant que le
//! thème montré reste le même : Windows annonce ses couleurs par rafales, et une autre appli change son accent
//! toutes les minutes.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;

use recif_core::reglages::ChoixDuTheme;
use recif_sys::chrome::{BarreDeTitre, Habit};
use recif_ui::{Balise, FenetrePrincipale};
use slint::ComponentHandle;

use crate::exterieur::{self, Exterieur};
use crate::incidents;
use crate::journal;
use crate::liaison::{self, Liaison};
use crate::reglages;

/// Le temps où rien ne se fond après un changement de thème : plus que la plus longue des durées de `Balise`. Un
/// fondu part de l'heure du changement, même si l'élément ne se dessine qu'ensuite.
const SANS_FONDU: Duration = Duration::from_millis(200);

/// Le thème que montre Récif.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applique {
    Sombre,
    Clair,
}

/// Le thème à montrer pour ce choix, selon le mode des applis de Windows.
pub fn applique(choix: ChoixDuTheme, windows_en_clair: bool) -> Applique {
    match choix {
        ChoixDuTheme::Sombre => Applique::Sombre,
        ChoixDuTheme::Clair => Applique::Clair,
        ChoixDuTheme::CommeWindows if windows_en_clair => Applique::Clair,
        ChoixDuTheme::CommeWindows => Applique::Sombre,
    }
}

/// Ce que le fil de l'interface sait du thème, et qui le suit.
#[derive(Default)]
struct Suivi {
    /// Le mode des applis de Windows, à sa dernière lecture.
    windows_en_clair: bool,
    /// `None` avant la première fenêtre.
    montre: Option<Applique>,
    fenetres: Vec<slint::Weak<FenetrePrincipale>>,
    cadres: Vec<Weak<BarreDeTitre>>,
    /// Le nombre de changements : seul le dernier rend les fondus.
    changements: u64,
}

thread_local! {
    static SUIVI: RefCell<Suivi> = RefCell::default();
}

/// `ui`, qui naît, prend le thème du moment avant sa première image, et le suivra.
pub fn poser(ui: &FenetrePrincipale) {
    relire();
    let montre = SUIVI.with_borrow_mut(|suivi| {
        suivi.fenetres.retain(|f| f.upgrade().is_some());
        suivi.fenetres.push(ui.as_weak());
        suivi.montre
    });
    ui.global::<Balise>()
        .set_sombre(montre != Some(Applique::Clair));
}

/// `barre`, le cadre de `ui`, prend son thème, le suivra, et dira quand Windows change le sien.
pub fn cadrer(ui: &FenetrePrincipale, barre: &Rc<BarreDeTitre>) {
    barre.habiller(habit_de(ui));
    // Appelé par la procédure de fenêtre : rien ne s'y écrit dans Slint.
    barre.au_changement_de_mode(Box::new(|| {
        // Lu à son tour : une fenêtre qui naît a pu en lire un plus récent depuis.
        incidents::sur_la_boucle(|| "le changement de thème de Windows", relire);
    }));
    SUIVI.with_borrow_mut(|suivi| {
        suivi.cadres.retain(|cadre| cadre.strong_count() > 0);
        suivi.cadres.push(Rc::downgrade(barre));
    });
}

/// Le cadre d'une fenêtre dans le thème de `ui`.
fn habit_de(ui: &FenetrePrincipale) -> Habit {
    let balise = ui.global::<Balise>();
    let fond = balise.get_boitier().to_argb_u8();
    Habit {
        sombre: balise.get_sombre(),
        fond: u32::from_be_bytes([0, fond.red, fond.green, fond.blue]),
    }
}

/// Le mode des applis de Windows est maintenant celui-ci. Chaque fenêtre le dit : la première suffit.
pub fn windows_a_change(en_clair: bool) {
    SUIVI.with_borrow_mut(|suivi| suivi.windows_en_clair = en_clair);
    accorder();
}

/// Relit le mode de Windows, qu'une fenêtre a pu manquer.
pub fn relire() {
    windows_a_change(exterieur::avec(Exterieur::applis_en_clair));
}

/// Le choix du thème a changé dans les réglages.
pub fn choix_change() {
    accorder();
}

/// Montre partout le thème voulu, s'il n'y est pas déjà.
fn accorder() {
    let choix = reglages::avec(|r| r.theme);
    let change = SUIVI.with_borrow_mut(|suivi| {
        let voulu = applique(choix, suivi.windows_en_clair);
        let avant = suivi.montre.replace(voulu);
        if avant == Some(voulu) {
            return None;
        }
        suivi.changements += 1;
        let fenetres: Vec<_> = suivi.fenetres.iter().filter_map(|f| f.upgrade()).collect();
        let cadres: Vec<_> = suivi.cadres.iter().filter_map(Weak::upgrade).collect();
        Some((voulu, avant.is_some(), fenetres, cadres))
    });
    let Some((voulu, deja_montre, fenetres, cadres)) = change else {
        return;
    };
    let sombre = voulu == Applique::Sombre;
    if deja_montre {
        journal::info(format_args!(
            "Thème {} dans {} fenêtres",
            if sombre { "sombre" } else { "clair" },
            fenetres.len()
        ));
    }
    exterieur::avec(|e| e.teindre_les_menus(sombre));
    for ui in &fenetres {
        let balise = ui.global::<Balise>();
        balise.set_fige(true);
        balise.set_sombre(sombre);
    }
    if let Some(ui) = fenetres.first() {
        let habit = habit_de(ui);
        cadres.iter().for_each(|cadre| cadre.habiller(habit));
        let ce_changement = SUIVI.with_borrow(|suivi| suivi.changements);
        slint::Timer::single_shot(SANS_FONDU, move || rendre_les_fondus(ce_changement));
        // La vie de l'appli travaille peut-être : l'aperçu a besoin d'elle.
        slint::Timer::single_shot(Duration::ZERO, || {
            liaison::a_chaque_fenetre(Liaison::suivre_le_theme);
        });
    }
}

/// Les fondus reviennent, si le thème n'a pas changé encore depuis.
fn rendre_les_fondus(changement: u64) {
    let fenetres = SUIVI.with_borrow(|suivi| {
        let dernier = suivi.changements == changement;
        let fenetres = suivi.fenetres.iter().filter(|_| dernier);
        fenetres.filter_map(|f| f.upgrade()).collect::<Vec<_>>()
    });
    for ui in fenetres {
        ui.global::<Balise>().set_fige(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_choix_puis_windows() {
        use ChoixDuTheme::{Clair, CommeWindows, Sombre};
        for (choix, sous_sombre, sous_clair) in [
            (CommeWindows, Applique::Sombre, Applique::Clair),
            (Sombre, Applique::Sombre, Applique::Sombre),
            (Clair, Applique::Clair, Applique::Clair),
        ] {
            assert_eq!(applique(choix, false), sous_sombre, "{choix:?}");
            assert_eq!(applique(choix, true), sous_clair, "{choix:?}");
        }
    }
}
