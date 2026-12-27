//! Ce que la fin d'une opération change à celles qui ne sont pas parties. Demandées avant cette fin,
//! elles parlent des éléments d'alors :
//! - un renommage ou un déplacement les emmène avec lui (R675, `suivi.rs`), sauf une suppression, qui ne
//!   suit qu'un renommage ;
//! - une suppression est abandonnée, sauf si l'opération a tout fait et n'a rien mis dans ses cibles
//!   (R685 ; que ses cibles soient encore les mêmes se voit au départ, `Options::temoins`). Chez un hôte distant, qui n'a pas
//!   de corbeille, un envoi qui remplace l'est aussi ;
//! - un déplacement ne refait pas celui qui vient de tout faire (R679, R689).

use std::rc::Rc;
use std::sync::Arc;

use recif_core::distant::{DemandeDistante, LieuDistant};
use recif_sys::operations::{Bilan, Demande, departs};

use super::avis::{
    ANCIEN_A_VERIFIER, DU_NOUVEAU, ENVOI_DU_NOUVEAU, ENVOI_PAS_TOUT_FAIT, PAS_TOUT_FAIT,
    libelle_en_cours,
};
use super::depart::sont_liees;
use super::passage::{Effet, Passage};
use super::preparation::touchent;
use super::{Chantier, Nature, Operation, SansEffet, Suite};
use crate::ailleurs::meme_hote::est_le_meme;

/// Pourquoi une opération qui efface ne suit pas celle qu'elle attendait (R685).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refus {
    PasToutFait,
    DuNouveau,
}

impl Refus {
    /// L'avis de `retenue`, une suppression ou un envoi qui remplace.
    pub fn dit(self, retenue: &Operation) -> &'static str {
        let suppression = matches!(
            retenue.nature,
            Nature::Suppression { .. } | Nature::Corbeille
        );
        match (self, suppression) {
            (Self::PasToutFait, true) => PAS_TOUT_FAIT,
            (Self::PasToutFait, false) => ENVOI_PAS_TOUT_FAIT,
            (Self::DuNouveau, true) => DU_NOUVEAU,
            (Self::DuNouveau, false) => ENVOI_DU_NOUVEAU,
        }
    }
}

impl Chantier {
    /// `finie`, déjà retirée, vient de finir sur `bilan` : ce que cela change à celles qui attendent,
    /// et ce qu'il faut en dire des archives qui attendent une réponse.
    pub(super) fn transmettre(&mut self, finie: &Operation, bilan: &Bilan) -> Vec<Suite> {
        let attendent = self.operations.iter().any(|o| !o.partie);
        if !attendent
            && self.reservees.is_empty()
            && self.lectures.is_empty()
            && self.en_suspens.is_empty()
        {
            return Vec::new();
        }
        self.retenir_les_envois(finie, bilan);
        let passage = Rc::new(Passage::de(finie, bilan));
        if passage.a_tout_fait() {
            let crees = bilan.distant.as_ref().map_or(&[][..], |fait| &fait.crees);
            self.abandonner_celles_qui_ont_recu(finie.id, &passage, crees);
            self.noter_les_nouveaux(finie.id, crees);
            self.ne_pas_redeplacer(finie.id, &passage);
        } else {
            self.abandonner_les_suppressions(finie.id);
        }
        self.noter_dans_les_lectures(finie.id, &passage);
        self.suivre_les_deplacements(&passage);
        self.suivre_les_questions(&passage)
    }

    /// Après un remplacement dont rien ne dit s'il est fait, ce qui écrirait chez le même hôte ne part pas seul : il effacerait la
    /// copie provisoire, peut-être la seule bonne là-bas.
    fn retenir_les_envois(&mut self, finie: &Operation, bilan: &Bilan) {
        if !(bilan.distant.as_ref()).is_some_and(|fait| fait.ancien_en_doute) {
            return;
        }
        let Some(hote) = finie.demande.hote() else {
            return;
        };
        let operations = self.operations.iter().chain(&self.reservees);
        let ecrivent = operations.filter(|o| {
            let ecrit = matches!(
                &*o.demande,
                Demande::Distante(DemandeDistante::Envoyer { .. } | DemandeDistante::Creer { .. })
            );
            ecrit && !o.partie && (o.demande.hote()).is_some_and(|sien| est_le_meme(sien, hote))
        });
        for id in ecrivent.map(|o| o.id).collect::<Vec<_>>() {
            self.renoncer(id, SansEffet::Abandonnee(ANCIEN_A_VERIFIER));
        }
    }

    /// Le collage ou la relecture `id`, déjà retiré, ne se fait pas : rien de ce qui comptait dessus ne s'efface.
    pub(super) fn refuser_la_lecture(&mut self, id: u64) {
        self.abandonner_les_suppressions(id);
        self.noter_dans_les_lectures(id, &Rc::new(Passage::refus()));
        self.liberer_les_suivantes(id);
    }

    /// Les lectures demandées après `finie` apprendront sa fin en finissant.
    pub(super) fn noter_dans_les_lectures(&mut self, finie: u64, passage: &Rc<Passage>) {
        for lecture in self.lectures.iter_mut().filter(|l| l.id > finie) {
            lecture.passages.push(Rc::clone(passage));
        }
    }

    /// Les suppressions qui attendaient `finie` (une opération, une lecture ou une relecture) ne se font
    /// pas : elle n'a pas abouti.
    pub(super) fn abandonner_les_suppressions(&mut self, finie: u64) {
        self.abandonner(Refus::PasToutFait, |o| o.attend(finie));
    }

    /// Celles qui attendaient `finie` et dont une cible, ou un élément dessous, vient d'être créé ou
    /// remplacé.
    fn abandonner_celles_qui_ont_recu(
        &mut self,
        finie: u64,
        passage: &Passage,
        crees: &[LieuDistant],
    ) {
        self.abandonner(Refus::DuNouveau, |operation| {
            let cibles = operation.cibles().unwrap_or_default();
            operation.attend(finie)
                && (passage.a_mis_du_nouveau(&operation.demande, cibles)
                    || touchent(crees, &operation.perdus_la_bas()))
        });
    }

    /// De celles qui effacent, ici ou chez un hôte.
    fn abandonner(&mut self, refus: Refus, laquelle: impl Fn(&Operation) -> bool) {
        let mut abandons = Vec::new();
        let operations = self.operations.iter_mut().chain(&mut self.reservees);
        for operation in operations.filter(|o| laquelle(o)) {
            if operation.cibles().is_some() || !operation.perdus_la_bas().is_empty() {
                abandons.push((operation.id, refus.dit(operation)));
            } else if refus == Refus::PasToutFait {
                operation.retenir_le_refus(refus);
            }
        }
        for (id, raison) in abandons {
            self.renoncer(id, SansEffet::Abandonnee(raison));
        }
    }

    /// Après une opération qui a tout fait, les éléments qu'elle vient de déplacer quittent les
    /// déplacements identiques qui attendaient `finie` : ils sont déjà là où ceux-ci les envoyaient
    /// (F8 deux fois de suite). Pas si une autre, avant eux, doit les en faire repartir.
    fn ne_pas_redeplacer(&mut self, finie: u64, passage: &Passage) {
        let repartent = (self.operations.iter())
            .find(|o| o.attend(finie) && passage.repart_avec(&departs(&o.demande)))
            .map_or(u64::MAX, |o| o.id);
        let mut sans_objet = Vec::new();
        let attendaient = self.operations.iter_mut();
        for operation in attendaient.filter(|o| o.attend(finie) && o.id < repartent) {
            let demande = Arc::make_mut(&mut operation.demande);
            let Demande::Deplacer { sources, dossier } = demande else {
                continue;
            };
            let nombre = sources.len();
            passage.retirer_les_arrives(sources, dossier);
            if sources.is_empty() {
                sans_objet.push(operation.id);
            } else if sources.len() < nombre {
                operation.libelle = libelle_en_cours(&operation.nature, &operation.demande);
            }
        }
        for id in sans_objet {
            self.renoncer(id, SansEffet::DejaFait);
        }
    }

    /// Tout ce qui n'est pas parti a été demandé avant la fin de l'opération : ses chemins la suivent, et ce
    /// qui vise désormais le même élément se suit aussi. Celles dont un nom a changé de main s'abandonnent.
    fn suivre_les_deplacements(&mut self, passage: &Passage) {
        let mut suivent = Vec::new();
        let mut abandons = Vec::new();
        let operations = self.operations.iter_mut().chain(&mut self.reservees);
        for operation in operations.filter(|o| !o.partie) {
            match passage.changer(
                Arc::make_mut(&mut operation.demande),
                &mut operation.memoire,
            ) {
                Effet::Aucun => {}
                Effet::Suivie => {
                    if operation.preparation.is_none() {
                        operation.libelle = libelle_en_cours(&operation.nature, &operation.demande);
                    }
                    suivent.push(operation.id);
                }
                Effet::Abandon(raison) => abandons.push((operation.id, raison)),
            }
        }
        for (id, raison) in abandons {
            self.renoncer(id, SansEffet::Abandonnee(raison));
        }
        if suivent.is_empty() {
            return;
        }
        for rang in 1..self.operations.len() {
            let (avant, reste) = self.operations.split_at_mut(rang);
            let operation = &mut reste[0];
            // Partie, arrêtée ou prête, elle n'attend personne.
            if !operation.est_retenue() {
                continue;
            }
            let id = operation.id;
            let gardees = (self.reservees.iter()).filter(|o| o.tient_sa_place() && o.id < id);
            relier(operation, avant.iter().chain(gardees), &suivent);
        }
        for reservee in self.reservees.iter_mut().filter(|o| o.sans_effet.is_none()) {
            let (id, tient) = (reservee.id, reservee.tient_sa_place());
            let avant = self.operations.iter().filter(|o| !tient || o.id < id);
            relier(reservee, avant, &suivent);
        }
    }
}

/// `operation` attend aussi celles d'`avant` qui lui sont liées depuis que les chemins de celles de
/// `suivent` ont changé.
fn relier<'a>(
    operation: &mut Operation,
    avant: impl IntoIterator<Item = &'a Operation>,
    suivent: &[u64],
) {
    for autre in avant {
        let change = suivent.contains(&operation.id) || suivent.contains(&autre.id);
        if change && !operation.attend(autre.id) && sont_liees(&autre.demande, &operation.demande) {
            operation.apres.push(autre.id);
        }
    }
}
