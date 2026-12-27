//! Ce que Windows ouvre arrive par la porte (`recif-porte.exe`) : un dossier demandé par une autre appli, la corbeille,
//! « Ce PC », Win+E de l'Explorateur. La porte attend que la fenêtre se montre, et passe sinon à l'Explorateur : une
//! demande lue trop tard ne fait rien ici.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use recif_core::chemin::meme_chemin;
use recif_core::historique::Lieu;
use recif_core::pages::IdPage;
use recif_lien::choix::{DOSSIER_D_AILLEURS, DossierDAilleurs};
use recif_sys::instance::{self, Choix, DepuisWindows, Quoi};
use recif_sys::signal::Attendu;
use slint::ComponentHandle;

use super::fenetres::{EnAttente, Fenetre};
use super::{Vie, avec_vie};
use crate::lancement::absolu;
use crate::liaison::OngletMontre;
use crate::navigation::decrit::Depart;
use crate::{journal, liaison};

/// Au-delà, un élément à choisir dans un dossier déjà montré arrive trop tard.
const CHOIX_ATTENDU: Duration = Duration::from_secs(10);

/// Ce que retient la vie de l'appli pour les demandes de la porte.
#[derive(Default)]
pub(super) struct Ailleurs {
    /// Les fenêtres, dans l'ordre où le clavier leur est venu, la dernière à la fin.
    utilisees: Vec<u64>,
    /// Les portes qui attendent une fenêtre.
    attendus: Vec<Attente>,
    /// Les dossiers montrés à l'instant : une autre appli peut encore y choisir un élément.
    montres: Vec<Montre>,
}

struct Attente {
    /// L'instant de la demande, qui n'est qu'à elle.
    debut: Instant,
    /// La fenêtre qui la montre, une fois connue.
    fenetre: Option<u64>,
    signal: Attendu,
    /// L'heure limite est là : la fenêtre se dit montrée dès qu'elle est née, peinte ou non. Une seconde s'ouvrirait
    /// sinon à côté d'elle.
    pressee: bool,
    /// Celle de l'heure limite.
    _limite: slint::Timer,
    /// Le dossier demandé, s'il s'agit d'un dossier.
    dossier: Option<PathBuf>,
    /// L'onglet où il s'ouvre. Retenu aussitôt : une fois lu, le dossier peut y prendre un autre nom que le demandé.
    onglet: Option<OngletMontre>,
}

struct Montre {
    onglet: OngletMontre,
    quand: Instant,
}

impl Ailleurs {
    /// Plus personne n'y choisira d'élément.
    fn oublier_les_vieux(&mut self) {
        self.montres.retain(|m| m.quand.elapsed() < CHOIX_ATTENDU);
    }

    #[cfg(test)]
    pub(super) fn attentes(&self) -> usize {
        self.attendus.len()
    }

    #[cfg(test)]
    pub(super) fn montres(&self) -> usize {
        self.montres.len()
    }

    /// Les choix attendus ne le sont plus (essais).
    #[cfg(test)]
    pub(super) fn vieillir_les_montres(&mut self) {
        for montre in &mut self.montres {
            montre.quand -= CHOIX_ATTENDU;
        }
    }
}

impl Attente {
    /// Elle se montre dans la fenêtre `numero`.
    fn dans(&mut self, numero: u64) {
        self.fenetre = Some(numero);
        self.onglet = liaison::onglet_montre(numero).filter(|onglet| {
            let dossier = self.dossier.as_ref();
            dossier.is_some_and(|d| meme_chemin(&onglet.dossier, d))
        });
    }
}

/// La fenêtre `numero` a pris le clavier.
pub(super) fn activee(numero: u64) {
    avec_vie(move |vie| {
        let vivante = |n: &u64| vie.fenetres.iter().any(|f| f.numero == *n);
        vie.ailleurs
            .utilisees
            .retain(|n| *n != numero && vivante(n));
        vie.ailleurs.utilisees.push(numero);
    });
}

impl Vie {
    /// Montre ce que la porte demande, et le lui dit ; rien si elle n'attend plus.
    pub(super) fn montrer_depuis_windows(&mut self, demande: DepuisWindows, debut: Instant) {
        self.montrer_d_ailleurs(demande, debut, DOSSIER_D_AILLEURS);
    }

    /// Dans une fenêtre qui se voit, tout de suite ; s'il en faut une neuve, à son tour.
    pub(super) fn montrer_d_ailleurs(
        &mut self,
        demande: DepuisWindows,
        debut: Instant,
        conduite: DossierDAilleurs,
    ) {
        self.montrer_ou_attendre(demande, debut, conduite, self.une_fenetre_attendrait());
    }

    /// Son tour est venu.
    pub(super) fn montrer_d_ailleurs_maintenant(
        &mut self,
        demande: DepuisWindows,
        debut: Instant,
        conduite: DossierDAilleurs,
    ) {
        self.montrer_ou_attendre(demande, debut, conduite, false);
    }

    /// `attendre` : s'il faut une fenêtre neuve, la demande va dans la file, telle quelle.
    fn montrer_ou_attendre(
        &mut self,
        demande: DepuisWindows,
        debut: Instant,
        conduite: DossierDAilleurs,
        attendre: bool,
    ) {
        let Some(signal) = demande.attendue() else {
            journal::info("Demande de Windows lue trop tard : laissée à l'Explorateur");
            return;
        };
        let lieu = match &demande.quoi {
            Quoi::Dossier(unites) => {
                let chemin = instance::chemin_des_unites(unites);
                // Relatif, il se lirait depuis le dossier de l'instance. La porte n'en envoie pas.
                let Some(chemin) = absolu(chemin.as_os_str()).filter(|_| chemin.is_absolute())
                else {
                    journal::avertissement("Demande de Windows refusée : son chemin est relatif");
                    return;
                };
                Some(Lieu::sur(chemin))
            }
            Quoi::Corbeille => Some(Lieu::page(IdPage::corbeille())),
            Quoi::Depart => None,
        };
        let sien = lieu.as_ref().filter(|lieu| lieu.page.is_none());
        let dossier = sien.map(|lieu| lieu.chemin.clone());
        let onglet = conduite == DossierDAilleurs::Onglet;
        let fenetre = onglet
            .then(|| self.derniere_utilisee())
            .flatten()
            // Une boîte, ou un nom refusé, l'y empêche : une autre fenêtre s'ouvre.
            .filter(|numero| liaison::ouvrir_d_ailleurs(*numero, lieu.clone()));
        if fenetre.is_none() && attendre {
            self.attendre_une_naissance(EnAttente::Windows(demande, debut, conduite));
            return;
        }
        let limite = slint::Timer::default();
        limite.start(slint::TimerMode::SingleShot, demande.reste(), move || {
            avec_vie(move |vie| vie.presser(debut));
        });
        let mut attente = Attente {
            debut,
            fenetre: None,
            signal,
            pressee: false,
            _limite: limite,
            dossier,
            onglet: None,
        };
        if let Some(numero) = fenetre {
            attente.dans(numero);
        }
        self.ailleurs.attendus.push(attente);
        if fenetre.is_none() {
            let depart = match lieu {
                Some(Lieu {
                    page: Some(page), ..
                }) => Depart::page(page),
                Some(lieu) => Depart::Dossier(lieu.chemin),
                None => Depart::Demarrage,
            };
            self.ouvrir_fenetre_maintenant(depart, debut);
        } else if let Some(f) = self.fenetres.iter().find(|f| Some(f.numero) == fenetre) {
            self.passer_devant(f);
        }
        self.dire_les_montrees();
    }

    /// Choisit l'élément que nomme une autre appli, et dit à la porte s'il se choisit : sinon, elle redemande le dossier.
    pub(super) fn choisir_d_ailleurs(&mut self, choix: &Choix) {
        if let Some(verdict) = choix.attendu() {
            verdict.rendre(self.choisir_s_il_se_montre(choix).is_some());
        }
    }

    /// Dans le dernier onglet ouvert pour ce dossier. `None` si l'on y a changé de dossier ou d'onglet, si l'on y a choisi
    /// soi-même depuis, si sa fenêtre est réduite, ou s'il arrive trop tard.
    fn choisir_s_il_se_montre(&mut self, choix: &Choix) -> Option<()> {
        let (dossier, nom) = choix.lire()?;
        // Comme celui de la demande, auquel il se compare.
        let dossier = absolu(dossier.as_os_str())?;
        self.ailleurs.oublier_les_vieux();
        let montres = &mut self.ailleurs.montres;
        let rang = montres
            .iter()
            .rposition(|montre| meme_chemin(&montre.onglet.dossier, &dossier))?;
        let montre = montres.remove(rang);
        let sienne = |f: &&Fenetre| f.numero == montre.onglet.fenetre && f.visible;
        let f = self.fenetres.iter().find(sienne)?;
        if f.ui.window().is_minimized() {
            return None;
        }
        liaison::choisir_d_ailleurs(&montre.onglet, nom, montre.quand).then(|| {
            self.passer_devant(f);
        })
    }

    /// La dernière fenêtre utilisée parmi celles qui se voient.
    pub(super) fn derniere_utilisee(&self) -> Option<u64> {
        let montrees = || self.fenetres.iter().filter(|f| f.visible);
        let utilisees = self.ailleurs.utilisees.iter().rev().copied();
        utilisees
            .into_iter()
            .find(|numero| montrees().any(|f| f.numero == *numero))
            .or_else(|| montrees().last().map(|f| f.numero))
    }

    /// La fenêtre `numero` a sa première image depuis qu'elle se montre.
    pub(super) fn peinte(&mut self, numero: u64) {
        self.mettre_devant_les_nees();
        if let Some(f) = self.fenetres.iter_mut().find(|f| f.numero == numero) {
            f.peinte = true;
            f.a_mettre_devant.set(false);
        }
        self.dire_les_montrees();
    }

    /// La porte de `debut` n'attendra bientôt plus.
    fn presser(&mut self, debut: Instant) {
        for attente in &mut self.ailleurs.attendus {
            attente.pressee |= attente.debut == debut;
        }
        self.dire_les_montrees();
    }

    /// La fenêtre `numero` montre la demande de `debut`.
    pub(super) fn montre_la_demande(&mut self, numero: u64, debut: Instant) {
        for attente in &mut self.ailleurs.attendus {
            if attente.debut == debut {
                attente.dans(numero);
            }
        }
        self.dire_les_montrees();
    }

    /// Lève les signaux des fenêtres montrées, et oublie ceux dont la fenêtre n'est plus là, ou n'a pas pu s'ouvrir.
    pub(super) fn dire_les_montrees(&mut self) {
        self.ailleurs.oublier_les_vieux();
        for attente in std::mem::take(&mut self.ailleurs.attendus) {
            let sienne = |f: &&Fenetre| f.visible && Some(f.numero) == attente.fenetre;
            let Some(f) = self.fenetres.iter().find(sienne) else {
                continue;
            };
            if f.est_nee() && (f.peinte || attente.pressee) {
                // Avant le signal : la porte peut demander le choix aussitôt.
                let quand = Instant::now();
                let montre = attente.onglet.map(|onglet| Montre { onglet, quand });
                self.ailleurs.montres.extend(montre);
                attente.signal.lever();
            } else {
                self.ailleurs.attendus.push(attente);
            }
        }
    }
}
