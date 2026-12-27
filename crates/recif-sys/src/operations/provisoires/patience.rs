//! Le temps qu'une opération laisse à un autre programme, un antivirus sans doute, pour lâcher ce qu'il tient.

use std::cell::Cell;
use std::fmt;
use std::io;
use std::thread;
use std::time::Duration;

const ENTRE_DEUX_ESSAIS: Duration = Duration::from_millis(50);
/// Trente secondes en commun : renoncer jetterait tout ce qui vient de s'écrire.
const COMMUNS: usize = 600;
/// Une seconde et demie pour chacun, quoi que les autres aient pris.
const PROPRES: usize = 30;
/// Autant de mises en place refusées de suite pour la même raison : le dossier est en cause, et plus rien ne s'attend tant que rien ne
/// l'[innocente](Patience::innocenter_le_dossier).
const REFUS_DE_SUITE: usize = 3;

/// Ce que des éléments bloqués peuvent encore attendre, ensemble : leurs attentes ne s'additionnent pas.
pub struct Patience {
    communs: Cell<usize>,
    propres: usize,
    dormir: Box<dyn Fn()>,
    /// Le code des derniers refus, et combien de suite.
    refus: Cell<(i32, usize)>,
}

impl fmt::Debug for Patience {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Patience({})", self.communs.get())
    }
}

impl Default for Patience {
    fn default() -> Self {
        Self::avec(COMMUNS, PROPRES, || thread::sleep(ENTRE_DEUX_ESSAIS))
    }
}

impl Patience {
    /// `communs` attentes pour tous, après les `propres` de chacun ; `dormir` en fait une.
    pub fn avec(communs: usize, propres: usize, dormir: impl Fn() + 'static) -> Self {
        Self {
            communs: Cell::new(communs),
            propres,
            dormir: Box::new(dormir),
            refus: Cell::default(),
        }
    }

    /// Les attentes d'un élément ; aucune si le dossier [refuse](Self::dossier_refuse) tout.
    pub fn pour_un(&self) -> Attente<'_> {
        Attente {
            patience: self,
            propres: Cell::new(self.propres),
            pris: Cell::new(0),
        }
    }

    /// Vrai après trois mises en place refusées de suite pour la même raison ; une seule qui se fait l'efface.
    pub fn dossier_refuse(&self) -> bool {
        self.refus.get().1 >= REFUS_DE_SUITE
    }

    /// Le dossier accepte encore un fichier : les refus ne venaient pas de lui, et chacun attend de nouveau.
    pub fn innocenter_le_dossier(&self) {
        self.refus.take();
    }

    /// Une mise en place s'est faite, ou a été refusée même après son attente.
    pub(super) fn noter(&self, issue: Result<(), &io::Error>) {
        let (dernier, combien) = self.refus.get();
        let refus = issue.err().filter(|e| super::peut_se_lever(e));
        self.refus
            .set(match refus.and_then(io::Error::raw_os_error) {
                None => (0, 0),
                Some(code) if code == dernier => (code, combien + 1),
                Some(code) => (code, 1),
            });
    }

    /// Combien d'attentes communes il reste.
    pub fn restent(&self) -> usize {
        self.communs.get()
    }
}

/// Celles d'un élément : les siennes, puis celles de tous.
#[derive(Debug)]
pub struct Attente<'a> {
    patience: &'a Patience,
    propres: Cell<usize>,
    /// Ce qu'il a pris à tous.
    pris: Cell<usize>,
}

impl Attente<'_> {
    /// Attend un peu ; faux, sans attendre, s'il n'en reste plus.
    pub fn attendre(&self) -> bool {
        let communs = &self.patience.communs;
        if self.patience.dossier_refuse() {
            return false;
        } else if self.propres.get() > 0 {
            self.propres.set(self.propres.get() - 1);
        } else if communs.get() > 0 {
            communs.set(communs.get() - 1);
            self.pris.set(self.pris.get() + 1);
        } else {
            return false;
        }
        (self.patience.dormir)();
        true
    }

    pub(super) fn patience(&self) -> &Patience {
        self.patience
    }

    /// Ce qu'il attendait s'est fait : cette attente n'aura rien coûté, ni à lui, ni aux autres.
    pub fn aboutir(&self) {
        let communs = &self.patience.communs;
        communs.set(communs.get() + self.pris.take());
        self.propres.set(self.patience.propres);
    }
}
