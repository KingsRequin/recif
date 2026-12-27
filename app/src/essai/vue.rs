//! La suite de l'essai de défilement : ce que durent un changement de vue, un cran de la taille des
//! miniatures, un rectangle de sélection et un tri, du geste à la fin de la première image qui le montre.
//! Au milieu du dossier, puis à sa fin pour le rectangle et le tri.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::tri::Colonne;
use recif_core::vues::{GenreVue, Vue, apres_des_crans};
use recif_sys::chrome::BarreDeTitre;
use slint::{Timer, TimerMode};

use super::{finir, texte_ms};
use crate::journal;
use crate::liaison::{self, Reglage};

/// Le temps laissé à chaque réglage : ses images arrivent, et rien ne bouge plus au suivant.
const ENTRE_DEUX: Duration = Duration::from_millis(1500);

/// Un réglage mesuré, et ce qu'il est.
struct Etape {
    nom: &'static str,
    reglage: Reglage,
}

/// Ce qui se mesure depuis cette vue, qui se retrouve à la fin, au tri près.
fn etapes(vue: Vue) -> Vec<Etape> {
    let autre = match vue.genre {
        GenreVue::Details => GenreVue::Compacte,
        GenreVue::Miniatures | GenreVue::Compacte | GenreVue::Fiches | GenreVue::Jeux => {
            GenreVue::Details
        }
    };
    let etape = |nom, reglage| Etape { nom, reglage };
    let mut etapes = vec![
        etape("vers une autre vue", Reglage::Vue(autre)),
        etape("retour à celle-ci", Reglage::Vue(vue.genre)),
    ];
    if vue.genre == GenreVue::Miniatures {
        // Vers l'intérieur des bornes : au bout, un cran ne ferait rien.
        let plus = apres_des_crans(vue.mini, 1);
        let mini = if plus - vue.mini == 12 {
            plus
        } else {
            apres_des_crans(vue.mini, -1)
        };
        etapes.push(etape("un cran", Reglage::Taille(mini)));
        etapes.push(etape("un cran en retour", Reglage::Taille(vue.mini)));
    }
    // Du premier élément à la dernière page, où la liste saute d'abord. Loin des bords, où il ferait
    // défiler ; le second pas touche une rangée de plus au moins.
    etapes.push(etape("un rectangle", Reglage::Rectangle(0.4)));
    etapes.push(etape("un pas du rectangle", Reglage::Rectangle(0.7)));
    etapes.push(etape("sa fin", Reglage::FinDuRectangle));
    etapes.push(etape("un tri", Reglage::Tri(Colonne::Taille)));
    etapes
}

/// Mesure chaque réglage sur la fenêtre `numero`, écrit la ligne `ESSAI vue`, puis sort.
pub fn mesurer(numero: u64, barre: Rc<BarreDeTitre>) {
    let Some(vue) = liaison::vue_montree(numero) else {
        super::echouer("la fenêtre a disparu avant la mesure des vues");
        return;
    };
    // Le début du geste en cours, et la fin de la première image dessinée depuis.
    let geste: Rc<Cell<Option<Instant>>> = Rc::default();
    let image: Rc<Cell<Option<Duration>>> = Rc::default();
    barre.chronometrer_les_peintures(Box::new({
        let (geste, image) = (geste.clone(), image.clone());
        move |debut, fin| {
            if let Some(depuis) = geste.get().filter(|&depuis| debut >= depuis)
                && image.get().is_none()
            {
                image.set(Some(fin - depuis));
            }
        }
    }));
    let mut a_faire = etapes(vue).into_iter();
    let mut dites: Vec<String> = Vec::new();
    let mut en_cours: Option<(&'static str, Duration)> = None;
    let minuteur = Rc::new(Timer::default());
    let arret = minuteur.clone();
    minuteur.start(TimerMode::Repeated, ENTRE_DEUX, move || {
        if let Some((nom, action)) = en_cours.take() {
            let total = image
                .take()
                .map_or_else(|| "sans image".to_owned(), texte_ms);
            dites.push(format!(
                "{nom} {total} (dont {} de calcul)",
                texte_ms(action)
            ));
        }
        let Some(etape) = a_faire.next() else {
            arret.stop();
            barre.ne_plus_chronometrer();
            journal::info(format_args!(
                "ESSAI vue {:?} ({} px) : {}",
                vue.genre,
                vue.mini,
                dites.join(", ")
            ));
            finir();
            return;
        };
        let debut = Instant::now();
        geste.set(Some(debut));
        liaison::regler_l_affichage(numero, etape.reglage);
        en_cours = Some((etape.nom, debut.elapsed()));
    });
    std::mem::forget(minuteur);
}
