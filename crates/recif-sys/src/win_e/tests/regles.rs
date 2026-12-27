//! Des suites de gestes au hasard, sur un clavier inventé et le Windows qui le suit : quoi qu'il arrive, aucune touche
//! ne reste enfoncée pour Windows une fois relâchée.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};

use essais_par_regles::prelude::*;

use super::super::boucle::{Minuterie, Signal};
use super::super::juger::Modificateurs;
use super::super::rappel::{E, Etat, recevoir};
use super::super::suite::{Demandes, Suite};
use super::super::{Numero, Ordre};
use super::{Fait, Faux};

#[derive(Clone, Copy, Debug)]
enum Geste {
    /// Un appui de E, ou une répétition si elle est tenue.
    AppuiE,
    RelacheE,
    Windows(bool),
    Maj(bool),
    /// Une fenêtre d'administrateur prend le devant, ou le rend : le crochet ne voit plus rien.
    Administrateur(bool),
    BureauADistance(bool),
    Relever,
    /// Rien n'arrive pendant longtemps : l'oubli sonne, s'il est armé.
    Attendre,
    /// Le prochain rappel panique.
    Panique,
}

fn geste() -> impl Strategy<Value = Geste> {
    prop_oneof![
        6 => Just(Geste::AppuiE),
        4 => Just(Geste::RelacheE),
        4 => any::<bool>().prop_map(Geste::Windows),
        2 => any::<bool>().prop_map(Geste::Maj),
        2 => any::<bool>().prop_map(Geste::Administrateur),
        1 => any::<bool>().prop_map(Geste::BureauADistance),
        2 => Just(Geste::Relever),
        1 => Just(Geste::Attendre),
        1 => Just(Geste::Panique),
    ]
}

/// Le clavier, et ce que Windows en a vu passer.
struct Monde<'a> {
    faux: &'a Faux,
    etat: &'a Etat,
    suite: Suite<'a, Faux>,
    demandes: Arc<AtomicU32>,
    /// E tenue par le doigt.
    e: bool,
    /// Les touches tenues d'après Windows, E comprise.
    vues: Modificateurs,
    administrateur: bool,
    oubli_arme: bool,
}

impl Monde<'_> {
    /// Fait ce que le fil a reçu, comme sa boucle.
    fn servir(&mut self) {
        loop {
            let faits = self.faux.faits();
            if faits.is_empty() {
                return;
            }
            for fait in faits {
                match fait {
                    Fait::Arme(Minuterie::Oubli, _) => self.oubli_arme = true,
                    Fait::Desarme(Minuterie::Oubli) => self.oubli_arme = false,
                    Fait::Poste(signal) => self.suite.traiter(signal),
                    _ => {}
                }
            }
        }
    }

    /// La touche passe-t-elle jusqu'à Windows ? Sans crochet pour la voir, toujours.
    fn passe(&mut self, touche: u32, relachement: bool) -> bool {
        self.faux.tenues.set(self.vues);
        let vue = self.faux.pose.get() && !self.administrateur;
        let brut = self.faux.brut(touche, relachement);
        let avalee = vue && recevoir(self.etat, self.faux, &brut);
        self.servir();
        !avalee
    }

    fn e(&mut self, relachement: bool) {
        self.e = !relachement;
        if self.passe(E, relachement) {
            self.vues.e = !relachement;
        }
    }

    fn faire(&mut self, geste: Geste) {
        match geste {
            Geste::AppuiE => self.e(false),
            Geste::RelacheE => self.e(true),
            Geste::Windows(tenue) => {
                assert!(self.passe(0x5B, !tenue), "la touche Windows passe toujours");
                self.vues.windows = tenue;
            }
            Geste::Maj(tenue) => {
                assert!(self.passe(0x10, !tenue), "Maj passe toujours");
                self.vues.maj = tenue;
            }
            Geste::Administrateur(devant) => self.administrateur = devant,
            Geste::BureauADistance(devant) => {
                self.faux
                    .exe
                    .set(if devant { "mstsc.exe" } else { "dia.exe" })
            }
            Geste::Relever => {
                self.suite.traiter(Signal::Relever);
                self.servir();
            }
            Geste::Attendre => {
                if std::mem::take(&mut self.oubli_arme) {
                    self.suite.traiter(Signal::Sonnerie(Minuterie::Oubli));
                    self.servir();
                }
                assert!(!self.etat.avale.get(), "un E avalé s'oublie toujours");
            }
            Geste::Panique => self.faux.panique.set(true),
        }
    }
}

proptest! {
    #![proptest_config(reglages(2_000))]

    #[test]
    fn aucune_touche_ne_reste_coincee(gestes in vec(geste(), 1..60)) {
        let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
        faux.exe.set("dia.exe");
        let demandes = Arc::new(AtomicU32::new(0));
        let compte = Arc::clone(&demandes);
        let suite = Suite::poser(&etat, &faux, Demandes {
            ordre: Ordre::NeutrePuisDemande,
            demander: Box::new(move |_: Numero| {
                compte.fetch_add(1, Ordering::Relaxed);
            }),
            explorateur: Arc::new(|| {}),
        }, mpsc::channel().0).unwrap();
        let mut monde = Monde {
            faux: &faux,
            etat: &etat,
            suite,
            demandes,
            e: false,
            vues: Modificateurs::default(),
            administrateur: false,
            oubli_arme: false,
        };
        // Les demandes depuis que E est tenue, sans oubli entre-temps.
        let mut de_cet_appui = 0;
        for geste in gestes {
            let (tenue, avant) = (monde.e, monde.demandes.load(Ordering::Relaxed));
            monde.faire(geste);
            let neuves = monde.demandes.load(Ordering::Relaxed) - avant;
            if !tenue || matches!(geste, Geste::Attendre) {
                de_cet_appui = 0;
            }
            de_cet_appui += neuves;
            prop_assert!(de_cet_appui <= 1, "deux fenêtres pour un Win+E");
            if !monde.e {
                prop_assert!(!monde.vues.e, "E reste enfoncée pour Windows");
            }
            if monde.etat.avale.get() {
                prop_assert!(monde.oubli_arme, "un E avalé sans oubli armé");
            }
        }
        // Tout relâché, le calme revenu, Win+E et E seule font ce qu'ils doivent.
        faux.panique.set(false);
        for geste in [
            Geste::Administrateur(false), Geste::BureauADistance(false), Geste::RelacheE, Geste::Windows(false),
            Geste::Maj(false), Geste::Attendre, Geste::Relever,
        ] {
            monde.faire(geste);
        }
        prop_assert!(faux.pose.get());
        monde.faire(Geste::AppuiE);
        prop_assert!(monde.vues.e, "E s'écrit");
        monde.faire(Geste::RelacheE);
        prop_assert!(!monde.vues.e);
        let avant = monde.demandes.load(Ordering::Relaxed);
        monde.faire(Geste::Windows(true));
        monde.faire(Geste::AppuiE);
        prop_assert_eq!(monde.demandes.load(Ordering::Relaxed), avant + 1);
        prop_assert!(!monde.vues.e, "Win+E est avalé");
    }
}
