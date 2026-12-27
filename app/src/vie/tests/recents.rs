//! L'historique, par les vrais rappels de l'interface, d'une fenêtre que rien ne montre : ce qui y entre, et ce
//! que chaque geste en fait. Le vrai `recents.json` n'est jamais lu : celui-ci est dans le dossier de l'essai.

mod effacer;
mod entree;
mod etiquettes;
mod gestes;
mod partir;
mod son;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::mpsc::Receiver;

use recif_core::recents::Recents;
use recif_sys::liste::vraie_casse;
use recif_ui::{Boites, CoteUi, FenetrePrincipale, Panneaux};
use slint::PhysicalSize;

use super::fiches::tourner;
use super::session::Banc;
use super::*;
use crate::actions::Action;
use crate::actions::chantier::{Suite, avec_chantier};
use crate::exterieur::{self, Exterieur, Fictif, Operations, Ramasseur};
use crate::incidents::boucle_d_essai::{self, Travail};
use crate::liaison::essais::{chemins_choisis, rang_de, vers_ui};
use crate::{pages, recents};

const UN: CoteUi = CoteUi::Premier;
/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);
/// Il est toujours cette heure-là : le 14 novembre 2023, à midi UTC.
const MIDI: i64 = 1_699_963_200_000;

/// Une fenêtre sur le dossier `a`, l'historique chargé, vide.
struct Essai {
    banc: Banc,
    ui: FenetrePrincipale,
    fictif: Rc<Fictif>,
    numero: u64,
    boucle: Receiver<Travail>,
    racine: PathBuf,
    /// Un essai ne jette rien dans la corbeille de Windows ; s'il s'y trompe, cela n'y reste pas.
    _ramasseur: Ramasseur,
}

impl Drop for Essai {
    fn drop(&mut self) {
        pages::lacher();
        recents::lacher();
        if !std::thread::panicking() {
            let corbeille = &self.fictif.corbeille;
            let recus = corbeille.lock().unwrap_or_else(PoisonError::into_inner);
            assert!(recus.is_empty(), "{recus:?}");
        }
    }
}

impl Essai {
    fn nouveau() -> Self {
        Self::avec(|_| {})
    }

    /// `avant` prépare le disque et l'historique, avant que la fenêtre ne s'ouvre.
    fn avec(avant: impl FnOnce(&Path)) -> Self {
        let boucle = boucle_d_essai::tenir();
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        let banc = Banc::vide();
        banc.tenir_l_horloge();
        let racine = vraie_casse(&banc.chemin("")).unwrap();
        (fictif.operations).replace(Operations::Reelles {
            racine: racine.clone(),
        });
        let _ramasseur = fictif.ramasseur();
        recents::fixer_l_heure(MIDI);
        recents::charger_pour_un_essai(racine.join("recents.json"), vec![racine.join("exclu")]);
        avant(&racine);
        banc.ouvrir(Some("a"));
        let essai = Self {
            ui: banc.fenetre(),
            numero: banc.montrees()[0],
            banc,
            fictif,
            boucle,
            racine,
            _ramasseur,
        };
        essai.ui.window().set_size(PhysicalSize::new(1600, 900));
        essai.tourner();
        essai
    }

    fn chemin(&self, nom: &str) -> PathBuf {
        self.racine.join(nom)
    }

    /// La boucle tourne jusqu'à ce que la fenêtre n'attende plus rien, ni aucune opération.
    fn tourner(&self) {
        loop {
            tourner(&self.boucle, self.numero);
            if !avec_chantier(|c| c.occupe()).unwrap() {
                return;
            }
            self.un_travail();
        }
    }

    #[track_caller]
    fn un_travail(&self) {
        (self.boucle.recv_timeout(GARDE_FOU)).expect("un travail attendu")();
    }

    /// De même, jusqu'à ce que `fini` : ce que rien n'annonce, la surveillance d'un dossier.
    #[track_caller]
    fn attendre(&self, fini: impl Fn(&Self) -> bool) {
        while !fini(self) {
            self.un_travail();
            self.tourner();
        }
    }

    fn passer(&self, ms: u64) {
        self.banc.vivre(Duration::from_millis(ms));
        self.tourner();
    }

    fn geste(&self, geste: impl FnOnce(Panneaux)) {
        geste(self.ui.global::<Panneaux>());
        self.tourner();
    }

    fn aller(&self, chemin: &Path) {
        let texte = chemin.to_str().unwrap();
        self.geste(|p| p.invoke_saisir(UN));
        self.geste(|p| p.invoke_valider_saisie(UN, texte.into()));
    }

    fn rang(&self, chemin: &Path) -> i32 {
        rang_de(self.numero, chemin).expect("dans la liste")
    }

    fn choisir(&self, chemins: &[&Path]) {
        for (n, chemin) in chemins.iter().enumerate() {
            let rang = self.rang(chemin);
            self.geste(|p| p.invoke_cliquer_ligne(UN, rang, n > 0, false));
        }
        assert_eq!(chemins_choisis(self.numero).len(), chemins.len());
    }

    fn ouvrir(&self, chemin: &Path) {
        let rang = self.rang(chemin);
        self.geste(|p| p.invoke_ouvrir_ligne(UN, rang));
    }

    /// Récif a renommé ou déplacé un élément : ce que le chantier en dit.
    fn deplacer(&self, ancien: &str, nouveau: &str) {
        liaison::actions::appliquer(vec![Suite::Deplace {
            ancien: self.chemin(ancien),
            nouveau: self.chemin(nouveau),
        }]);
        self.tourner();
    }

    fn avis(&self) -> String {
        self.ui.get_etat_avis().texte.to_string()
    }

    fn boite(&self) -> Boites<'_> {
        self.ui.global::<Boites>()
    }

    fn action(&self, action: Action) {
        self.ui.invoke_choisir_action(vers_ui(action));
        self.tourner();
    }
}

/// Ce que l'historique retient, du plus récent au plus ancien.
fn retenus() -> Vec<PathBuf> {
    let chemins = |recents: &Recents| {
        let elements = recents.elements().iter();
        elements.map(|e| e.chemin.clone()).collect()
    };
    recents::avec(chemins)
}
