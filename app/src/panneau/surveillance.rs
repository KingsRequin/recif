//! La surveillance du dossier montré, côté panneau : sa garde, les salves arrivées pendant une
//! lecture, et le dépouillement d'une salve en lignes qui partent et lignes qui arrivent.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::mem;
use std::path::{Path, PathBuf};

use recif_core::chemin;
use recif_core::entree::{Entree, nom_seul};
use recif_core::tri::{Tri, trier};
use recif_sys::surveillance::{Changement, Identite};

use super::Panneau;
use super::composition::Apport;
use super::echos::Ecoute;
use crate::actions::chantier::avec_chantier;
use crate::chemins_reels;
use crate::liste::{appliquer, est_nom_court};
use crate::ouvriers::Garde;
use crate::{pages, reglages, vues};

/// Au-delà de ce nombre de changements arrivés pendant une lecture, relire coûte moins que de les
/// garder et de les appliquer.
const PLAFOND_DIFFERE: usize = 10_000;

/// Des changements du dossier, avec les entrées relues de leurs noms.
pub(super) type Salve = (Vec<Changement>, HashMap<OsString, Entree>);

/// La surveillance d'un panneau.
#[derive(Default)]
pub(super) struct Suivi {
    /// La surveillance du dossier montré ; la lâcher l'arrête, sur un ouvrier.
    garde: Option<Garde>,
    /// Sa place parmi celles des autres panneaux.
    ecoute: Option<Ecoute>,
    /// Ce que la surveillance d'avant avait dit du même dossier : il vaut tant que la neuve, armée
    /// par une relecture (F5), n'a pas répondu.
    connu: (Option<PathBuf>, Option<Identite>),
    /// La génération de la lecture qui l'a armée, que portent ses salves : les relectures
    /// qu'elle demande ne la changent pas (R252).
    generation: u64,
    /// Les salves arrivées pendant une lecture, réunies : appliquées à sa fin, d'un coup.
    en_attente: Salve,
    /// Une relecture demandée par la surveillance pendant une lecture : elle suivra sa fin.
    relire_apres: bool,
    /// Une relecture n'a pas trouvé le dossier pendant que la surveillance vivait : l'onglet
    /// attend ce qu'elle dira (R252).
    attend: bool,
    /// Lâchée parce que l'onglet est caché : il se relira, et s'armera, quand il se montrera.
    lachee: bool,
    /// Elle a déjà attendu depuis que le dossier a été trouvé : une autre relecture qui ne le
    /// trouve pas montre l'erreur.
    a_attendu: bool,
}

/// Ce qui suit la fin d'une lecture.
pub(super) enum Apres {
    /// La surveillance a demandé de tout relire pendant la lecture.
    Relire,
    /// Ce qui a changé pendant la lecture, dans l'ordre ; vide si rien n'a changé.
    Appliquer(Salve),
}

impl Suivi {
    /// Une lecture part sous la génération `generation`, avec une surveillance neuve :
    /// l'ancienne s'arrête, ce qui attendait est oublié. `relecture` : du même dossier, dont le
    /// chemin réel et l'identité restent connus.
    pub fn repartir(&mut self, generation: u64, relecture: bool) {
        let connu = if relecture {
            (self.chemin_reel().map(Path::to_path_buf), self.identite())
        } else {
            Default::default()
        };
        *self = Self {
            generation,
            connu,
            ..Self::default()
        };
    }

    /// Une relecture part sous la surveillance en place, qui reste : ce qui attendait la lecture
    /// d'avant est oublié, et l'attente finie.
    pub fn garder(&mut self) {
        self.en_attente = Salve::default();
        self.relire_apres = false;
        self.attend = false;
    }

    /// La surveillance de la lecture en cours est armée.
    pub fn armer(&mut self, garde: Garde, ecoute: Ecoute) {
        self.garde = Some(garde);
        self.ecoute = Some(ecoute);
    }

    /// Lâche une surveillance qui retient les parents de son dossier : sur un partage, rien ne les laisserait se renommer
    /// (R246). Ce qu'elle savait du dossier reste connu.
    fn lacher_si_elle_retient(&mut self) {
        if let Some(garde) = self.garde.take_if(|garde| garde.retient_les_parents()) {
            self.connu = (garde.chemin_reel().map(Path::to_path_buf), garde.identite());
            self.ecoute = None;
            self.lachee = true;
        }
    }

    /// De ces renommages qu'elle rapporte, ceux que la surveillance d'aucun autre panneau n'a déjà fait suivre
    /// (R1231).
    pub fn neufs(&self, renommes: Vec<(PathBuf, PathBuf)>) -> Vec<(PathBuf, PathBuf)> {
        match &self.ecoute {
            Some(ecoute) => ecoute.neufs(renommes),
            None => renommes,
        }
    }

    /// Le dossier surveillé s'écrit maintenant `dossier`.
    pub fn ecrire_le_dossier(&self, dossier: &Path) {
        if let Some(ecoute) = &self.ecoute {
            ecoute.ecrire(dossier);
        }
    }

    /// Le détail de ce que la surveillance a vu est perdu.
    pub fn detail_perdu(&self) {
        if let Some(ecoute) = &self.ecoute {
            ecoute.oublier();
        }
    }

    /// Combien de renommages déjà suivis elle a encore à rapporter.
    #[cfg(test)]
    pub fn attendus(&self) -> usize {
        self.ecoute.as_ref().map_or(0, Ecoute::attendus)
    }

    /// La génération des salves de la surveillance.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Vrai si une surveillance est armée et ne s'est pas arrêtée d'elle-même : elle peut
    /// encore dire où est le dossier.
    pub fn vivante(&self) -> bool {
        self.garde.as_ref().is_some_and(Garde::vivante)
    }

    /// Vrai pendant que l'onglet attend ce que dira la surveillance.
    pub fn attend(&self) -> bool {
        self.attend
    }

    /// La lecture a trouvé le dossier : une autre qui ne le trouverait pas attendra de nouveau.
    pub fn trouve(&mut self) {
        self.a_attendu = false;
    }

    /// Une relecture n'a pas trouvé le dossier : si la surveillance vit et n'a pas déjà fait
    /// attendre depuis que le dossier a été trouvé, l'onglet attend ce qu'elle dira, et elle est
    /// priée de répondre (son nouveau chemin, ou un `ARelire`). Vrai si l'onglet attend.
    pub fn attendre(&mut self) -> bool {
        let Some(garde) = self.garde.as_ref().filter(|g| g.vivante()) else {
            return false;
        };
        if self.a_attendu {
            return false;
        }
        garde.confirmer_chemin();
        self.attend = true;
        self.a_attendu = true;
        true
    }

    /// Le chemin réel du dossier surveillé, lu à l'ouverture de sa poignée.
    pub fn chemin_reel(&self) -> Option<&Path> {
        let garde = self.garde.as_ref().and_then(Garde::chemin_reel);
        garde.or(self.connu.0.as_deref())
    }

    /// L'identité du dossier surveillé.
    pub fn identite(&self) -> Option<Identite> {
        let garde = self.garde.as_ref().and_then(Garde::identite);
        garde.or(self.connu.1)
    }

    /// Fait relire le chemin réel du dossier surveillé (sans surveillance armée : rien).
    pub fn verifier_chemin(&self) {
        if let Some(garde) = &self.garde {
            garde.verifier_chemin();
        }
    }

    /// Une salve arrivée pendant une lecture : elle attend sa fin. Un `ARelire` la remplace par
    /// une relecture, comme trop de changements : une vue à plat se lit longtemps.
    pub fn differer(&mut self, changements: Vec<Changement>, lus: HashMap<OsString, Entree>) {
        let (gardes, deja_lus) = &mut self.en_attente;
        if self.relire_apres {
            // Tout se relira.
        } else if changements.contains(&Changement::ARelire)
            || gardes.len() + changements.len() > PLAFOND_DIFFERE
        {
            self.relire_apres = true;
            self.en_attente = Salve::default();
        } else {
            // Un nom vaut ce qu'en dit la dernière salve : signalé et pas relu, il n'est plus là, ou
            // il est caché, sous son nom long comme sous son nom court.
            let signales: HashSet<&OsStr> = changements.iter().flat_map(noms_signales).collect();
            let connu = |nom: &OsStr| lus.contains_key(nom) || deja_lus.contains_key(nom);
            if signales.iter().any(|nom| finit_court(nom) && !connu(nom)) {
                // Le nom long d'un fichier parti ne se devine pas.
                self.relire_apres = true;
                self.en_attente = Salve::default();
                return;
            }
            let longs = lus.values().map(|entree| entree.nom.clone());
            let avant = signales.iter().filter_map(|&nom| deja_lus.get(nom));
            let longs: HashSet<OsString> = longs
                .chain(avant.map(|entree| entree.nom.clone()))
                .collect();
            let revu = |nom: &OsStr| signales.contains(nom) || longs.contains(nom);
            deja_lus.retain(|nom, entree| !revu(nom) && !revu(&entree.nom));
            deja_lus.extend(lus);
            gardes.extend(changements);
        }
    }

    /// À la fin d'une lecture : ce qui l'a attendue.
    pub fn apres_lecture(&mut self) -> Apres {
        let salve = mem::take(&mut self.en_attente);
        if mem::take(&mut self.relire_apres) {
            Apres::Relire
        } else {
            Apres::Appliquer(salve)
        }
    }
}

impl Panneau {
    /// L'onglet se montre, ou se cache : caché, il ne retient aucun parent de son dossier ; remontré, il se relit et le
    /// surveille de nouveau, de même si son partage ne répondait pas.
    pub(super) fn surveiller_si_montre(&mut self, montre: bool) {
        if !montre {
            self.suivi.lacher_si_elle_retient();
        } else if self.suivi.lachee && !self.dort() {
            self.relire();
        } else {
            self.reessayer();
        }
    }

    /// La surveillance demande de tout relire : la liste se relit sous une génération neuve, et
    /// la surveillance reste en place tant qu'elle vit, car elle peut encore dire où est allé
    /// le dossier (un renommage pas fini, R252) ; arrêtée d'elle-même, une nouvelle part avec la
    /// lecture. Comme [`Panneau::relire`], le renommage en cours reste ouvert (R166).
    pub(super) fn relire_pour_la_surveillance(&mut self) {
        let rearmer = !self.suivi.vivante();
        self.lire(true, rearmer);
    }

    /// Le détail de ce qui a changé est perdu : tout se relit, une vue à plat à son heure. Une
    /// surveillance arrêtée n'attend pas : le dossier a pu disparaître.
    pub(super) fn tout_relire(&mut self) {
        if self.a_plat() && self.suivi.vivante() {
            self.relire_a_plat_bientot();
        } else {
            self.relire_pour_la_surveillance();
        }
    }

    /// La relecture n'a pas trouvé le dossier pendant que sa surveillance vit (R252) : ce
    /// qu'elle a demandé pendant la lecture la fait relire ; sinon, l'onglet garde sa liste et
    /// attend ce qu'elle dira (son `Deplace`, ou un `ARelire`, le dernier si elle s'arrête),
    /// une fois depuis que le dossier a été trouvé. Vrai si l'onglet relit ou attend.
    pub(super) fn attendre_la_surveillance(&mut self) -> bool {
        if !self.suivi.vivante() {
            return false;
        }
        match self.suivi.apres_lecture() {
            Apres::Relire => {
                self.relire_pour_la_surveillance();
                true
            }
            Apres::Appliquer(_) => self.suivi.attendre(),
        }
    }

    /// Applique une salve de la surveillance : seules les lignes touchées changent, à leur rang
    /// dans le tri, sélection gardée par nom (un renommage l'emporte avec lui). Un `ARelire`, ou
    /// un nom court perdu, relit le dossier ; la surveillance reste tant qu'elle vit (R14,
    /// R252). Vrai si la liste a changé.
    pub(super) fn changer(
        &mut self,
        changements: Vec<Changement>,
        lus: HashMap<OsString, Entree>,
    ) -> bool {
        self.salve_recue = true;
        // En tête de sa salve : le reste se verra à la relecture sous le nouveau chemin.
        if let Some(Changement::Deplace(reel)) = changements.first() {
            return self.dossier_deplace(reel.clone());
        }
        if self.chargement.is_some() {
            // Une lecture est en cours : elle les verra, ou la relecture qui la suivra.
            self.suivi.differer(changements, lus);
            return false;
        }
        // L'onglet attend ce que dira la surveillance, ou montre une erreur : aucune liste lue
        // à laquelle appliquer des noms, seul un `ARelire` compte.
        if self.suivi.attend() || self.erreur.is_some() {
            if changements.contains(&Changement::ARelire) {
                self.relire_pour_la_surveillance();
            }
            return false;
        }
        // Le partage parle de nouveau : rien ne dit ce qui a changé pendant son silence.
        if self.perimee() && !changements.is_empty() {
            self.relire_pour_la_surveillance();
            return false;
        }
        if self.a_plat() && changements.contains(&Changement::ARelire) {
            self.tout_relire();
            return false;
        }
        let (changements, lus) = self.aplatir((changements, lus));
        self.tailles_renommees(&changements);
        let renommes: Vec<(OsString, OsString)> = changements
            .iter()
            .filter_map(|c| match c {
                Changement::Renomme { ancien, nouveau } => Some((ancien.clone(), nouveau.clone())),
                _ => None,
            })
            .collect();
        if let Some(resultats) = &mut self.resultats {
            for (ancien, nouveau) in &renommes {
                resultats.voir_un_renommage(ancien, nouveau);
            }
        }
        let depouillement = {
            let contenu = self.contenu.borrow();
            let dossier = self.tout.as_deref().unwrap_or(contenu.entrees());
            depouiller(dossier, changements, &lus, &self.du_dossier.tri)
        };
        let Some(Depouillement {
            partis,
            mut arrivees,
            anciens,
        }) = depouillement
        else {
            self.tout_relire();
            return false;
        };
        self.completer_les_tailles(&mut arrivees);
        self.composer(Apport::Salve {
            partis: &partis,
            arrivees,
            anciens: &anciens,
        });
        let mut contenu = self.contenu.borrow_mut();
        for (ancien, nouveau) in renommes {
            contenu.renommer(&ancien, &nouveau);
        }
        drop(contenu);
        self.version_du_dossier += 1;
        self.liste_changee();
        true
    }

    /// La surveillance du dossier en cours de lecture est armée. Si le chemin affiché a suivi un
    /// déplacement par son seul nom (R229), elle dit s'il mène au dossier : elle a lu le chemin
    /// réel de ce qu'elle a ouvert. Mené ailleurs (une jonction du même nom vers un autre
    /// dossier), l'onglet prend le chemin réel attendu, et cette surveillance-là s'arrête. Seuls
    /// l'emplacement et le pas actuel changent : un pas d'avant qui menait à cet autre dossier y
    /// mène toujours. Vrai si l'emplacement a changé.
    pub(super) fn armer(&mut self, garde: Garde) -> bool {
        let attendu = self.repli_reel.take();
        match (attendu, garde.chemin_reel()) {
            (Some(attendu), Some(lu)) if !chemin::memes_composants(&attendu, lu) => {
                drop(garde);
                self.corriger_le_chemin(attendu);
                self.relire();
                true
            }
            // Mené au dossier, ou sans chemin réel lu : rien à corriger. Un chemin affiché
            // introuvable n'a pas de surveillance : la fin de sa lecture s'en charge.
            (_, lu) => {
                // Une page n'arme aucune surveillance.
                let Some(dossier) = self.dossier_de_l_onglet() else {
                    return false;
                };
                if let Some(reel) = lu {
                    chemins_reels::retenir(dossier, reel);
                }
                let ecoute = Ecoute::de(dossier, self.a_plat());
                self.suivi.armer(garde, ecoute);
                if self.est_cache() {
                    self.suivi.lacher_si_elle_retient();
                }
                false
            }
        }
    }

    /// La surveillance a vu le chemin réel du dossier montré devenir `apres` (renommé, déplacé,
    /// un parent renommé, sa casse changée), ou l'a remis inchangé (le chemin affiché ne mène
    /// plus au dossier, R239) : le chemin affiché suit selon R229, l'historique avec lui, et le
    /// dossier se relit sous son nouveau chemin. Sans chemin réel d'avant (la surveillance n'en
    /// signale pas sans lui), l'onglet prend le chemin réel. Toujours relu, même quand le
    /// chemin affiché ne change pas : la surveillance repart du nouveau chemin réel, auquel le
    /// déplacement suivant se compare. Pendant un renommage en lot qui le concerne, ce n'est qu'une étape : la fin
    /// de l'opération dira où il est, et le suivre deux fois le mènerait à la place d'un autre.
    pub(super) fn dossier_deplace(&mut self, apres: PathBuf) -> bool {
        let Some(affiche) = self.dossier_de_l_onglet().map(Path::to_path_buf) else {
            return false;
        };
        if avec_chantier(|chantier| chantier.un_lot_deplace(&affiche)) == Some(true) {
            return false;
        }
        let suivi = match self.suivi.chemin_reel() {
            Some(avant) => chemin::affiche_apres_deplacement(&affiche, avant, &apres),
            None => apres.clone(),
        };
        let deplacement = self.suivi.neufs(vec![(affiche.clone(), suivi.clone())]);
        if !deplacement.is_empty() {
            vues::chemins_deplaces(&deplacement);
            reglages::chemins_vus_bouger(&deplacement, &[]);
            pages::chemins_vus_bouger(deplacement, Vec::new());
        }
        self.chemin_deplace(&affiche, &suivi);
        let maintenant = self.dossier_de_l_onglet();
        if maintenant.is_some_and(|dossier| dossier.as_os_str() == affiche.as_os_str()) {
            self.relire();
        }
        self.repli_reel = (suivi != apres).then_some(apres);
        true
    }
}

/// Vrai si le nom seul de `nom` a la forme d'un nom court de Windows.
fn finit_court(nom: &OsStr) -> bool {
    est_nom_court(&nom_seul(nom).to_string_lossy())
}

/// Les noms que cite ce changement.
fn noms_signales(changement: &Changement) -> impl Iterator<Item = &OsStr> {
    let (un, autre) = match changement {
        Changement::Ajoute(nom) | Changement::Modifie(nom) | Changement::Supprime(nom) => {
            (Some(nom), None)
        }
        Changement::Renomme { ancien, nouveau } => (Some(ancien), Some(nouveau)),
        Changement::ARelire | Changement::Deplace(_) => (None, None),
    };
    un.into_iter().chain(autre).map(OsString::as_os_str)
}

/// Ce qu'une salve change dans le dossier.
struct Depouillement {
    /// Les noms dont la ligne s'en va (ou est remplacée).
    partis: HashSet<OsString>,
    /// Les entrées qui arrivent, triées.
    arrivees: Vec<Entree>,
    /// Pour un nom renommé : le nom qu'il avait.
    anciens: HashMap<OsString, OsString>,
}

/// Dépouille une salve sur `dossier` (trié selon `tri`) ; `None` s'il faut tout relire. Les
/// changements passent par [`appliquer`], sur les seules lignes qu'ils touchent : les noms
/// signalés, et ceux des entrées relues (un nom court signalé est relu sous son nom long).
fn depouiller(
    dossier: &[Entree],
    changements: Vec<Changement>,
    lus: &HashMap<OsString, Entree>,
    tri: &Tri,
) -> Option<Depouillement> {
    let mut partis: HashSet<OsString> = lus.values().map(|e| e.nom.clone()).collect();
    let mut anciens = HashMap::new();
    for changement in &changements {
        match changement {
            Changement::Ajoute(nom) | Changement::Modifie(nom) | Changement::Supprime(nom) => {
                partis.insert(nom.clone());
            }
            Changement::Renomme { ancien, nouveau } => {
                partis.insert(ancien.clone());
                partis.insert(nouveau.clone());
                anciens.insert(nouveau.clone(), ancien.clone());
            }
            Changement::ARelire | Changement::Deplace(_) => return None,
        }
    }
    let mut touchees: Vec<Entree> = dossier
        .iter()
        .filter(|e| partis.contains(&e.nom))
        .cloned()
        .collect();
    if appliquer(&mut touchees, changements, |nom| lus.get(nom).cloned()) {
        return None;
    }
    trier(&mut touchees, tri);
    Some(Depouillement {
        partis,
        arrivees: touchees,
        anciens,
    })
}
