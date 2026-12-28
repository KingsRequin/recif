//! L'essai d'une page, `recif.exe --essai-page <projets|jeux> [--place x,y,largeur,hauteur]` : l'ouvre à froid,
//! la rouvre plusieurs fois, la fait défiler, puis la laisse 60 s au repos. Il se conduit seul, sans souris,
//! clavier ni focus, et n'écrit au journal que des nombres ([`rapport`]).
//!
//! Il montre les vraies fiches de l'utilisateur, et des fiches fabriquées pour arriver à [`FICHES`]
//! ([`fabrique`]) : sur la page Projets dès le début, sur la page Jeux une fois les vrais jeux mesurés à froid.
//! Il n'ouvre que la page et un dossier vide à lui : aucun jeu ne se lance, et ni les pages, ni le relevé des
//! jeux, ni les magasins ne s'écrivent.

pub mod fabrique;
mod rapport;

use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::pages::{Element, IdPage};
use recif_sys::chrome::BarreDeTitre;
use recif_sys::systeme;
use recif_ui::{CoteUi, FenetrePrincipale};
use slint::{Timer, TimerMode};

use super::{CADENCE, CALME, Images, PAS_PX, depuis, echouer, finir, image_apres};
use crate::apercu::horloge;
use crate::journal;
use crate::liaison::{self, Geste, PageVue};
use crate::pages;
use rapport::Ouverture;

/// Combien de fiches la page montre, complétée.
pub const FICHES: usize = 50;
/// Combien de fois la page retenue se rouvre.
const REOUVERTURES: usize = 5;
/// Le pas du sondage.
const PAS: Duration = Duration::from_millis(1);
const DEFILEMENT: Duration = Duration::from_secs(8);
/// Laissé à la fenêtre avant de mesurer son repos.
const AVANT_LE_REPOS: Duration = Duration::from_secs(2);
const REPOS: Duration = Duration::from_secs(60);
/// Au-delà, l'essai sort quoi qu'il arrive : le repos, et deux minutes, dont 30 s qu'un disque lent peut prendre.
pub const GARDE_FOU: Duration = Duration::from_secs(180);

const PAGES_ILLISIBLES: &str = "les pages ne se laissent pas lire";

/// Ce que l'essai mesure, et où il l'écrit.
pub struct Demande {
    pub page: IdPage,
    /// De quoi compléter la page.
    pub fabriques: Vec<Element>,
    pub dire: Box<dyn Fn(String)>,
}

struct Essai {
    numero: u64,
    ui: slint::Weak<FenetrePrincipale>,
    demande: Demande,
    images: Images,
}

/// Ce que l'attente du calme a vu.
struct Calme {
    vue: PageVue,
    /// Le dernier tour où la page attendait encore quelque chose.
    attendait: Option<Instant>,
    pris: Duration,
}

/// Une attente en cours : la page ne change plus depuis `depuis`, à l'horloge de l'appli.
struct Attente {
    depuis: Duration,
    tour: Instant,
    attendait: Option<Instant>,
    pris: Duration,
}

type Suite<T> = Box<dyn FnOnce(Rc<Essai>, T)>;

/// Mène l'essai sur la fenêtre `numero`, qui montre un dossier vide.
pub fn lancer(
    numero: u64,
    ui: slint::Weak<FenetrePrincipale>,
    barre: &BarreDeTitre,
    demande: Demande,
) {
    let images = Images::default();
    barre.chronometrer_les_peintures(Box::new({
        let images = images.clone();
        move |debut, fin| images.borrow_mut().push((debut, fin))
    }));
    let essai = Rc::new(Essai {
        numero,
        ui,
        demande,
        images,
    });
    let suite = Box::new(|e: Rc<Essai>, _: Calme| e.ouvrir_a_froid());
    essai.attendre(Instant::now(), suite);
}

impl Essai {
    fn dire(&self, mesure: &str) {
        let page = if self.demande.page == IdPage::jeux() {
            "Jeux"
        } else {
            "Projets"
        };
        (self.demande.dire)(format!("ESSAI page {page}, {mesure}"));
    }

    /// Attend que plus rien ne change depuis [`CALME`]. `debut` : le geste d'où compter le temps pris au fil.
    fn attendre(self: Rc<Self>, debut: Instant, suite: Suite<Calme>) {
        let attente = Attente {
            depuis: horloge::maintenant(),
            tour: debut,
            attendait: None,
            pris: Duration::ZERO,
        };
        self.regarder(attente, suite);
    }

    fn regarder(self: Rc<Self>, mut attente: Attente, suite: Suite<Calme>) {
        let tour = Instant::now();
        attente.pris = attente.pris.max(tour - attente.tour);
        attente.tour = tour;
        let Some(vue) = liaison::page_vue(self.numero) else {
            echouer("la fenêtre a disparu pendant l'essai de la page");
            return;
        };
        if vue.attend {
            attente.attendait = Some(tour);
        }
        if vue.attend || !liaison::au_repos(self.numero) {
            attente.depuis = horloge::maintenant();
        }
        if horloge::maintenant().saturating_sub(attente.depuis) >= CALME {
            let Attente {
                attendait, pris, ..
            } = attente;
            suite(
                self,
                Calme {
                    vue,
                    attendait,
                    pris,
                },
            );
            return;
        }
        Timer::single_shot(PAS, move || self.regarder(attente, suite));
    }

    /// Ouvre la page dans l'onglet, et mesure jusqu'à ce que rien n'y manque.
    fn ouvrir(self: Rc<Self>, suite: Suite<Ouverture>) {
        self.images.borrow_mut().clear();
        let debut = Instant::now();
        liaison::ouvrir_une_page(self.numero, self.demande.page.clone());
        let appel = debut.elapsed();
        let d_emblee = liaison::elements_places(self.numero);
        let mesurer = move |e: Rc<Self>, calme: Calme| {
            let images = e.images.take();
            let attendait = calme.attendait.unwrap_or(debut);
            let duree = |fin: Instant| fin - debut;
            let ouverture = Ouverture {
                fiches: calme.vue.fiches,
                muettes: calme.vue.muettes,
                d_emblee,
                appel,
                premiere: image_apres(&images, debut).map(duree),
                complete: image_complete(&images, attendait).map(duree),
                pris: calme.pris,
            };
            suite(e, ouverture);
        };
        self.attendre(debut, Box::new(mesurer));
    }

    fn ouvrir_a_froid(self: Rc<Self>) {
        // Les vrais jeux se comptent d'abord ; des projets, l'utilisateur n'en a peut-être rangé aucun.
        let est_jeux = self.demande.page == IdPage::jeux();
        let rangees = match pages::avec(|pages| {
            pages
                .page(&self.demande.page)
                .map(|page| page.elements.len())
        }) {
            Ok(Some(nombre)) => nombre,
            Ok(None) => return echouer("la page à mesurer a été supprimée"),
            Err(_) => return echouer(PAGES_ILLISIBLES),
        };
        let ajoutees = if est_jeux {
            Some(0)
        } else {
            self.completer(rangees)
        };
        let Some(fabriquees) = ajoutees else {
            return;
        };
        self.ouvrir(Box::new(move |e, ouverture| {
            if ouverture.fiches == 0 {
                return echouer("aucun jeu trouvé sur ce PC");
            }
            e.dire(&rapport::a_froid(&ouverture, fabriquees));
            let ajoutees = if est_jeux {
                e.completer(ouverture.fiches)
            } else {
                Some(fabriquees)
            };
            let Some(fabriquees) = ajoutees else {
                return;
            };
            // Les images des fiches fabriquées se lisent avant que la page ne soit dite retenue.
            let suite = Box::new(move |e: Rc<Self>, _: Calme| e.rouvrir(fabriquees, Vec::new()));
            e.attendre(Instant::now(), suite);
        }));
    }

    /// Ajoute des fiches fabriquées à la page, qui en a `nombre`, jusqu'à [`FICHES`] ; rend combien. `None` : les
    /// pages ne se sont pas laissé lire, et l'essai s'arrête.
    fn completer(&self, nombre: usize) -> Option<usize> {
        let elements = self.demande.fabriques.iter();
        let elements: Vec<_> = (elements.take(FICHES.saturating_sub(nombre)))
            .cloned()
            .collect();
        let ajoutees = elements.len();
        // Un essai n'a pas d'écrivain : l'ajout ne vit que le temps du processus.
        if pages::changer(|pages| pages.ajouter(&self.demande.page, elements)).is_err() {
            echouer(PAGES_ILLISIBLES);
            return None;
        }
        Some(ajoutees)
    }

    /// Quitte la page et y revient, [`REOUVERTURES`] fois.
    fn rouvrir(self: Rc<Self>, fabriquees: usize, mut faites: Vec<Ouverture>) {
        if faites.len() == REOUVERTURES {
            self.dire(&rapport::retenue(&faites, fabriquees));
            return self.defiler();
        }
        liaison::faire_le_geste(self.numero, Geste::Revenir);
        let retour = Box::new(move |e: Rc<Self>, _: Calme| {
            e.ouvrir(Box::new(move |e, ouverture| {
                faites.push(ouverture);
                e.rouvrir(fabriquees, faites);
            }));
        });
        self.attendre(Instant::now(), retour);
    }

    fn defiler(self: Rc<Self>) {
        let course = liaison::course_de_la_liste(self.numero);
        self.images.borrow_mut().clear();
        let (origine, debut) = (Instant::now(), horloge::maintenant());
        let mut parcouru = 0.0;
        let minuteur = Rc::new(Timer::default());
        let arret = minuteur.clone();
        minuteur.start(TimerMode::Repeated, CADENCE, move || {
            if course <= 0.0 || horloge::maintenant().saturating_sub(debut) >= DEFILEMENT {
                arret.stop();
                self.clone().finir_de_defiler(course, origine);
                return;
            }
            let Some(ui) = self.ui.upgrade() else {
                arret.stop();
                return echouer("la fenêtre a disparu pendant le défilement");
            };
            parcouru += PAS_PX;
            ui.invoke_placer_liste(CoteUi::Premier, aller_retour(parcouru, course));
        });
    }

    fn finir_de_defiler(self: Rc<Self>, course: f32, origine: Instant) {
        let peintures = depuis(origine, &self.images.borrow());
        let memoire = systeme::memoire_privee();
        self.dire(&rapport::defilement(&peintures, course, memoire));
        let suite = Box::new(|e: Rc<Self>, _: Calme| {
            Timer::single_shot(AVANT_LE_REPOS, move || e.se_reposer());
        });
        self.attendre(Instant::now(), suite);
    }

    /// Plus rien de l'essai ne court jusqu'à la fin du repos.
    fn se_reposer(self: Rc<Self>) {
        self.images.borrow_mut().clear();
        let avant = systeme::temps_processeur();
        Timer::single_shot(REPOS, move || {
            let pris = systeme::temps_processeur()
                .zip(avant)
                .map(|(apres, avant)| apres.saturating_sub(avant));
            let memoires = [systeme::memoire_privee(), systeme::memoire_au_plus_haut()];
            let images = self.images.borrow().len();
            self.dire(&rapport::repos(REPOS, pris, images, memoires));
            finir();
        });
    }
}

/// La fin de l'image où plus rien ne manque : la première commencée après le dernier manque, à `attendait`. Si ce
/// qui est arrivé alors n'a rien changé à l'écran, la dernière dessinée montrait déjà tout.
fn image_complete(images: &[(Instant, Instant)], attendait: Instant) -> Option<Instant> {
    image_apres(images, attendait).or_else(|| images.last().map(|(_, fin)| *fin))
}

/// Où en est, après `parcouru` pixels, une liste qui va et vient sur `course`.
fn aller_retour(parcouru: f32, course: f32) -> f32 {
    let dans_le_tour = parcouru % (2.0 * course);
    course - (dans_le_tour - course).abs()
}

/// Écrit au journal des essais.
pub fn au_journal() -> Box<dyn Fn(String)> {
    Box::new(journal::info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_reponse_qui_ne_redessine_rien_laisse_la_derniere_image() {
        let zero = Instant::now();
        let ms = |n| zero + Duration::from_millis(n);
        let images = [(ms(0), ms(4)), (ms(10), ms(14)), (ms(20), ms(29))];
        assert_eq!(image_complete(&images, ms(5)), Some(ms(14)));
        assert_eq!(image_complete(&images, ms(500)), Some(ms(29)));
        assert_eq!(image_complete(&[], ms(5)), None);
    }

    #[test]
    fn la_liste_va_et_vient_sans_sortir_de_sa_course() {
        let place = |parcouru| aller_retour(parcouru, 100.0);
        assert_eq!([0.0, 40.0, 100.0].map(place), [0.0, 40.0, 100.0]);
        assert_eq!([140.0, 200.0, 230.0].map(place), [60.0, 0.0, 30.0]);
    }
}
