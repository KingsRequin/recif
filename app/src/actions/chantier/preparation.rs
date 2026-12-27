//! Un geste vers un lieu distant garde sa place dès qu'il est fait, pendant que ses questions se cherchent et se posent : ce qui est
//! demandé après lui au même hôte l'attend, ce qui finit d'ici là le juge (R685, R725), et la barre d'état le montre, avec
//! « Arrêter ». Il est parmi les réservées (`reserve.rs`). Une suppression, elle, ne retient personne : elle prend sa place à la
//! réponse de sa boîte, comme celle de ce PC.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use recif_core::annulation::Inverse;
use recif_core::apercu::Jeton;
use recif_core::distant::{DemandeDistante, Hote, LieuDistant, SiPris};
use recif_core::format::elements;
use recif_sys::operations::Demande;

use super::avis::libelle_en_cours;
use super::chaine::Refus;
use super::passage::Passage;
use super::relecture::{nature_de, retirer};
use super::{
    AvisDeManque, Chantier, FinDeDepot, Nature, Nouvelle, Operation, Origine, SansEffet, Suite,
    avis_des_disparus,
};
use crate::ailleurs::meme_hote::est_le_meme;

const TOUT_REPRIS: &str = "Rien n'a été copié : l'autre appli a retiré ses fichiers.";

/// Ce qu'un envoi garde du glisser dont il est né.
#[derive(Debug, Default)]
pub struct DuGlisser {
    /// Ce que la source, qui garde ses fichiers jusque-là, apprend à la fin.
    pub fin: Option<FinDeDepot>,
    /// Ses fichiers sont à un autre programme, qui peut les reprendre s'il n'attend pas.
    pub d_ailleurs: bool,
}

/// Ce qu'une opération qui se prépare a de plus que les autres réservées.
#[derive(Debug, Default)]
pub(super) struct Preparation {
    /// Ce qui est demandé après elle l'attend.
    pub tient_sa_place: bool,
    /// Une boîte ouverte attend sa réponse : la barre d'état n'a rien de plus à en dire.
    en_question: bool,
    /// Pourquoi un envoi, s'il efface là-bas les fichiers dont le nom est pris, ne part pas.
    refus_de_remplacer: Option<Refus>,
    /// Ce qui est apparu chez l'hôte depuis que la question a cité les noms pris.
    nouveaux: Vec<LieuDistant>,
    /// Voir [`DuGlisser::d_ailleurs`].
    d_ailleurs: bool,
}

impl Operation {
    /// Ce qu'elle effacera chez un hôte, d'où rien ne revient.
    pub(super) fn perdus_la_bas(&self) -> Vec<LieuDistant> {
        let Demande::Distante(demande) = &*self.demande else {
            return Vec::new();
        };
        let (dans, noms) = match demande {
            DemandeDistante::Supprimer { de, noms, .. } => (de, noms),
            DemandeDistante::Envoyer {
                vers,
                si_pris: SiPris::Remplacer,
                cites,
                ..
            } => (vers, cites),
            _ => return Vec::new(),
        };
        noms.iter().map(|nom| dans.joindre(nom)).collect()
    }

    pub(super) fn tient_sa_place(&self) -> bool {
        (self.preparation.as_ref()).is_some_and(|preparation| preparation.tient_sa_place)
    }

    /// Vrai si la barre d'état la montre pendant qu'elle se prépare.
    pub(super) fn se_prepare_sous_les_yeux(&self) -> bool {
        (self.preparation.as_ref()).is_some_and(|preparation| !preparation.en_question)
    }

    fn est_un_envoi(&self) -> bool {
        matches!(
            &*self.demande,
            Demande::Distante(DemandeDistante::Envoyer { .. })
        )
    }

    /// L'opération qu'elle attendait la refuse, pour cette raison. Un envoi qui se prépare ne le sera que s'il remplace.
    pub(super) fn retenir_le_refus(&mut self, refus: Refus) -> bool {
        let envoi = self.est_un_envoi();
        match &mut self.preparation {
            Some(preparation) if envoi => {
                preparation.refus_de_remplacer.get_or_insert(refus);
                true
            }
            _ => false,
        }
    }
}

impl Chantier {
    /// Garde la place de `demande`, telle qu'on la connaît au geste : son numéro, et de quoi arrêter ce qui se cherche pour elle.
    pub fn garder_la_place(
        &mut self,
        origine: impl Into<Origine>,
        demande: DemandeDistante,
        glisser: DuGlisser,
    ) -> (u64, Jeton) {
        let id = self.numeroter();
        let tient_sa_place = !matches!(demande, DemandeDistante::Supprimer { .. });
        let demande = Demande::Distante(demande);
        let mut nature = nature_de(&demande);
        if let Nature::Transfert { fin, .. } = &mut nature {
            *fin = glisser.fin;
        }
        let mut gardee = Operation::nouvelle(id, origine.into(), demande, nature, Instant::now());
        gardee.libelle = match tient_sa_place {
            true => format!("Préparation de la copie de {}", elements(nombre(&gardee))),
            false => "Compte de ce qui partirait".to_owned(),
        };
        gardee.preparation = Some(Preparation {
            tient_sa_place,
            d_ailleurs: glisser.d_ailleurs,
            ..Preparation::default()
        });
        gardee.apres = self.celles_a_attendre(&gardee);
        let jeton = gardee.annulation.jeton();
        self.reservees.push(gardee);
        (id, jeton)
    }

    /// Les hôtes à qui une opération parle : en cours, en attente, ou qui se prépare.
    pub fn hotes_occupes(&self) -> HashSet<Hote> {
        let operations = self.operations.iter().chain(&self.reservees);
        let hotes = operations.filter_map(|operation| match &*operation.demande {
            Demande::Distante(demande) => Some(demande.hote().clone()),
            Demande::Inverse(Inverse::RenommageDistant { paires }) => {
                paires.first().map(|(avant, _)| avant.hote.clone())
            }
            _ => None,
        });
        hotes.collect()
    }

    fn gardee(&mut self, id: u64) -> Option<&mut Operation> {
        (self.reservees.iter_mut()).find(|o| o.id == id && o.preparation.is_some())
    }

    /// Vrai si `id` garde encore sa place.
    pub fn se_prepare(&mut self, id: u64) -> bool {
        self.gardee(id).is_some()
    }

    /// Ce qui a fini depuis le geste empêche déjà `id` : l'avis à dire, au lieu d'une question.
    pub fn refus_de(&mut self, id: u64) -> Option<&'static str> {
        match self.gardee(id)?.sans_effet {
            Some(SansEffet::Abandonnee(raison)) => Some(raison),
            _ => None,
        }
    }

    /// La boîte de `id` s'ouvre, ou une recherche reprend.
    pub fn mettre_en_question(&mut self, id: u64, en_question: bool) {
        if let Some(preparation) = self.gardee(id).and_then(|o| o.preparation.as_mut()) {
            preparation.en_question = en_question;
        }
    }

    /// Les sources de `id`, telles que les renommages finis depuis le geste les ont laissées.
    pub fn sources_de(&mut self, id: u64) -> Vec<PathBuf> {
        match self.gardee(id).map(|o| &*o.demande) {
            Some(Demande::Distante(DemandeDistante::Envoyer { sources, .. })) => sources.clone(),
            _ => Vec::new(),
        }
    }

    /// Relues, ces sources de `id` n'existent plus : elles quittent l'envoi et les listes. Tant qu'il en attend une autre, une absence
    /// ne prouve rien.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn retirer_les_absentes(&mut self, id: u64, absentes: Vec<PathBuf>) -> Vec<Suite> {
        let Some(gardee) = self.gardee(id).filter(|o| o.apres.is_empty()) else {
            return Vec::new();
        };
        if absentes.is_empty() {
            return Vec::new();
        }
        retirer(Arc::make_mut(&mut gardee.demande), &absentes);
        if (gardee.preparation.as_ref()).is_some_and(|preparation| preparation.d_ailleurs) {
            let noms = absentes.iter().filter_map(|chemin| chemin.file_name());
            let noms = noms.map(|nom| nom.to_string_lossy().into_owned());
            gardee.repris.extend(noms);
        } else {
            gardee.disparus += absentes.len();
        }
        vec![Suite::Disparus { chemins: absentes }]
    }

    /// Tout est répondu : `remplir` complète la demande de `id`, qui part, ou attend ce qui lui est lié.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn lancer_la_preparee(
        &mut self,
        id: u64,
        remplir: impl FnOnce(&mut DemandeDistante),
    ) -> Vec<Suite> {
        let est_elle = |o: &Operation| o.id == id && o.preparation.is_some();
        let Some(rang) = self.reservees.iter().position(est_elle) else {
            return Vec::new();
        };
        let mut operation = self.reservees.remove(rang);
        let fenetre = operation.fenetre;
        if let Demande::Distante(demande) = Arc::make_mut(&mut operation.demande) {
            remplir(demande);
        }
        // Celle d'une copie ne change pas : elle garde la fin que sa source attend.
        if !matches!(operation.nature, Nature::Transfert { .. }) {
            operation.nature = nature_de(&operation.demande);
        }
        operation.libelle = match &operation.copie {
            Some(copie) => copie.libelle.clone(),
            None => libelle_en_cours(&operation.nature, &operation.demande),
        };
        operation.depuis = Instant::now();
        let preparation = operation.preparation.take().unwrap_or_default();
        // Une copie ouverte apprend toujours sa fin.
        if nombre(&operation) == 0 && operation.copie.is_none() {
            // Toutes ses sources ont disparu.
            let mut suites = self.oublier_la_preparee(&operation, preparation.tient_sa_place);
            if operation.repris.is_empty() {
                let texte = avis_des_disparus(operation.disparus);
                suites.extend(texte.map(|texte| Suite::Avis { fenetre, texte }));
            } else {
                let manque = AvisDeManque::simple(TOUT_REPRIS.to_owned());
                suites.push(Suite::Manque { fenetre, manque });
            }
            return suites;
        }
        let perdus = operation.perdus_la_bas();
        if operation.est_un_envoi() && !perdus.is_empty() {
            let nouveaux = touchent(&preparation.nouveaux, &perdus).then_some(Refus::DuNouveau);
            if let Some(refus) = preparation.refus_de_remplacer.or(nouveaux) {
                let raison = refus.dit(&operation);
                (operation.sans_effet).get_or_insert(SansEffet::Abandonnee(raison));
            }
        }
        self.suivre(|chantier| {
            if operation.sans_effet.is_some() {
                operation.liberer();
                chantier.placer(operation);
            } else if preparation.tient_sa_place {
                chantier.inscrire(operation);
            } else {
                operation.id = chantier.numeroter();
                operation.apres = chantier.celles_a_attendre(&operation);
                chantier.placer(operation);
            }
            vec![Suite::Progression { fenetre }]
        })
    }

    /// Rien ne se fera à la place de `id` : ce qui comptait sur sa copie n'efface rien. Rien, si elle est déjà partie.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn rendre_la_place(&mut self, id: u64) -> Vec<Suite> {
        let est_elle = |o: &Operation| o.id == id && o.preparation.is_some();
        let Some(rang) = self.reservees.iter().position(est_elle) else {
            return Vec::new();
        };
        let gardee = self.reservees.remove(rang);
        gardee.annulation.annuler();
        self.oublier_la_preparee(&gardee, gardee.tient_sa_place())
    }

    /// `preparee`, déjà retirée, ne se fait pas.
    fn oublier_la_preparee(&mut self, preparee: &Operation, tenait_sa_place: bool) -> Vec<Suite> {
        if tenait_sa_place {
            self.abandonner_les_suppressions(preparee.id);
            let passage = Passage::refus_de(Arc::clone(&preparee.demande));
            self.noter_dans_les_lectures(preparee.id, &Rc::new(passage));
            self.liberer_les_suivantes(preparee.id);
        }
        let fenetre = preparee.fenetre;
        let mut suites = vec![Suite::Progression { fenetre }];
        if let Nature::Transfert { fin: Some(fin), .. } = &preparee.nature {
            let fin = fin.clone();
            suites.push(Suite::FinDeDepot { fin, effet: None });
        }
        suites
    }

    /// « Arrêter » sur la ligne de `id`, qui se prépare ; faux si elle ne se prépare pas.
    pub(super) fn arreter_la_preparation(&mut self, id: u64) -> bool {
        let Some(gardee) = self.gardee(id) else {
            return false;
        };
        let texte = match gardee.tient_sa_place() {
            true => "Arrêté : rien n'a été copié.",
            false => "Arrêté : rien n'a été supprimé.",
        };
        let fenetre = gardee.fenetre;
        // Sa ligne s'en ira avec l'avis ; seule la source d'un glisser l'apprend dès maintenant.
        for suite in self.rendre_la_place(id) {
            if let Suite::FinDeDepot { fin, effet } = suite {
                fin.appeler(effet);
            }
        }
        (self.retour)(Nouvelle::Renoncee { fenetre, texte });
        true
    }

    /// Une opération a mis `crees` chez un hôte : les questions ouvertes n'en ont pas parlé.
    pub(super) fn noter_les_nouveaux(&mut self, finie: u64, crees: &[LieuDistant]) {
        for gardee in self.reservees.iter_mut().filter(|o| o.attend(finie)) {
            if let Some(preparation) = gardee.preparation.as_mut().filter(|p| p.en_question) {
                preparation.nouveaux.extend_from_slice(crees);
            }
        }
    }
}

/// Vrai si l'un de `a` est l'un de `b`, dessous ou au-dessus.
pub(super) fn touchent(a: &[LieuDistant], b: &[LieuDistant]) -> bool {
    a.iter().any(|a| {
        b.iter().any(|b| {
            est_le_meme(&a.hote, &b.hote)
                && (a.chemin.est_dans(&b.chemin) || b.chemin.est_dans(&a.chemin))
        })
    })
}

fn nombre(operation: &Operation) -> usize {
    match &*operation.demande {
        Demande::Distante(demande) => demande.nombre(),
        _ => 0,
    }
}
