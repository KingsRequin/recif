//! La session (conception, 6.8) : les fenêtres que Récif rouvre quand on l'ouvre sans chemin (R627).
//!
//! Ce qui s'écrit est toujours, dans cet ordre, l'attente, les fenêtres qui attendent de naître et
//! celles qui se voient (R628). Une fenêtre cachée n'en est pas : avant de cacher la dernière, ou
//! toutes (`--quit`), on les range dans l'attente. Une fenêtre qui n'a pas pu naître y revient.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use recif_core::etat::Etat;
use recif_core::noms_suivis::Deplacements;
use recif_core::place::{PlaceRetenue, retenir};
use recif_core::session::{FenetreRetenue, Session};
use recif_sys::place;

use super::fenetres::{EnAttente, Fenetre};
use super::placement::place_dans_la_session;
use super::{VIE, Vie, avec_vie};
use crate::ailleurs;
use crate::apercu::{hotes, mpv};
use crate::incidents::signaler;
use crate::journal;
use crate::liaison;
use crate::navigation::chemin_demande;
use crate::navigation::decrit::{Depart, FenetreDecrite};
use crate::{etiquettes, jeux, pages, recents, reglages, vues};

/// Un changement s'écrit au plus tard après ce délai, avec ceux qui l'ont suivi : c'est tout ce qu'un
/// plantage peut perdre (R630).
const ATTENTE_ECRITURE: Duration = Duration::from_secs(2);
/// Un affichage réglé s'écrit ce délai après le dernier réglage : une suite de réglages (la taille des
/// miniatures) ne s'écrit qu'une fois.
const ATTENTE_VUES: Duration = Duration::from_millis(500);
/// L'attente de l'écriture de l'état et des pages quand la session de Windows se ferme : au-delà, Windows
/// peut juger l'appli bloquée.
const ATTENTE_FIN_DE_SESSION: Duration = Duration::from_secs(2);
/// Ce qui reste aux pages quand l'état a pris toute l'attente : elles s'écrivaient pendant ce temps, leur
/// écrivain n'a plus qu'à répondre.
const REPONSE_DES_PAGES: Duration = Duration::from_millis(200);

/// Une session rouverte depuis ce temps n'a pas fait planter Récif.
const EPREUVE: Duration = Duration::from_secs(10);
const AVIS_SESSION: &str =
    "Récif s'était arrêté en rouvrant ses fenêtres. L'ouvrir encore une fois les rend.";

/// Retire de l'état lu la session à rouvrir ; les essais n'en ont pas. Le repère de la réouverture
/// ne vaut que pour elle.
pub(super) fn attente_de(etat: &mut Etat, instance: bool) -> Session {
    if !instance {
        etat.session = None;
    }
    let session = etat.session.clone().unwrap_or_default();
    etat.reouverture &= !session.est_vide();
    session
}

impl Vie {
    /// La prochaine fenêtre montrée dira `texte`, après ce qu'elle a déjà à dire.
    pub(super) fn dire_a_la_prochaine(&mut self, texte: &str) {
        let avant = self.avis_a_dire.take().unwrap_or_default();
        self.avis_a_dire = Some(liaison::a_la_suite(&avant, texte));
    }

    /// Récif est ouvert : sur `chemin`, dans une fenêtre qui ne montre que lui, ou sans chemin, sur
    /// les fenêtres de la session en attente, la dernière devant ; sans elles, sur le dossier de
    /// démarrage. Un chemin relatif, refusé, vaut « sans chemin ».
    ///
    /// Une session dont la réouverture a arrêté Récif net ne revient qu'à la seconde demande : la
    /// première ouvre le dossier de démarrage, et un avis le dit. Sinon, un dossier qui le ferait
    /// planter l'empêcherait de jamais se rouvrir.
    pub(super) fn ouvrir(&mut self, chemin: Option<PathBuf>, debut: Instant) {
        let chemin = chemin_demande(chemin);
        if chemin.is_some() || self.session_en_attente.est_vide() {
            let depart = chemin.map_or(Depart::Demarrage, Depart::Dossier);
            self.ouvrir_fenetre(depart, debut);
            return;
        }
        if std::mem::take(&mut self.session_suspecte) {
            journal::avertissement(format_args!(
                "Récif s'était arrêté net en rouvrant sa session : elle attend la prochaine ouverture"
            ));
            self.etat.reouverture = false;
            self.dire_a_la_prochaine(AVIS_SESSION);
            self.ouvrir_fenetre(Depart::Demarrage, debut);
            return;
        }
        // Écrit pendant que la session est encore entière en attente.
        self.etat.reouverture = true;
        self.ecrire();
        self.epreuve
            .start(slint::TimerMode::SingleShot, EPREUVE, || {
                avec_vie(|vie| {
                    vie.finir_l_epreuve();
                    vie.ecrire();
                });
            });
        let session = std::mem::take(&mut self.session_en_attente);
        journal::info(format_args!(
            "Session retrouvée : {} fenêtre(s)",
            session.fenetres.len()
        ));
        let (ecrans, courant) = (place::ecrans(), place::ecran_courant());
        for retenue in session.fenetres {
            let places = &self.etat.places;
            let place = place_dans_la_session(&retenue, places, &ecrans, courant.as_ref());
            let decrite = FenetreDecrite::depuis(&retenue, place);
            self.ouvrir_fenetre(Depart::Fenetre(decrite), debut);
        }
    }

    /// Récif a survécu à la réouverture, ou on l'arrête : ce ne sera pas un plantage. Une session
    /// encore suspecte le reste.
    fn finir_l_epreuve(&mut self) {
        self.epreuve.stop();
        self.etat.reouverture = self.session_suspecte;
    }

    /// `fenetre` se rouvrira avec la session, après celles qui attendent déjà.
    pub(super) fn mettre_en_attente(&mut self, fenetre: FenetreRetenue) {
        if !self.retient_la_session {
            return;
        }
        self.session_en_attente.fenetres.push(fenetre);
        self.session_en_attente = std::mem::take(&mut self.session_en_attente).nettoyer();
    }

    /// Tout ce qui se rouvrirait si Récif s'arrêtait maintenant ; `None` s'il n'y a rien.
    pub(super) fn decrire_la_session(&self) -> Option<Session> {
        if !self.retient_la_session {
            return None;
        }
        let attente = self.session_en_attente.fenetres.iter().cloned();
        let en_file = self.en_attente.iter().filter_map(EnAttente::retenue);
        let montrees = self.fenetres.iter().filter(|f| f.visible);
        let session = Session {
            fenetres: (attente.chain(en_file))
                .chain(montrees.map(Fenetre::decrire))
                .collect(),
        };
        Some(session.nettoyer()).filter(|session| !session.est_vide())
    }

    /// Remet à l'écrivain l'état, avec la session et les affichages d'à présent : il ne l'écrit que
    /// s'il diffère du fichier.
    pub(super) fn ecrire(&mut self) {
        self.minuterie_vues.stop();
        self.etat.session = self.decrire_la_session();
        self.etat.vues = vues::avec_retenues(|vues| vues.clone());
        self.ecrivain.ecrire(&self.etat);
    }

    /// Une fenêtre a changé ce que la session en retient. Une écriture déjà prévue n'est pas
    /// repoussée : des changements qui se suivent ne la retarderaient pas sans fin.
    pub(super) fn session_changee(&mut self) {
        if self.retient_la_session && !self.minuterie_session.running() {
            self.minuterie_session
                .start(slint::TimerMode::SingleShot, ATTENTE_ECRITURE, || {
                    avec_vie(Vie::ecrire);
                });
        }
    }

    /// L'affichage que retient un dossier a changé : écrit [`ATTENTE_VUES`] après le dernier
    /// changement, ou avec l'état si autre chose l'écrit avant.
    pub(super) fn vues_changees(&mut self) {
        self.minuterie_vues
            .start(slint::TimerMode::SingleShot, ATTENTE_VUES, || {
                avec_vie(Vie::ecrire);
            });
    }

    /// Récif a renommé ou déplacé des éléments : ce qui attend de se rouvrir ou de naître suit, comme
    /// les onglets des fenêtres ouvertes (R723).
    pub(super) fn chemins_deplaces(&mut self, suivis: &Deplacements) {
        let mut change = self.session_en_attente.chemins_deplaces(suivis);
        for attente in &mut self.en_attente {
            // Un dossier que Windows demande n'attend que le temps d'une naissance.
            if let EnAttente::Fenetre(depart, _) = attente {
                change |= depart.chemins_deplaces(suivis);
            }
        }
        if change {
            self.session_changee();
        }
    }

    /// Avant de cacher toutes les fenêtres : elles rejoignent l'attente, avec celles qui ne sont pas
    /// encore nées. Ce qui s'écrira ensuite, l'arrêt raté ou non, sera la même session.
    pub(super) fn ranger_la_session(&mut self) {
        self.session_en_attente = self.decrire_la_session().unwrap_or_default();
        self.en_attente.clear();
        self.garde_naissance.stop();
        self.finir_l_epreuve();
        self.ecrire();
        self.minuterie_session.stop();
    }

    /// La fenêtre `numero` a bougé : la place de son écran.
    pub(super) fn deplacee(&mut self, numero: u64) {
        self.retenir_les_places(|f| f.numero == numero);
        self.ecrire();
    }

    /// Retient, pour son écran, la place de chaque fenêtre montrée que veut `laquelle`. L'appelant
    /// écrit ensuite, une seule fois.
    pub(super) fn retenir_les_places(&mut self, laquelle: impl Fn(&Fenetre) -> bool) {
        let voulues = self.fenetres.iter().filter(|f| f.visible && laquelle(f));
        for h in voulues.filter_map(Fenetre::hwnd) {
            if let (Some(pose), Some(ecran)) = (place::lire_place(h), place::ecran_de(h)) {
                retenir(&mut self.etat.places, &ecran, &pose);
            }
        }
    }

    /// Voir `vie::fin_de_session` : chaque fenêtre reçoit `WM_ENDSESSION`, une seule fois suffit.
    /// L'état est écrit avant de rendre la main, dans la limite de [`ATTENTE_FIN_DE_SESSION`].
    pub(super) fn retenir_avant_la_fin_de_session(&mut self) {
        if std::mem::replace(&mut self.session_finie, true) {
            return;
        }
        self.retenir_les_places(|_| true);
        self.finir_l_epreuve();
        self.ecrire();
        if self.ecrivain.vider(ATTENTE_FIN_DE_SESSION) {
            journal::info("Fin de la session : fenêtres et places retenues");
        } else {
            signaler("Fin de la session : l'état n'a pas pu être écrit à temps");
        }
    }
}

/// La session se ferme, `debut` l'a vu commencer : les pages sont écrites, et les aperçus d'ailleurs effacés, avant de rendre la main, dans ce qui
/// reste de [`ATTENTE_FIN_DE_SESSION`]. Une seule fois, comme
/// [`Vie::retenir_avant_la_fin_de_session`] ; hors de la vie, qui peut être prise.
pub(super) fn retenir_les_pages(debut: Instant) {
    thread_local! {
        static FAIT: Cell<bool> = const { Cell::new(false) };
    }
    if FAIT.replace(true) {
        return;
    }
    let reste = ATTENTE_FIN_DE_SESSION.saturating_sub(debut.elapsed());
    if !pages::vider(reste.max(REPONSE_DES_PAGES)) {
        signaler("Fin de la session : les pages n'ont pas pu être écrites à temps");
    }
    let reste = ATTENTE_FIN_DE_SESSION.saturating_sub(debut.elapsed());
    if !reglages::vider(reste.max(REPONSE_DES_PAGES)) {
        signaler("Fin de la session : les réglages n'ont pas pu être écrits à temps");
    }
    let reste = ATTENTE_FIN_DE_SESSION.saturating_sub(debut.elapsed());
    if !etiquettes::vider(reste.max(REPONSE_DES_PAGES)) {
        signaler("Fin de la session : les étiquettes n'ont pas pu être écrites à temps");
    }
    let reste = ATTENTE_FIN_DE_SESSION.saturating_sub(debut.elapsed());
    if !recents::vider(reste.max(REPONSE_DES_PAGES)) {
        signaler("Fin de la session : l'historique n'a pas pu être écrit à temps");
    }
    ailleurs::finir();
}

/// Récif s'arrête. mpv et Office lâchent les fenêtres enfants où ils dessinent ; les fenêtres partent, puis les écrivains
/// écrivent le dernier état, les dernières pages, les derniers réglages et le dernier relevé des jeux.
pub(super) fn tout_lacher() {
    mpv::lacher();
    hotes::lacher();
    let vie = VIE.with(|v| v.borrow_mut().take());
    drop(vie);
    ailleurs::finir();
    pages::lacher();
    reglages::lacher();
    etiquettes::lacher();
    recents::lacher();
    jeux::lacher();
}

impl Fenetre {
    /// Ce que la session retient de cette fenêtre montrée. Sa liaison travaille, ou elle est réduite :
    /// ce qu'on en savait.
    pub(super) fn decrire(&self) -> FenetreRetenue {
        let mut connue = self.connue.borrow_mut();
        if let Some(retenue) = liaison::retenue(self.numero) {
            *connue = FenetreRetenue {
                place: connue.place.take(),
                ..retenue
            };
        }
        if let Some(h) = self.hwnd()
            && let (Some(pose), Some(ecran)) = (place::lire_place(h), place::ecran_de(h))
        {
            connue.place = Some(PlaceRetenue::de(&ecran, &pose));
        }
        connue.clone()
    }
}
