//! Un Win+E pris par l'écoute (`crate::win_e`) : une fenêtre sur le dossier de démarrage, celle qui est prête si elle l'est.
//! Jamais la session en attente. Trop tard, il ne fait rien ici : l'Explorateur s'ouvre à la place.
//!
//! Ceux qui arrivent pendant que la fenêtre d'un autre s'ouvre la partagent (R1575) : vingt appuis ne font ni vingt
//! naissances en file, ni un Explorateur de plus.

use std::rc::Rc;

use recif_lien::choix::{DossierDAilleurs, WIN_E_OUVRE};
use slint::{Timer, TimerMode};

use super::fenetres::Fenetre;
use super::{Vie, avec_vie};
use crate::incidents::sur_la_boucle;
use crate::navigation::decrit::Depart;
use crate::win_e::{Demande, FRAICHEUR};
use crate::{journal, liaison};

/// Reçoit la fenêtre qui se voit, et les Win+E qu'elle montre.
pub type Temoin = Rc<dyn Fn(u64, &[Demande])>;

#[derive(Default)]
pub(super) struct WinE {
    groupe: Option<Groupe>,
    /// Celui de `--essai-win-e`.
    pub(super) temoin: Option<Temoin>,
}

/// Des Win+E pour une même fenêtre.
#[derive(Default)]
struct Groupe {
    demandes: Vec<Demande>,
    /// `None` : ils attendent la fin d'une naissance, et rien n'est encore pris.
    fenetre: Option<u64>,
    /// Elle a son image, ou il est trop tard pour l'attendre : créée, elle paraît d'un instant à l'autre.
    prete: bool,
    /// Celle du trop tard.
    limite: Timer,
}

/// L'utilisateur a pressé Win+E.
pub fn demander(demande: Demande) {
    avec_vie(move |vie| vie.recevoir_win_e(demande, WIN_E_OUVRE));
}

/// L'essai a fini de regarder cette fenêtre.
pub fn refermer(numero: u64) {
    avec_vie(move |vie| vie.fermer(numero));
}

impl Vie {
    pub(super) fn recevoir_win_e(&mut self, demande: Demande, conduite: DossierDAilleurs) {
        if conduite == DossierDAilleurs::Onglet && self.win_e_en_onglet(&demande) {
            return;
        }
        let groupe = self.win_e.groupe.get_or_insert_default();
        if groupe.fenetre.is_none() || demande.prendre() {
            groupe.demandes.push(demande);
        }
        self.avancer_win_e();
    }

    /// Dans la dernière fenêtre utilisée. Faux s'il lui en faut une.
    fn win_e_en_onglet(&self, demande: &Demande) -> bool {
        let derniere = self.derniere_utilisee();
        let nee = |f: &&Fenetre| Some(f.numero) == derniere && f.est_nee();
        let Some(f) = self.fenetres.iter().find(nee) else {
            return false;
        };
        if !demande.prendre() || !liaison::ouvrir_d_ailleurs(f.numero, None) {
            return false;
        }
        self.passer_devant(f);
        self.dire_win_e_montre(f.numero, std::slice::from_ref(demande));
        true
    }

    /// Ouvre la fenêtre du groupe quand son tour vient, puis la dit montrée quand elle l'est. À appeler dès qu'une
    /// naissance finit.
    pub(super) fn avancer_win_e(&mut self) {
        // Sorti d'ici le temps d'ouvrir : une fenêtre qui échoue y revient.
        let Some(mut groupe) = self.win_e.groupe.take() else {
            return;
        };
        if groupe.fenetre.is_none() {
            if self.naissance_en_cours() || !self.en_attente.is_empty() {
                self.win_e.groupe = Some(groupe);
                return;
            }
            groupe.demandes.retain(Demande::prendre);
            if groupe.demandes.is_empty() {
                journal::info("Win+E lu trop tard : laissé à l'Explorateur");
                return;
            }
            self.ouvrir_pour(&mut groupe);
        }
        let sienne = |f: &&Fenetre| f.visible && Some(f.numero) == groupe.fenetre;
        let Some(f) = self.fenetres.iter().find(sienne) else {
            groupe.demandes.iter().for_each(Demande::rendre);
            return;
        };
        // Sans la barre de titre de Récif, rien ne dirait son image.
        if f.est_nee() && (groupe.prete || f.sans_barre) {
            f.barre.ne_plus_chronometrer();
            // Une seule à temps suffit à la garder (R1642).
            if groupe.demandes.iter().all(Demande::trop_tard) {
                let numero = f.numero;
                groupe.demandes.iter().for_each(Demande::rendre);
                journal::info("Fenêtre d'un Win+E venue trop tard : fermée, l'Explorateur s'ouvre");
                self.fermer_sans_la_retenir(numero);
                return;
            }
            self.dire_win_e_montre(f.numero, &groupe.demandes);
        } else {
            self.win_e.groupe = Some(groupe);
        }
    }

    fn ouvrir_pour(&mut self, groupe: &mut Groupe) {
        let visibles = self.fenetres.iter().filter(|f| f.visible);
        let avant: Vec<u64> = visibles.map(|f| f.numero).collect();
        let depart = Depart::Demarrage;
        let debut = groupe.demandes[0].quand();
        self.ouvrir_fenetre_maintenant(depart, debut);
        let neuve = |f: &&Fenetre| f.visible && !avant.contains(&f.numero);
        let Some(f) = self.fenetres.iter().find(neuve) else {
            return;
        };
        let numero = f.numero;
        groupe.fenetre = Some(numero);
        let prete = move || avec_vie(move |vie| vie.win_e_prete(numero));
        f.barre.chronometrer_les_peintures(Box::new(move |_, _| {
            // Hors de la procédure de fenêtre.
            sur_la_boucle(|| "l'image de la fenêtre d'un Win+E", prete);
        }));
        let reste = FRAICHEUR.saturating_sub(debut.elapsed());
        groupe.limite.start(TimerMode::SingleShot, reste, prete);
    }

    /// La prochaine ouverture de Récif n'a pas à la rendre.
    fn fermer_sans_la_retenir(&mut self, numero: u64) {
        let attente = self.session_en_attente.clone();
        self.fermer(numero);
        self.session_en_attente = attente;
        self.ecrire();
    }

    /// La fenêtre `numero` a une image, ou ne peut plus l'attendre.
    pub(super) fn win_e_prete(&mut self, numero: u64) {
        if let Some(groupe) = &mut self.win_e.groupe
            && groupe.fenetre == Some(numero)
        {
            groupe.prete = true;
            self.avancer_win_e();
        }
    }

    /// Du temps a passé pour les Win+E en cours.
    #[cfg(test)]
    pub(super) fn vieillir_win_e(&mut self, duree: std::time::Duration) {
        let demandes = self.win_e.groupe.iter_mut().flat_map(|g| &mut g.demandes);
        demandes.for_each(|d| d.vieillir(duree));
    }

    fn dire_win_e_montre(&self, numero: u64, demandes: &[Demande]) {
        demandes.iter().for_each(Demande::montree);
        if let Some(temoin) = &self.win_e.temoin {
            temoin(numero, demandes);
        }
    }
}
