//! Le départ des opérations. Chacune attend que les aperçus lâchent ce qu'elle change (R477). Celles
//! qui sont liées partent l'une après la fin de l'autre, dans l'ordre (R480, R668) ; ce que cette fin
//! change aux suivantes est dans `chaine.rs`. Celles dont un autre programme a posé les sources se suivent
//! aussi : deux à la fois y feraient planter les extensions de copie (R934). Chacune n'attend que de
//! plus anciennes qu'elle : aucune boucle.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::Arc;
use std::time::{Duration, Instant};

use recif_core::annulation::Inverse;
use recif_core::chemin::CleDeChemin;
use recif_core::depot::{Refus, est_dans};
use recif_core::distant::{BilanDistant, DemandeDistante};
use recif_sys::operations::{Avancee, Bilan, Demande, Options, departs, departs_distants};

use super::avis::{PLUS_LA_MEME, TOUT_Y_EST, libelle_en_cours};
use super::fin::FinDOperation;
use super::operation::Temoins;
use super::{Chantier, Nature, Nouvelle, Operation, Origine, SansEffet, garde};
use crate::ailleurs::meme_hote::est_le_meme;
use crate::apercu::touches_par;
use crate::chemins_reels::avec_les_reels;
use crate::exterieur::Accords;
use crate::{exterieur, lots_coupes, vie};

/// Un antivirus tient un fichier renommé le temps de le lire : un renommage en lot lui laisse ce répit (`Options::repit`).
const REPIT: Duration = Duration::from_millis(200);

impl Chantier {
    /// Le numéro de ce qui est demandé maintenant : l'ordre des opérations.
    pub(super) fn numeroter(&mut self) -> u64 {
        self.dernier += 1;
        self.dernier
    }

    /// Lance `demande`, que l'utilisateur a faite à `demandee`, dès que rien ne la retient : ni une
    /// opération liée, ni un collage encore en lecture, ni un aperçu. Demandée par une fenêtre, elle
    /// part au plus tôt au tour suivant de la boucle, son aperçu ne pouvant répondre avant. Sa ligne
    /// se prépare sans attendre (une progression nulle passe par le retour) ; si elle n'a pas pu
    /// commencer, sa fin en erreur aussi.
    pub(super) fn lancer(
        &mut self,
        origine: Origine,
        demande: Demande,
        nature: Nature,
        demandee: Instant,
    ) {
        let id = self.numeroter();
        self.inscrire(Operation::nouvelle(id, origine, demande, nature, demandee));
    }

    /// Lance `operation` à la place de son numéro, qui peut être avant d'autres : un collage dont la lecture
    /// vient de finir. Celles qui attendaient cette lecture l'attendent si elles lui sont liées. Une
    /// suppression qui doit attendre fait relever ses témoins (R685).
    pub(super) fn inscrire(&mut self, mut operation: Operation) {
        let id = operation.id;
        operation.apres = self.celles_a_attendre(&operation);
        let demande = &operation.demande;
        for reservee in &mut self.reservees {
            reservee.apres.retain(|&attendue| attendue != id);
            // Celle qui tient sa place n'attend que de plus anciennes qu'elle.
            let avant = !reservee.tient_sa_place() || id < reservee.id;
            if avant && sont_liees(&reservee.demande, demande) {
                reservee.apres.push(id);
            }
        }
        let rang = self.operations.partition_point(|o| o.id < id);
        for suivante in &mut self.operations[rang..] {
            if !se_suivent(suivante, &operation) {
                suivante.apres.retain(|&attendue| attendue != id);
            }
        }
        self.placer(operation);
    }

    /// Ce que `operation` doit attendre : celles d'avant qui lui sont liées, même si elles se préparent encore, et les
    /// collages d'avant encore en lecture.
    pub(super) fn celles_a_attendre(&self, operation: &Operation) -> Vec<u64> {
        let gardees = self.reservees.iter().filter(|o| o.tient_sa_place());
        let avant = (self.operations.iter().chain(gardees)).filter(|o| o.id < operation.id);
        let liees = avant.filter(|o| se_suivent(o, operation));
        let lectures = self.lectures.iter().map(|lecture| lecture.id);
        let lectures = lectures.filter(|&lecture| lecture < operation.id);
        liees.map(|o| o.id).chain(lectures).collect()
    }

    /// `operation` prend sa place, et part si rien ne la retient.
    pub(super) fn placer(&mut self, mut operation: Operation) {
        if operation.est_retenue() {
            self.relever_ses_temoins(&mut operation);
        }
        operation.a_patiente = operation.est_retenue();
        let id = operation.id;
        let rang = self.operations.partition_point(|o| o.id < id);
        self.operations.insert(rang, operation);
        (self.retour)(sans_progression(id));
        self.preparer_les_pretes();
    }

    /// Fait relever les témoins d'une suppression, une seule fois : du temps passera avant son départ.
    pub(super) fn relever_ses_temoins(&self, operation: &mut Operation) {
        if !matches!(operation.temoins, Temoins::Inutiles) {
            return;
        }
        if let Some(cibles) = operation.cibles().map(<[PathBuf]>::to_vec) {
            let id = operation.id;
            operation.temoins = Temoins::Attendus(id);
            let retour = self.retour.clone();
            let rendre = Arc::new(move |temoins| retour(Nouvelle::Temoins { id, temoins }));
            exterieur::avec(|e| e.relever_les_temoins(cibles, rendre));
        }
    }

    /// Toutes celles que rien ne retient plus partent, dans l'ordre.
    fn preparer_les_pretes(&mut self) {
        let pretes = self.operations.iter();
        let pretes = pretes.filter(|o| !o.partie && !o.est_retenue() && !o.a_attendu);
        for id in pretes.map(|o| o.id).collect::<Vec<_>>() {
            self.preparer(id);
        }
    }

    /// L'opération `id` part si rien ne la retient ; sinon les aperçus le diront à
    /// [`Chantier::partir`].
    fn preparer(&mut self, id: u64) {
        let operation = self.operations.iter_mut().find(|o| o.id == id);
        let Some(operation) = operation.filter(|o| !o.partie && !o.est_retenue()) else {
            return;
        };
        let sans_effet = operation.annulation.est_levee() || operation.sans_effet.is_some();
        operation.a_attendu = !sans_effet && (self.lacher)(id, &touches_par(&operation.demande));
        if !operation.a_attendu {
            self.partir(id);
        }
    }

    /// L'opération, ou la lecture, `finie` ne retient plus celles qui l'attendaient. La ligne de celles
    /// qui n'attendent plus le dit sans attendre leur première progression.
    pub(super) fn liberer_les_suivantes(&mut self, finie: u64) {
        for reservee in &mut self.reservees {
            reservee.apres.retain(|&id| id != finie);
        }
        for operation in &mut self.operations {
            let retenue = operation.est_retenue();
            operation.apres.retain(|&id| id != finie);
            if retenue && !operation.est_retenue() {
                (self.retour)(sans_progression(operation.id));
            }
        }
        self.preparer_les_pretes();
    }

    /// Les témoins demandés sous le numéro `id` sont relevés ; un seul illisible, et elle est abandonnée.
    pub(super) fn recevoir_les_temoins(&mut self, id: u64, temoins: exterieur::Temoins) {
        let mut operations = self.operations.iter_mut().chain(&mut self.reservees);
        let attendus = |o: &&mut Operation| matches!(o.temoins, Temoins::Attendus(n) if n == id);
        let Some(operation) = operations.find(attendus) else {
            return;
        };
        match temoins.into_iter().collect() {
            Some(releves) => {
                operation.temoins = Temoins::Releves(releves);
                self.preparer_les_pretes();
            }
            None => {
                let id = operation.id;
                self.renoncer(id, SansEffet::Abandonnee(PLUS_LA_MEME));
            }
        }
    }

    /// L'opération `id`, qui en attendait une autre, finit sans rien faire ; réservée, elle le fera à la
    /// réponse de sa boîte.
    pub(super) fn renoncer(&mut self, id: u64, raison: SansEffet) {
        if let Some(operation) = self.operations.iter_mut().find(|o| o.id == id) {
            operation.sans_effet = Some(raison);
            operation.liberer();
            self.partir(id);
        } else if let Some(reservee) = self.reservees.iter_mut().find(|o| o.id == id) {
            reservee.sans_effet.get_or_insert(raison);
            reservee.liberer();
        }
    }

    /// Arrête l'opération `id` : un fichier en cours de copie s'arrête, les suivants ne se font pas. Si elle
    /// attendait une autre opération, elle finit tout de suite, sans rien faire. Si elle attendait une réponse, elle est
    /// oubliée.
    pub fn arreter(&mut self, id: u64) {
        self.en_suspens.remove(&id);
        if self.arreter_la_preparation(id) {
            return;
        }
        let Some(operation) = self.operations.iter_mut().find(|o| o.id == id) else {
            return;
        };
        operation.annulation.annuler();
        if operation.est_retenue() {
            operation.liberer();
            self.preparer(id);
        }
    }

    /// La session de Windows se ferme quand même : chaque opération est arrêtée, et celles qui
    /// attendent ne se font pas, ni un collage dont le presse-papiers se lit encore. Les questions des archives s'oublient.
    /// Rend ce qu'étaient les opérations arrêtées (« Copie de 3 éléments »), pour le journal.
    pub fn tout_arreter(&mut self) -> Vec<String> {
        let operations = self.operations.iter().chain(&self.reservees);
        let operations = operations.map(|o| &o.annulation);
        for annulation in operations.chain(self.lectures.iter().map(|l| &l.annulation)) {
            annulation.annuler();
        }
        self.en_suspens.clear();
        self.libelles_en_cours()
    }

    /// L'opération `id` part, par l'extérieur ; rien si elle est déjà partie, ou si une autre la
    /// retient. Arrêtée pendant qu'elle attendait, ou abandonnée, elle finit sans rien faire.
    pub fn partir(&mut self, id: u64) {
        self.partir_le_vidage(id);
        let operation = self.operations.iter_mut().find(|o| o.id == id);
        let Some(operation) = operation.filter(|o| !o.partie && !o.est_retenue()) else {
            return;
        };
        operation.partie = true;
        if operation.sans_effet.is_none()
            && (operation.memoire).ecarter_les_arrives(Arc::make_mut(&mut operation.demande)) > 0
        {
            operation.libelle = libelle_en_cours(&operation.nature, &operation.demande);
            if matches!(&*operation.demande, Demande::Copier { sources, .. } if sources.is_empty())
            {
                operation.sans_effet = Some(SansEffet::Abandonnee(TOUT_Y_EST));
            }
        }
        let refus = garde::retenir(operation.depuis_quoi, &operation.demande);
        if let Some(refus) = refus.or_else(|| dans_soi_meme(&operation.demande)) {
            operation.sans_effet = Some(SansEffet::Abandonnee(refus));
        }
        let arretee = operation.annulation.est_levee();
        if arretee || operation.sans_effet.is_some() {
            self.finir_sans_rien(id, arretee);
            return;
        }
        let demande = Demande::clone(&operation.demande);
        let demandee = Arc::clone(&operation.demande);
        let annulation = operation.annulation.clone();
        let temoins = match &operation.temoins {
            Temoins::Releves(identites) => Some(identites.clone()),
            Temoins::Inutiles | Temoins::Attendus(_) => None,
        };
        let avec_extensions = operation.d_ailleurs();
        let accords = match &operation.nature {
            Nature::Archive { accords, .. } => accords.clone(),
            _ => Accords::default(),
        };
        let (empreintes, en_deux) = match &operation.nature {
            Nature::Inverse { rang, .. } => (
                self.empreintes.get(rang).cloned(),
                self.en_deux.get(rang).cloned(),
            ),
            _ => (None, None),
        };
        let corbeille_ou_rien = operation.des_doublons.is_some();
        let garants = operation.garants.clone();
        let proprietaire = vie::hwnd_de(operation.fenetre);
        let retour = self.retour.clone();
        // Sur le fil de l'opération, qui prépare ainsi la fin.
        let rappel = Box::new(move |avancee| {
            retour(match avancee {
                Avancee::Progression { fait, total } => Nouvelle::Avancee { id, fait, total },
                Avancee::Fin(bilan) => {
                    let fin = Box::new(FinDOperation::de(&demandee, *bilan));
                    Nouvelle::Finie { id, fin }
                }
            });
        });
        let options = Options {
            proprietaire,
            corbeille_ou_rien,
            garants,
            temoins,
            empreintes: empreintes.unwrap_or_default(),
            en_deux: en_deux.unwrap_or_default(),
            avec_extensions,
            repit: REPIT,
            carnet: lots_coupes::carnet(),
            ..Options::default()
        };
        let lancee =
            exterieur::avec(|ext| ext.operer(demande, options, accords, annulation, rappel));
        if let Err(e) = lancee {
            if let Some(operation) = self.operations.iter_mut().find(|o| o.id == id) {
                operation.sans_effet = Some(SansEffet::PasCommencee(e.to_string()));
            }
            self.finir_sans_rien(id, false);
        }
    }

    /// La fin de l'opération `id`, qui n'a rien tenté : par le retour, comme toutes les fins.
    fn finir_sans_rien(&self, id: u64, annulee: bool) {
        let operation = self.operations.iter().find(|o| o.id == id);
        let distante = operation.filter(|o| o.demande.est_distante());
        let bilan = Bilan {
            annulee,
            restes: operation.map_or_else(Vec::new, |o| departs(&o.demande)),
            distant: distante.map(|o| BilanDistant {
                restes: departs_distants(&o.demande),
                ..BilanDistant::default()
            }),
            ..Bilan::default()
        };
        let fin = Box::new(FinDOperation::sans_rien(bilan));
        (self.retour)(Nouvelle::Finie { id, fin });
    }
}

/// La nouvelle qui fait relire la ligne de l'opération `id`, encore sans progression.
fn sans_progression(id: u64) -> Nouvelle {
    let (fait, total) = (0, 0);
    Nouvelle::Avancee { id, fait, total }
}

/// Le refus d'une copie ou d'un déplacement qui mettrait un dossier dans lui-même : permis au moment du
/// geste, il a pu le devenir en suivant ce qui a bougé, et Windows ferait la copie.
fn dans_soi_meme(demande: &Demande) -> Option<&'static str> {
    let (Demande::Copier { sources, dossier } | Demande::Deplacer { sources, dossier }) = demande
    else {
        return None;
    };
    (sources.iter())
        .any(|source| est_dans(dossier, source))
        .then(|| Refus::DansLuiMeme.texte())
}

/// Vrai si la plus récente des deux attend l'autre.
fn se_suivent(a: &Operation, b: &Operation) -> bool {
    (a.d_ailleurs() && b.d_ailleurs()) || sont_liees(&a.demande, &b.demande)
}

/// Vrai si l'ordre des deux compte : l'une change un chemin, ou en prend le nom, que l'autre lit ou
/// change, à lui, au-dessus ou au-dessous. Deux voisins d'un même dossier ne sont pas liés ; deux demandes au même
/// hôte, si : il n'a qu'une session pour elles (R2207).
pub(super) fn sont_liees(a: &Demande, b: &Demande) -> bool {
    if let (Some(a), Some(b)) = (a.hote(), b.hote())
        && est_le_meme(a, b)
    {
        return true;
    }
    let (changes_a, changes_b) = (changes_par(a), changes_par(b));
    se_touchent(&changes_a, &changes_b)
        || se_touchent(&changes_a, lus_par(b))
        || se_touchent(lus_par(a), &changes_b)
}

/// Ce que `demande` change, et les noms qu'elle prendra.
pub(super) fn changes_par(demande: &Demande) -> Vec<PathBuf> {
    let mut changes = touches_par(demande);
    match demande {
        Demande::Renommer { chemin, nom } => changes.push(chemin.with_file_name(nom)),
        Demande::Creer { dossier, nom, .. } => changes.push(dossier.join(nom)),
        // Ce qui en sortira ne se sait qu'à la lecture de l'archive : tout le dossier.
        Demande::Extraire { dossier, .. } => changes.push(dossier.clone()),
        // De même, ses noms peuvent être corrigés (R2219).
        Demande::Distante(DemandeDistante::Rapporter { dossier, .. }) => {
            changes.push(dossier.clone());
        }
        Demande::Inverse(Inverse::Deplacer(paires)) => {
            changes.extend(paires.iter().map(|(_, vers)| vers.clone()));
        }
        _ => {}
    }
    changes
}

fn lus_par(demande: &Demande) -> &[PathBuf] {
    match demande {
        Demande::Copier { sources, .. } | Demande::Compresser { sources, .. } => sources,
        Demande::Extraire { archive, .. } => slice::from_ref(archive),
        Demande::Distante(DemandeDistante::Envoyer { sources, .. }) => sources,
        _ => &[],
    }
}

/// Vrai si un chemin de `a` est aussi dans `b`, ou au-dessus ou au-dessous de l'un de ses chemins,
/// même sous un autre nom, s'il est connu (voir `chemins_reels`).
pub(super) fn se_touchent(a: &[PathBuf], b: &[PathBuf]) -> bool {
    let (a, b) = (avec_les_reels(a), avec_les_reels(b));
    est_sous(&a, &b) || est_sous(&b, &a)
}

/// Vrai si un chemin de `a` est l'un de `b`, ou dessous. Par clés : une sélection peut compter des
/// milliers d'éléments.
fn est_sous(a: &[PathBuf], b: &[PathBuf]) -> bool {
    let b: HashSet<_> = b.iter().map(|c| CleDeChemin::des_composants(c)).collect();
    let mut dossiers_vus = HashSet::new();
    !b.is_empty()
        && a.iter().any(|chemin| {
            b.contains(&CleDeChemin::des_composants(chemin))
                || chemin
                    .ancestors()
                    .skip(1)
                    .take_while(|&dossier| dossiers_vus.insert(dossier))
                    .any(|dossier: &Path| b.contains(&CleDeChemin::des_composants(dossier)))
        })
}
