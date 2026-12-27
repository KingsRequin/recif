//! Mesure de ce que coûte au fil de l'interface un gros lot déplacé d'un panneau à l'autre, puis annulé,
//! par le vrai moteur de Windows, dans un dossier temporaire et une fenêtre hors écran :
//!
//! ```text
//! cargo test -p recif --release -j 1 -- --ignored --nocapture un_gros_lot_deplace_puis_annule
//! ```
//!
//! `RECIF_MESURE_NOMBRE` change le nombre de fichiers (10 000).

use std::path::Path;
use std::time::{Duration, Instant};

use recif_ui::Panneaux;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Rgb8Pixel, SharedString};

use super::exterieur_fictif::fictif;
use super::fenetres::{Montree, brancher_le_relais};
use super::plateforme::{self, Commandes};
use super::scenario::Scenario;
use crate::actions::chantier::avec_chantier;
use crate::exterieur::Operations;
use crate::liaison;
use crate::navigation::decrit::Depart;

/// Un tour plus long se dit.
const LONG: Duration = Duration::from_millis(30);
/// Ce qui suit une opération (relectures, tailles) a fini d'arriver.
const APRES: Duration = Duration::from_secs(4);
const GARDE_FOU: Duration = Duration::from_secs(600);

/// La fenêtre, et ce que son fil a pris de plus long depuis le dernier bilan.
struct Banc {
    commandes: Commandes,
    montree: Montree,
    pixels: Vec<Rgb8Pixel>,
    largeur: usize,
    dernier: Instant,
}

/// Le plus long travail remis à la boucle, et le plus long dessin.
#[derive(Default)]
struct Pire {
    travail: Duration,
    dessin: Duration,
}

impl Banc {
    fn nouveau(premier: &Path, second: &Path) -> Self {
        let commandes = plateforme::poser().unwrap();
        let scenario =
            Scenario::lire("largeur = 1400\nhauteur = 850\nfichiers = []\ngestes = []\n").unwrap();
        brancher_le_relais();
        let depart = Depart::sur(premier.into(), Some(second.into()));
        let montree = Montree::nouvelle(&scenario, &depart, &commandes).unwrap();
        let montree = montree.sur_son_ecran(&scenario);
        let taille = montree.fenetre.size();
        Self {
            commandes,
            montree,
            pixels: vec![Rgb8Pixel::default(); (taille.width * taille.height) as usize],
            largeur: taille.width as usize,
            dernier: Instant::now(),
        }
    }

    /// Un tour de boucle, à l'heure vraie, chaque travail chronométré.
    fn tour(&mut self, debut: Instant, pire: &mut Pire) {
        self.commandes.file.attendre(Duration::from_millis(5));
        self.commandes.horloge.avancer(self.dernier.elapsed());
        self.dernier = Instant::now();
        let mut noter = |quoi: &str, depuis: Instant| {
            let pris = depuis.elapsed();
            if pris > LONG {
                let quand = debut.elapsed().as_secs_f32();
                println!("  {quand:7.2} s : {quoi} {} ms", pris.as_millis());
            }
            pire.travail = pire.travail.max(pris);
        };
        for travail in self.commandes.file.prendre() {
            let depuis = Instant::now();
            travail();
            noter("travail", depuis);
        }
        let depuis = Instant::now();
        slint::platform::update_timers_and_animations();
        noter("minuteries", depuis);
        let depuis = Instant::now();
        let (pixels, largeur) = (&mut self.pixels, self.largeur);
        self.montree.fenetre.draw_if_needed(|moteur| {
            moteur.render(pixels, largeur);
        });
        pire.dessin = pire.dessin.max(depuis.elapsed());
    }

    /// Tourne jusqu'à ce que `fini` soit vrai depuis [`APRES`].
    fn tourner(&mut self, quoi: &str, fini: impl Fn(&Self) -> bool) {
        println!("{quoi}");
        let debut = Instant::now();
        let mut pire = Pire::default();
        let mut depuis = None;
        while depuis.is_none_or(|depuis: Instant| depuis.elapsed() < APRES) {
            assert!(debut.elapsed() < GARDE_FOU, "{quoi} : rien n'a fini");
            self.tour(debut, &mut pire);
            if fini(self) {
                depuis.get_or_insert_with(Instant::now);
            } else {
                depuis = None;
            }
        }
        println!(
            "  {quoi}, {:.1} s : travail {} ms au plus, dessin {} ms au plus",
            debut.elapsed().as_secs_f32(),
            pire.travail.as_millis(),
            pire.dessin.as_millis()
        );
    }

    /// Presse `touche`, `tenue` enfoncée s'il y en a une.
    fn presser(&self, tenue: Option<Key>, touche: impl Into<SharedString>) {
        let touche = touche.into();
        let tenue = tenue.map(SharedString::from);
        let envoyer = |evenement| self.montree.fenetre.dispatch_event(evenement);
        let depuis = Instant::now();
        if let Some(text) = tenue.clone() {
            envoyer(WindowEvent::KeyPressed { text });
        }
        let text = touche.clone();
        envoyer(WindowEvent::KeyPressed { text });
        envoyer(WindowEvent::KeyReleased { text: touche });
        if let Some(text) = tenue {
            envoyer(WindowEvent::KeyReleased { text });
        }
        println!("  la touche : {} ms", depuis.elapsed().as_millis());
    }
}

fn nombre_dans(dossier: &Path) -> usize {
    std::fs::read_dir(dossier).unwrap().count()
}

fn chantier_au_repos() -> bool {
    avec_chantier(|c| !c.occupe()).unwrap_or(false)
}

#[test]
#[ignore = "mesure : déplace 10 000 fichiers par Windows, à lancer à la main, seule, en release"]
fn un_gros_lot_deplace_puis_annule() {
    let nombre: usize = std::env::var("RECIF_MESURE_NOMBRE")
        .map_or(10_000, |nombre| nombre.parse().expect("un nombre"));
    let racine = tempfile::tempdir().unwrap();
    let (a, b) = (racine.path().join("a"), racine.path().join("b"));
    for dossier in [&a, &b] {
        std::fs::create_dir(dossier).unwrap();
    }
    for i in 0..nombre {
        std::fs::write(a.join(format!("fichier {i:05}.txt")), "").unwrap();
    }
    let racine_reelle = std::fs::canonicalize(racine.path()).unwrap();
    let racine_reelle = recif_core::chemin::sans_prefixe_etendu(&racine_reelle).unwrap();
    (fictif().unwrap().operations).replace(Operations::Reelles {
        racine: racine_reelle,
    });

    let mut banc = Banc::nouveau(&a, &b);
    let numero = banc.montree.numero;
    banc.tourner("Ouverture", |_| liaison::au_repos(numero));
    let panneaux = banc.montree.ui.global::<Panneaux>();
    panneaux.invoke_cliquer_ligne(panneaux.get_actif(), 0, false, false);
    banc.presser(Some(Key::Control), 'a');
    banc.tourner("Tout choisir", |_| liaison::au_repos(numero));
    // Le pas d'où l'on revient retient les éléments choisis : ils suivront l'opération.
    banc.presser(Some(Key::Alt), Key::UpArrow);
    banc.tourner("Remonter", |_| liaison::au_repos(numero));
    banc.presser(Some(Key::Alt), Key::LeftArrow);
    banc.tourner("Revenir", |_| liaison::au_repos(numero));

    banc.presser(None, Key::F8);
    banc.tourner("Déplacement", |_| chantier_au_repos());
    assert_eq!((nombre_dans(&a), nombre_dans(&b)), (0, nombre));
    banc.presser(Some(Key::Control), 'z');
    banc.tourner("Annulation", |_| chantier_au_repos());
    assert_eq!((nombre_dans(&a), nombre_dans(&b)), (nombre, 0));
}
