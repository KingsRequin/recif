//! L'essai de fluidité, `recif.exe --essai-defilement <dossier>` (conception, partie 13) :
//! ouvre le dossier dans une fenêtre, attend ses vignettes, fait défiler la liste pendant 10 s
//! (8 px toutes les 16 ms, comme l'essai E1), puis écrit au journal les temps d'image, l'écart
//! entre les fins de deux images (ce que l'écran montre), le processeur et la mémoire. Il sort
//! seul. Puis il mesure les changements de vue
//! ([`vue`]).
//!
//! Il tourne hors de l'instance unique (`vie::lancer`) : il ne prend pas la main et ne transmet
//! rien, sinon la demande partirait à l'instance installée. Sur un dossier sans rien à faire
//! défiler, il s'arrête avant d'ouvrir sa fenêtre ([`peut_mesurer`]).

pub mod arrets;
mod compte_a_rebours;
pub mod fin_sure;
pub mod lot;
pub mod outils;
pub mod page;
pub mod rafale;
pub mod recherche;
mod vue;
pub mod win_e;

use std::cell::{Cell, RefCell};
use std::fmt::Display;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use recif_core::disposition::Cote;
use recif_core::mesure::{Peinture, fluidite};
use recif_core::place::Rect;
use recif_sys::chrome::BarreDeTitre;
use recif_sys::{place, systeme};
use recif_ui::{CoteUi, FenetrePrincipale};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::journal::{self, mo};
use crate::liaison;
use crate::liste::vue_de;

/// Au-delà, l'essai sort quoi qu'il arrive (ouverture 60 s au plus, puis 10,5 s de défilement et 14 s de
/// changements de vue).
pub const GARDE_FOU: Duration = Duration::from_secs(100);
/// La cadence du sondage de l'ouverture.
const SONDAGE: Duration = Duration::from_millis(5);
/// Rien ne change depuis ce temps : les lignes et leurs vignettes sont là.
const CALME: Duration = Duration::from_millis(400);
/// Au-delà, l'ouverture est abandonnée.
const DELAI_OUVERTURE: Duration = Duration::from_secs(60);
/// Le temps laissé à la fenêtre entre la fin de l'ouverture et le début du défilement.
const REPIT: Duration = Duration::from_millis(500);
/// La durée du défilement, son pas et sa cadence : ceux de l'essai E1.
const DUREE_DEFILEMENT: Duration = Duration::from_secs(10);
const PAS_PX: f32 = 8.0;
const CADENCE: Duration = Duration::from_millis(16);

/// La place d'un essai lancé sans `--place` qui ne doit pas s'activer : une place donnée, même celle-ci,
/// l'en empêche.
pub const PLACE: Rect = Rect {
    gauche: 100,
    haut: 100,
    droite: 1500,
    bas: 950,
};

/// Le début et la fin de chaque image dessinée.
type Images = Rc<RefCell<Vec<(Instant, Instant)>>>;

/// Vrai si l'essai n'a pas pu mesurer : le processus sort alors avec un code non nul.
static ECHEC: AtomicBool = AtomicBool::new(false);

/// L'essai n'a pas pu mesurer (voir [`echouer`]).
pub fn a_echoue() -> bool {
    ECHEC.load(Ordering::Relaxed)
}

/// Vrai si `dossier` a de quoi défiler. Absent, illisible ou vide, l'essai s'arrête là, avant
/// l'interface : ni fenêtre montrée ni premier plan pris pour rien. La raison va au journal. Un
/// dossier qui se vide ou devient illisible pendant l'ouverture reste vu par le sondage de
/// [`lancer`].
pub fn peut_mesurer(dossier: &Path) -> bool {
    let raison = match std::fs::read_dir(dossier).map(|mut entrees| entrees.next().is_none()) {
        Err(e) => e.to_string(),
        Ok(true) => "dossier vide".to_owned(),
        Ok(false) => return true,
    };
    dire_impossible(format_args!("{} : {raison}", dossier.display()));
    false
}

/// L'essai ne peut pas mesurer : la raison va au journal, le processus sort bientôt avec un code
/// non nul.
pub fn echouer(raison: impl Display) {
    dire_impossible(raison);
    ECHEC.store(true, Ordering::Relaxed);
    finir();
}

/// La ligne du journal d'un essai qui ne peut pas mesurer.
fn dire_impossible(raison: impl Display) {
    journal::erreur(format_args!("ESSAI impossible : {raison}"));
}

/// Arme la sortie de secours au bout de `delai` : à lancer dès le début de l'essai, avant même la fenêtre.
pub fn garde_fou(delai: Duration) {
    Timer::single_shot(delai, move || {
        echouer(format_args!(
            "rien n'a fini au bout de {} s",
            delai.as_secs()
        ));
    });
}

/// Lance l'essai sur la fenêtre `numero`, demandée sur `dossier`. `debut` est pris avant la
/// demande : les temps de l'ouverture couvrent la création du composant, de la fenêtre Windows,
/// la lecture du dossier et le premier affichage de la liste. `moteur` va au journal.
pub fn lancer(
    numero: u64,
    ui: slint::Weak<FenetrePrincipale>,
    barre: Rc<BarreDeTitre>,
    dossier: &Path,
    moteur: &'static str,
    debut: Instant,
) {
    // Le dossier ne sert qu'au journal : du texte.
    let dossier = dossier.display().to_string();
    let sondage = Rc::new(Timer::default());
    // Ce que le sondage retient entre deux tours : le dernier état vu, et depuis quand.
    let vu = Cell::new((0usize, 0usize));
    let derniere_activite = Cell::new(debut);
    let premiere_ligne: Cell<Option<Duration>> = Cell::new(None);
    let suite = sondage.clone();
    sondage.start(TimerMode::Repeated, SONDAGE, move || {
        let Some(ui) = ui.upgrade() else {
            suite.stop();
            echouer("la fenêtre a disparu pendant l'ouverture");
            return;
        };
        let maintenant = Instant::now();
        let liste = vue_de(&ui, Cote::Premier);
        let lignes = liaison::elements_places(numero);
        let attente = liaison::images_en_attente(numero).unwrap_or(0);
        // Une erreur (dossier absent, accès refusé) ou un dossier vide : rien à faire défiler.
        let message = liste.message;
        if lignes == 0 && !message.is_empty() {
            suite.stop();
            echouer(format_args!("{dossier} : {message}"));
            return;
        }
        if lignes > 0 && premiere_ligne.get().is_none() {
            premiere_ligne.set(Some(debut.elapsed()));
        }
        if (lignes, attente) != vu.get() || attente > 0 || lignes == 0 {
            vu.set((lignes, attente));
            derniere_activite.set(maintenant);
        }
        let abandon = debut.elapsed() > DELAI_OUVERTURE;
        if abandon {
            suite.stop();
            echouer(format_args!(
                "{dossier} : ni lignes ni vignettes stables au bout de {} s",
                DELAI_OUVERTURE.as_secs()
            ));
            return;
        }
        if maintenant - derniere_activite.get() >= CALME {
            suite.stop();
            let vignettes = derniere_activite.get() - debut;
            journal::info(format_args!(
                "ESSAI ouverture de {dossier} : {lignes} lignes, première ligne après {}, \
                 dernière vignette visible après {} (rien ne change ensuite), mémoire privée {}",
                premiere_ligne
                    .get()
                    .map_or_else(|| "aucune".to_owned(), texte_ms),
                texte_ms(vignettes),
                mo(systeme::memoire_privee()),
            ));
            // Le défilement attend que la fenêtre se calme un instant.
            let ui = ui.as_weak();
            let barre = barre.clone();
            let mesure = dossier.clone();
            Timer::single_shot(REPIT, move || defiler(numero, ui, barre, mesure, moteur));
        }
    });
    // Le sondage vit jusqu'à la fin du processus, qui sort à la fin de l'essai.
    std::mem::forget(sondage);
}

/// Une durée en millisecondes, à la française.
fn texte_ms(d: Duration) -> String {
    format!("{} ms", journal::decimale(d.as_secs_f64() * 1000.0, 1))
}

/// La fin de la première image commencée à `depuis` ou après.
fn image_apres(images: &[(Instant, Instant)], depuis: Instant) -> Option<Instant> {
    let mut images = images.iter();
    images
        .find(|(debut, _)| *debut >= depuis)
        .map(|(_, fin)| *fin)
}

/// Les `images`, comptées depuis `origine`.
fn depuis(origine: Instant, images: &[(Instant, Instant)]) -> Vec<Peinture> {
    let depuis = |instant: Instant| instant.saturating_duration_since(origine);
    (images.iter())
        .map(|&(debut, fin)| (depuis(debut), depuis(fin)))
        .collect()
}

/// Fait défiler la liste pendant [`DUREE_DEFILEMENT`], mesure, écrit, puis passe aux vues.
fn defiler(
    numero: u64,
    ui: slint::Weak<FenetrePrincipale>,
    barre: Rc<BarreDeTitre>,
    dossier: String,
    moteur: &str,
) {
    let Some(fenetre) = ui.upgrade() else {
        echouer("la fenêtre a disparu avant le défilement");
        return;
    };
    let origine = Instant::now();
    let peintures = Images::default();
    barre.chronometrer_les_peintures(Box::new({
        let peintures = peintures.clone();
        move |debut, fin| peintures.borrow_mut().push((debut, fin))
    }));
    let cpu0 = systeme::temps_processeur();
    let moteur = moteur.to_owned();
    let minuteur = Rc::new(Timer::default());
    let arret = minuteur.clone();
    let mut haut = 0.0_f32;
    minuteur.start(TimerMode::Repeated, CADENCE, move || {
        let Some(fenetre) = ui.upgrade() else {
            arret.stop();
            echouer("la fenêtre a disparu pendant le défilement");
            return;
        };
        if origine.elapsed() < DUREE_DEFILEMENT {
            haut += PAS_PX;
            fenetre.invoke_placer_liste(CoteUi::Premier, haut);
            return;
        }
        arret.stop();
        barre.ne_plus_chronometrer();
        let duree = origine.elapsed();
        let cpu = systeme::temps_processeur()
            .zip(cpu0)
            .map(|(apres, avant)| apres.saturating_sub(avant));
        let mesures = depuis(origine, &peintures.borrow());
        let taille = fenetre.window().size();
        let ecran = barre
            .hwnd()
            .and_then(place::ecran_de)
            .map_or_else(|| "écran inconnu".to_owned(), |e| e.nom);
        journal::info(format_args!(
            "ESSAI défilement {moteur} de {dossier} sur {ecran} ({}x{} px, échelle {}) : {} ; \
             processeur {} ({} d'un cœur), mémoire privée {}, {} px parcourus",
            taille.width,
            taille.height,
            fenetre.window().scale_factor(),
            fluidite(&mesures).map_or_else(|| "aucune image".to_owned(), |f| f.to_string()),
            cpu.map_or_else(|| "illisible".to_owned(), texte_ms),
            cpu.map_or_else(
                || "?".to_owned(),
                |c| format!("{:.0} %", c.as_secs_f64() / duree.as_secs_f64() * 100.0)
            ),
            mo(systeme::memoire_privee()),
            haut,
        ));
        vue::mesurer(numero, barre.clone());
    });
    std::mem::forget(minuteur);
    drop(fenetre);
}

/// Sort après un instant, le temps que le journal parte.
fn finir() {
    Timer::single_shot(Duration::from_millis(300), || {
        let _ = slint::quit_event_loop();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seul_un_dossier_qui_a_de_quoi_defiler_se_mesure() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = |nom: &str| dossier.path().join(nom);
        assert!(!peut_mesurer(&chemin("")), "vide");
        assert!(!peut_mesurer(&chemin("n'existe pas")), "absent");
        std::fs::write(dossier.path().join("a.txt"), "a").unwrap();
        assert!(peut_mesurer(&chemin("")));
        assert!(!peut_mesurer(&chemin("a.txt")), "un fichier");
    }

    #[test]
    fn l_image_des_resultats_commence_apres_eux() {
        let zero = Instant::now();
        let ms = |n| zero + Duration::from_millis(n);
        let images = [(ms(0), ms(4)), (ms(10), ms(14)), (ms(20), ms(29))];
        assert_eq!(image_apres(&images, ms(3)), Some(ms(14)));
        assert_eq!(image_apres(&images, ms(20)), Some(ms(29)));
        assert_eq!(image_apres(&images, ms(21)), None);
    }
}
