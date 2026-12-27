//! Les gestes sur la corbeille, par les vrais rappels de l'interface, d'une fenêtre que rien ne montre : ce que
//! chacun fait d'une fausse corbeille, rangée dans le dossier de l'essai, par le vrai moteur de Windows.

mod gestes;
mod vider;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::mpsc::Receiver;

use recif_core::corbeille::{Fiche, fiche_de};
use recif_core::depot::Touches;
use recif_core::pages::IdPage;
use recif_core::session::{FenetreRetenue, OngletRetenu, RangeeRetenue};
use recif_sys::corbeille::Racine;
use recif_sys::liste::vraie_casse;
use recif_ui::{ApercuUi, Boites, CoteUi, FenetrePrincipale, Panneaux};
use slint::PhysicalSize;
use slint::platform::{Key, WindowEvent};

use super::fiches::tourner;
use super::session::Banc;
use super::*;
use crate::actions::Action;
use crate::actions::chantier::avec_chantier;
use crate::exterieur::{self, Exterieur, Fictif, Operations, Ramasseur};
use crate::incidents::boucle_d_essai::{self, Travail};
use crate::liaison::essais::{chemins_choisis, rang_de, vers_ui};
use crate::pages;

const UN: CoteUi = CoteUi::Premier;
/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

/// La corbeille dans le premier panneau, l'actif ; en face, le dossier `c`.
struct Essai {
    banc: Banc,
    ui: FenetrePrincipale,
    fictif: Rc<Fictif>,
    numero: u64,
    boucle: Receiver<Travail>,
    /// `C:\` et `D:\`.
    racines: [Racine; 2],
    jetes: Cell<i64>,
    /// Un essai ne jette rien dans la corbeille de Windows ; s'il s'y trompe, cela n'y reste pas.
    _ramasseur: Ramasseur,
}

impl Drop for Essai {
    fn drop(&mut self) {
        pages::lacher();
        if !std::thread::panicking() {
            self.verifier_que_windows_n_a_rien_recu();
        }
    }
}

fn fenetre(racine: &Path) -> FenetreRetenue {
    let page = IdPage::corbeille();
    let rangee = |onglets| RangeeRetenue { onglets, actif: 0 };
    FenetreRetenue {
        double: true,
        rangees: vec![
            rangee(vec![OngletRetenu::Page { page }]),
            rangee(vec![racine.join("c").as_path().into()]),
        ],
        ..FenetreRetenue::default()
    }
}

impl Essai {
    /// `jeter` remplit la corbeille avant que la fenêtre s'ouvre.
    fn avec(jeter: impl FnOnce(&Self)) -> Self {
        let boucle = boucle_d_essai::tenir();
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        let banc = Banc::nouveau(|racine| vec![fenetre(&vraie_casse(racine).unwrap())]);
        let racine = vraie_casse(&banc.chemin("")).unwrap();
        let bac = |lettre: &str, ou: &str| {
            let fausse = &fictif.fausse_corbeille;
            (fausse.poser_un_disque(Path::new(lettre), &racine.join("bac").join(ou))).unwrap()
        };
        let racines = [bac(r"C:\", "c"), bac(r"D:\", "d")];
        fictif.operations.replace(Operations::Reelles { racine });
        let _ramasseur = fictif.ramasseur();
        // Une fenêtre qui n'est pas encore la sienne : celle de l'essai naît une fois la corbeille remplie.
        let mut essai = Self {
            ui: FenetrePrincipale::new().unwrap(),
            banc,
            fictif,
            numero: 0,
            boucle,
            racines,
            jetes: Cell::new(0),
            _ramasseur,
        };
        jeter(&essai);
        essai.banc.ouvrir(None);
        essai.ui = essai.banc.fenetre();
        essai.ui.window().set_size(PhysicalSize::new(1600, 900));
        essai.numero = essai.banc.montrees()[0];
        essai.tourner();
        essai
    }

    /// Le chemin réel de `nom` dans le dossier de l'essai.
    fn chemin(&self, nom: &str) -> PathBuf {
        vraie_casse(&self.banc.chemin("")).unwrap().join(nom)
    }

    /// Jette un fichier qui était `nom`, dans le dossier de l'essai ; il contient `contenu`.
    fn jeter(&self, disque: usize, nom: &str, contenu: &str) -> PathBuf {
        let taille = contenu.len() as u64;
        self.jeter_ce_que(disque, nom, taille, |ou| fs::write(ou, contenu))
    }

    fn jeter_un_dossier(&self, nom: &str) -> PathBuf {
        self.jeter_ce_que(0, nom, 0, |ou| fs::create_dir(ou))
    }

    fn jeter_ce_que(
        &self,
        disque: usize,
        nom: &str,
        taille: u64,
        creer: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> PathBuf {
        self.jetes.set(self.jetes.get() + 1);
        let fiche = Fiche {
            origine: self.chemin(nom),
            supprime_ms: 1_700_000_000_000 + self.jetes.get() * 60_000,
            taille,
        };
        let fausse = &self.fictif.fausse_corbeille;
        (fausse.jeter(&self.racines[disque], &fiche, creer)).unwrap()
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

    fn reprendre_les_vraies_operations(&self) {
        let racine = self.chemin("");
        (self.fictif.operations).replace(Operations::Reelles { racine });
    }

    /// Rien n'est allé dans la corbeille de Windows.
    fn verifier_que_windows_n_a_rien_recu(&self) {
        let corbeille = &self.fictif.corbeille;
        let recus = corbeille.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(recus.is_empty(), "{recus:?}");
    }

    #[track_caller]
    fn un_travail(&self) {
        (self.boucle.recv_timeout(GARDE_FOU)).expect("un travail attendu")();
    }

    /// De même, jusqu'à ce que `fini` : ce que rien n'annonce, la surveillance ou le compte d'un vidage.
    #[track_caller]
    fn attendre(&self, fini: impl Fn(&Self) -> bool) {
        while !fini(self) {
            self.un_travail();
            self.tourner();
        }
    }

    fn geste(&self, geste: impl FnOnce(Panneaux)) {
        geste(self.ui.global::<Panneaux>());
        self.tourner();
    }

    fn rang(&self, jete: &Path) -> i32 {
        rang_de(self.numero, jete).expect("dans la liste")
    }

    fn montre(&self, jete: &Path) -> bool {
        rang_de(self.numero, jete).is_some()
    }

    fn choisir(&self, jetes: &[&Path]) {
        for (n, jete) in jetes.iter().enumerate() {
            let rang = self.rang(jete);
            self.geste(|p| p.invoke_cliquer_ligne(UN, rang, n > 0, false));
        }
        assert_eq!(chemins_choisis(self.numero).len(), jetes.len());
    }

    fn taper_l_adresse(&self, texte: &str) {
        self.geste(|p| p.invoke_saisir(UN));
        self.geste(|p| p.invoke_valider_saisie(UN, texte.into()));
    }

    fn action(&self, action: Action) {
        self.ui.invoke_choisir_action(vers_ui(action));
        self.tourner();
    }

    fn texte(&self, texte: &str, ctrl: bool, maj: bool) {
        (self.ui).invoke_touche_liste(texte.into(), ctrl, maj, false, false, false);
        self.tourner();
    }

    /// Une vraie touche, celle que reçoit l'élément qui a le clavier.
    fn presser(&self, touche: Key) {
        let text = slint::SharedString::from(touche);
        for evenement in [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ] {
            self.ui.window().dispatch_event(evenement);
        }
        self.tourner();
    }

    fn avis(&self) -> String {
        self.ui.get_etat_avis().texte.to_string()
    }

    fn boite(&self) -> Boites<'_> {
        self.ui.global::<Boites>()
    }

    fn confirmer(&self) {
        self.boite().invoke_confirmer();
        self.tourner();
    }

    fn en_grand(&self) -> bool {
        self.ui.global::<ApercuUi>().get_en_grand()
    }

    /// Tout ce que contiennent les corbeilles, contenus et fiches.
    fn bac(&self) -> Vec<PathBuf> {
        let mut vus = Vec::new();
        for racine in &self.racines {
            let elements = fs::read_dir(&racine.dossier).unwrap();
            vus.extend(elements.map(|e| e.unwrap().path()));
        }
        vus.sort();
        vus
    }

    fn lire(&self, nom: &str) -> Option<String> {
        fs::read_to_string(self.chemin(nom)).ok()
    }
}

/// `jete` et sa fiche ne sont plus à la corbeille.
fn est_parti(jete: &Path) -> bool {
    !jete.exists() && !fiche_de(jete).unwrap().exists()
}

/// `jete` et sa fiche y sont toujours.
fn est_la(jete: &Path) -> bool {
    jete.exists() && fiche_de(jete).unwrap().exists()
}
