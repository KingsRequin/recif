//! Les jeux de ce PC : le dernier relevé, un seul pour toutes les fenêtres, sur le fil de l'interface. Relu au
//! lancement dans `jeux.json`, il se refait sur demande, un à la fois ; un disque muet y garde ses jeux
//! ([`Releve::suivi_de`]). Sans [`charger`] (un essai, le rendu hors écran), il ne vit que le temps du processus.

use std::cell::RefCell;
use std::mem;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use recif_core::magasins::releve::{Releve, lire};
use recif_sys::magasins::{Ecart, Resultat};

use crate::apercu::horloge;
use crate::ecrivain::Ecrivain;
use crate::exterieur::Reponse;
use crate::incidents::sur_la_boucle;
use crate::ouvriers::nouvelle_generation;
use crate::{exterieur, journal};

/// Au-delà, montrer la page refait le relevé.
const VIEUX: Duration = Duration::from_secs(60);

/// Quand refaire le relevé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quand {
    /// S'il est vieux : la page s'ouvre, ou sa fenêtre revient.
    SiVieux,
    /// Même tout neuf : F5.
    Toujours,
}

/// Une demande a une réponse : [`avec`] lit désormais le relevé d'après.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Avis {
    /// Celui que [`demander`] a rendu : une page qui en attend un autre n'a rien à en faire.
    pub numero: u64,
    /// Faux si les jeux sont les mêmes, ou si la recherche a échoué : rien n'est à remontrer.
    pub change: bool,
    /// Faux si un disque tarde : les jeux des autres sont là, et un second avis du même numéro viendra, le dernier.
    pub fini: bool,
}

/// À qui dire les réponses, une ou deux fois, sur le fil de l'interface.
pub type Rappel = Rc<dyn Fn(Avis)>;

struct Demande {
    numero: u64,
    rappels: Vec<Rappel>,
}

/// Ce qu'une réponse fait faire, hors de tout emprunt.
struct Suite {
    rappels: Vec<Rappel>,
    avis: Avis,
    /// La recherche à lancer ensuite.
    ensuite: Option<u64>,
}

struct Tenu {
    releve: Rc<Releve>,
    /// Celui d'avant la recherche en cours, une fois qu'elle a répondu une première fois : la dernière réponse le
    /// suit, lui. Ce que la première ne savait pas n'y a rien effacé.
    avant: Option<Rc<Releve>>,
    /// À l'horloge de l'appli ; `None` s'il vient du fichier, d'une autre session : il est vieux.
    fait: Option<Duration>,
    en_cours: Option<Demande>,
    /// Partira après celle en cours, qui a pu lire un magasin avant ce que l'utilisateur vient d'y changer.
    suivante: Option<Demande>,
    ecrivain: Ecrivain<Releve>,
    /// Ceux du dernier relevé, que le journal a déjà dits.
    ecarts: Vec<Ecart>,
}

thread_local! {
    static TENU: RefCell<Tenu> = RefCell::new(Tenu::vide());
}

impl Demande {
    fn nouvelle() -> Self {
        Self {
            numero: nouvelle_generation(),
            rappels: Vec::new(),
        }
    }
}

impl Tenu {
    fn vide() -> Self {
        Self {
            releve: Rc::default(),
            avant: None,
            fait: None,
            en_cours: None,
            suivante: None,
            ecrivain: Ecrivain::aucun(),
            ecarts: Vec::new(),
        }
    }

    fn est_vieux(&self) -> bool {
        let age = |fait| horloge::maintenant().saturating_sub(fait);
        self.fait.is_none_or(|fait| age(fait) > VIEUX)
    }

    /// Le numéro de la demande qui répondra, et si sa recherche est à lancer.
    fn demander(&mut self, quand: Quand, rappel: Rappel) -> Option<(u64, bool)> {
        let a_lancer = self.en_cours.is_none();
        if a_lancer && quand == Quand::SiVieux && !self.est_vieux() {
            return None;
        }
        let place = if a_lancer || quand == Quand::SiVieux {
            &mut self.en_cours
        } else {
            &mut self.suivante
        };
        let demande = place.get_or_insert_with(Demande::nouvelle);
        demande.rappels.push(rappel);
        Some((demande.numero, a_lancer))
    }

    /// Garde ce que la recherche `numero` a trouvé ; `None` si personne n'attendait cette réponse.
    fn accueillir(&mut self, numero: u64, reponse: Reponse) -> Option<Suite> {
        let demande = self.en_cours.as_ref();
        let demande = demande.filter(|demande| demande.numero == numero)?;
        let rappels = demande.rappels.clone();
        let (fini, change) = match reponse {
            Reponse::Premiere(resultat) => (false, self.montrer_deja(resultat)),
            Reponse::Derniere(resultat) => {
                self.en_cours = self.suivante.take();
                let avant = self.avant.take();
                let garder = |resultat| self.garder(avant, resultat);
                (true, resultat.is_some_and(garder))
            }
        };
        let ensuite = self.en_cours.as_ref().filter(|_| fini);
        Some(Suite {
            rappels,
            avis: Avis {
                numero,
                change,
                fini,
            },
            ensuite: ensuite.map(|demande| demande.numero),
        })
    }

    /// Montre une première réponse, sans l'écrire ni tenir le relevé pour fait. Vrai si les jeux ont changé.
    fn montrer_deja(&mut self, resultat: Resultat) -> bool {
        let releve = self.releve.suivi_de(resultat.trouvaille);
        self.avant = Some(self.releve.clone());
        self.montrer(releve)
    }

    /// Garde une dernière réponse, après le relevé `avant`, à défaut celui qu'on a. Vrai si les jeux ont changé.
    fn garder(&mut self, avant: Option<Rc<Releve>>, resultat: Resultat) -> bool {
        for ecart in self.ecarts_neufs(resultat.ecarts) {
            journal::avertissement(format_args!("Jeux : {ecart}"));
        }
        let avant = avant.as_ref().unwrap_or(&self.releve);
        let releve = avant.suivi_de(resultat.trouvaille);
        self.fait = Some(horloge::maintenant());
        self.ecrivain.ecrire(&releve);
        self.montrer(releve)
    }

    fn montrer(&mut self, releve: Releve) -> bool {
        let montre = mem::replace(&mut self.releve, Rc::new(releve));
        (&montre.jeux, montre.complet) != (&self.releve.jeux, self.releve.complet)
    }

    /// Ceux que le relevé d'avant n'avait pas : un fichier abîmé l'est à chaque fois.
    fn ecarts_neufs(&mut self, ecarts: Vec<Ecart>) -> Vec<Ecart> {
        let avant = mem::replace(&mut self.ecarts, ecarts);
        let neufs = self.ecarts.iter().filter(|ecart| !avant.contains(ecart));
        neufs.copied().collect()
    }
}

/// Lit le relevé dans `chemin`, et l'y écrira ensuite si `ecrire`. Avant la boucle de Slint, puis [`lacher`] après
/// elle.
pub fn charger(chemin: Option<PathBuf>, ecrire: bool) {
    let Some(chemin) = chemin else {
        return;
    };
    let releve = lire(&chemin);
    let ecrivain = if ecrire {
        // Rien à dire à l'utilisateur : ce fichier se refait.
        Ecrivain::demarrer("les jeux", chemin, releve.clone(), || {})
    } else {
        Ecrivain::aucun()
    };
    TENU.set(Tenu {
        releve: Rc::new(releve),
        ecrivain,
        ..Tenu::vide()
    });
}

/// Lit le dernier relevé. Vide tant qu'aucun n'a été fait ([`Releve::heure`] vaut alors 0).
pub fn avec<R>(f: impl FnOnce(&Releve) -> R) -> R {
    TENU.with_borrow(|tenu| f(&tenu.releve))
}

/// Le dernier relevé, pour qui le montre encore quand un autre l'a remplacé.
pub fn releve() -> Rc<Releve> {
    TENU.with_borrow(|tenu| tenu.releve.clone())
}

/// Vrai tant qu'une recherche n'a pas donné sa dernière réponse.
pub fn cherche() -> bool {
    TENU.with_borrow(|tenu| tenu.en_cours.is_some())
}

/// Vrai si le relevé a plus d'une minute, ou vient d'une autre session.
#[cfg(test)]
fn est_vieux() -> bool {
    TENU.with_borrow(Tenu::est_vieux)
}

/// Demande un relevé, et rend son numéro ; `None` si celui qu'on a suffit : `rappel` ne sera pas appelé. Il l'est
/// une ou deux fois sinon, jamais avant le retour de cette fonction ; la dernière a [`Avis::fini`].
pub fn demander(quand: Quand, rappel: Rappel) -> Option<u64> {
    let (numero, a_lancer) = TENU.with_borrow_mut(|tenu| tenu.demander(quand, rappel))?;
    if a_lancer {
        chercher(numero);
    }
    Some(numero)
}

fn chercher(numero: u64) {
    let retour = move |reponse| {
        let quoi = || "le relevé des jeux";
        sur_la_boucle(quoi, move || accueillir(numero, reponse));
    };
    let avant = avec(Releve::clone);
    exterieur::avec(|e| e.chercher_les_jeux(avant, Arc::new(retour)));
}

fn accueillir(numero: u64, reponse: Reponse) {
    let suite = TENU.with_borrow_mut(|tenu| tenu.accueillir(numero, reponse));
    let Some(suite) = suite else {
        return;
    };
    if let Some(suivant) = suite.ensuite {
        chercher(suivant);
    }
    // Hors de tout emprunt : ils lisent le relevé, ou en demandent un autre.
    for rappel in suite.rappels {
        rappel(suite.avis);
    }
}

/// Récif s'arrête : attend la dernière écriture. Une recherche encore en cours ne répondra à personne.
pub fn lacher() {
    drop(TENU.replace(Tenu::vide()));
}

#[cfg(test)]
mod tests;
