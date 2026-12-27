//! Ce que le fil du crochet fait une fois la main rendue à Windows. Il reste bref : le clavier attend pendant ce temps.

use std::io;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use super::boucle::{Minuterie, Signal};
use super::rappel::{Etat, Systeme, oublier};
use super::{Numero, Ordre};
use crate::incidents::{appeler, signaler};

/// Sans fenêtre montrée après ce temps, l'Explorateur s'ouvre (R1414).
pub(super) const FILET_MS: u32 = 1_000;

const SANS_MINUTERIE: &str =
    "Windows refuse une minuterie à Win+E : l'Explorateur s'ouvre sans attendre Récif";

/// À qui un Win+E s'adresse.
pub(super) struct Demandes {
    pub(super) ordre: Ordre,
    pub(super) demander: Box<dyn Fn(Numero) + Send>,
    pub(super) explorateur: Arc<dyn Fn() + Send + Sync>,
}

/// Le crochet posé, et les demandes en attente de leur fenêtre. Son `Drop` retire l'un et sert les autres.
pub(super) struct Suite<'a, S: Systeme> {
    etat: &'a Etat,
    systeme: &'a S,
    demandes: Demandes,
    dernier: Numero,
    /// Chaque demande sans fenêtre encore, et l'heure de son Win+E, de la plus ancienne à la plus récente.
    en_attente: Vec<(Numero, u32)>,
    /// Les Explorateurs que le filet ouvre ; la fin les attend.
    ouvertures: Vec<JoinHandle<()>>,
    /// Dit à `Ecoute` le crochet retiré, puis, lâché avec la suite, que tout est fini.
    retire: mpsc::Sender<()>,
}

impl<'a, S: Systeme> Suite<'a, S> {
    pub(super) fn poser(
        etat: &'a Etat,
        systeme: &'a S,
        demandes: Demandes,
        retire: mpsc::Sender<()>,
    ) -> io::Result<Self> {
        systeme.poser()?;
        Ok(Self {
            etat,
            systeme,
            demandes,
            dernier: Numero(0),
            en_attente: Vec::new(),
            ouvertures: Vec::new(),
            retire,
        })
    }

    pub(super) fn traiter(&mut self, signal: Signal) {
        match signal {
            Signal::WinE => self.demander(),
            Signal::Montree(n) => self.montree(n),
            Signal::Sonnerie(Minuterie::Filet) => self.tendre_le_filet(),
            Signal::Sonnerie(Minuterie::Oubli) => oublier(self.etat, self.systeme),
            Signal::Relever => self.relever(),
            Signal::Panne => {
                self.systeme.retirer();
                signaler("Le crochet de Win+E a paniqué : retiré jusqu'à la prochaine relève");
            }
            // Le fil s'arrête avant de venir ici.
            Signal::Fin => {}
        }
    }

    fn demander(&mut self) {
        if self.en_attente.is_empty() && !self.systeme.armer(Minuterie::Filet, FILET_MS) {
            // Sans filet, une demande perdue le serait pour de bon : l'Explorateur, et pas de demande.
            self.systeme.envoyer_la_touche_neutre();
            signaler(SANS_MINUTERIE);
            self.ouvrir_l_explorateur();
            return;
        }
        self.dernier = Numero(self.dernier.0.wrapping_add(1));
        let n = self.dernier;
        self.en_attente.push((n, self.systeme.maintenant()));
        if self.demandes.ordre == Ordre::NeutrePuisDemande {
            self.systeme.envoyer_la_touche_neutre();
        }
        // Après une panique, la demande reste en attente : l'Explorateur s'ouvrira.
        appeler("Demande de Win+E", || (self.demandes.demander)(n));
        if self.demandes.ordre == Ordre::DemandePuisNeutre {
            self.systeme.envoyer_la_touche_neutre();
        }
    }

    fn montree(&mut self, n: Numero) {
        let avant = self.en_attente.len();
        self.en_attente.retain(|(attendue, _)| *attendue != n);
        // Une autre attend encore : la minuterie, armée pour la plus ancienne, se règle en sonnant.
        if self.en_attente.is_empty() && avant != 0 {
            self.systeme.desarmer(Minuterie::Filet);
        }
    }

    /// Ouvre l'Explorateur pour chaque demande arrivée au bout de son temps, et attend la suivante.
    fn tendre_le_filet(&mut self) {
        let maintenant = self.systeme.maintenant();
        while let Some(&(_, heure)) = self.en_attente.first() {
            let age = maintenant.wrapping_sub(heure);
            if age < FILET_MS {
                if self.systeme.armer(Minuterie::Filet, FILET_MS - age) {
                    return;
                }
                signaler(SANS_MINUTERIE);
            }
            self.en_attente.remove(0);
            self.ouvrir_l_explorateur();
        }
    }

    /// Sur un fil à part : ouvrir un programme peut durer, et tout le clavier attendrait.
    fn ouvrir_l_explorateur(&mut self) {
        let explorateur = Arc::clone(&self.demandes.explorateur);
        let lance = thread::Builder::new()
            .name("recif-win-e-explorateur".into())
            .spawn(move || ouvrir_ici(&*explorateur));
        self.ouvertures.retain(|fil| !fil.is_finished());
        match lance {
            Ok(fil) => self.ouvertures.push(fil),
            // Pas de fil : mieux vaut un clavier qui attend qu'un Win+E sans rien.
            Err(_) => ouvrir_ici(&*self.demandes.explorateur),
        }
    }

    /// Un crochet neuf, sur le même fil : l'ancien d'abord retiré, il n'y en a jamais deux. Entre les deux, une touche
    /// passe sans être vue ; ce ne sera pas le relâchement d'un E avalé, que la relève attend.
    fn relever(&mut self) {
        if self.etat.avale.get() {
            self.etat.releve.set(true);
            return;
        }
        self.etat.releve.set(false);
        self.etat.en_panne.set(false);
        self.systeme.retirer();
        if let Err(e) = self.systeme.poser() {
            signaler(format_args!(
                "Crochet de Win+E non reposé, Win+E ouvre l'Explorateur : {e}"
            ));
        }
    }
}

/// Appelle l'Explorateur sur ce fil ; une panique se dit et s'arrête là.
fn ouvrir_ici(explorateur: &(dyn Fn() + Send + Sync)) {
    appeler("L'Explorateur à la place de Récif", explorateur);
}

impl<S: Systeme> Drop for Suite<'_, S> {
    /// Le clavier d'abord, puis l'Explorateur, une fois, si une demande n'a pas sa fenêtre. Sur ce fil, que
    /// l'`Ecoute` attend : un autre mourrait avec le processus.
    fn drop(&mut self) {
        self.systeme.retirer();
        let _ = self.retire.send(());
        // Arrivés après la demande de fin, avant le retrait.
        let mut a_ouvrir = false;
        while let Some(signal) = self.systeme.restant() {
            match signal {
                Signal::WinE => {
                    self.systeme.envoyer_la_touche_neutre();
                    a_ouvrir = true;
                }
                Signal::Montree(n) => self.en_attente.retain(|(attendue, _)| *attendue != n),
                _ => {}
            }
        }
        if a_ouvrir || !self.en_attente.is_empty() {
            ouvrir_ici(&*self.demandes.explorateur);
        }
        for fil in self.ouvertures.drain(..) {
            let _ = fil.join();
        }
    }
}
