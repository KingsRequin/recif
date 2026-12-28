//! L'onglet dans un lieu distant : un dossier d'un serveur ou d'un téléphone. Rien n'en vient de ce PC, et aucun de
//! ses éléments n'y a de chemin (R2200). Rouvert avec la session, il garde son adresse sans joindre personne (R2223) ; un
//! geste le connecte, et il se relit ensuite comme un dossier.

use std::mem;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use recif_core::chemin;
use recif_core::distant::docker::PanneDocker;
use recif_core::distant::noms::en_liste;
use recif_core::distant::{Ailleurs, CheminDistant, Hote, LieuDistant, Panne, Place};
use recif_core::entree::{Entree, attr};
use recif_core::historique::Lieu;
use recif_core::tri::{fusionner, trier};
use recif_core::vues::Affichage;
use recif_distant::Appareil;

#[cfg(test)]
use super::composition::Apport;
use super::docker::Conteneurs;
use super::endroit::Emplacement;
use super::{Chargement, Panneau};
use crate::actions::chantier::HoteChange;
use crate::ailleurs::adresse::retenir_les_telephones;
use crate::ailleurs::est_joint;
use crate::apercu::horloge;
use crate::apercu::lenteur::LECTURE_LONGUE;
use crate::ouvriers::{
    DemandeAilleurs, Lue, chercher_les_telephones, limite_a_plat, lire_ailleurs, lire_docker,
    nouvelle_generation,
};
use crate::raccourcis::phrase_de_docker;
use crate::{caches, jour};

/// Un hôte a dit plus d'éléments que Récif n'en prend.
const TROP_GRAND: &str = "Ce dossier est trop grand : Récif n'en lit que le début.";

/// Celui d'un lieu distant : rien ne le retient, car les dossiers retenus sont ceux de ce PC.
pub fn affichage_d_ailleurs() -> Affichage {
    Affichage::default().vu_de(jour::aujourd_hui())
}

/// Un lieu distant montré, et ce que sa dernière lecture a rendu.
pub(super) struct AilleursMontre {
    pub(super) lieu: Ailleurs,
    /// Un geste y a mené, et aucun ne l'a arrêté : il se relit sans en attendre un autre.
    voulu: bool,
    /// Quand la lecture en cours est partie, à l'horloge de l'appli.
    depuis: Duration,
    /// `None` tant qu'aucune n'a fini, et pendant la suivante.
    lu: Option<Result<Lue, Panne>>,
    /// Les éléments cachés du dossier, lus et pas montrés : les montrer ne redemande rien à son hôte (R2630).
    caches: Vec<Entree>,
    /// L'heure de la dernière qui a tout lu, tant que sa liste se montre : rien ne surveille un lieu distant (R2222).
    pub(super) lu_a: Option<String>,
    /// Ceux d'un serveur ; rien ailleurs que dans leur vue.
    pub(super) conteneurs: Conteneurs,
    /// Celle de son volume, et vrai tant que l'hôte doit encore la dire.
    place: Option<Place>,
    place_attendue: bool,
    /// Ceux entre lesquels choisir, et le rang de celui que le clavier vise.
    telephones: Vec<Appareil>,
    telephone_vise: usize,
    /// Un terminal s'est ouvert chez ce serveur depuis la dernière lecture : c'est à elle d'être refaite.
    terminal_ouvert: bool,
}

impl AilleursMontre {
    pub(super) fn nouveau(lieu: Ailleurs) -> Self {
        Self {
            lieu,
            voulu: false,
            depuis: Duration::ZERO,
            lu: None,
            caches: Vec::new(),
            lu_a: None,
            conteneurs: Conteneurs::default(),
            place: None,
            place_attendue: false,
            telephones: Vec::new(),
            telephone_vise: 0,
            terminal_ouvert: false,
        }
    }

    /// Ce que dit une lecture qui dure.
    fn phrase_d_attente(&self) -> String {
        let Some(hote) = self.lieu.hote() else {
            return "Recherche du téléphone…".to_owned();
        };
        // Docker a sa propre connexion, neuve à chaque fois : ce qui dure, c'est elle.
        let joint = self.lieu.docker().is_none() && est_joint(&hote);
        match (&hote, joint) {
            (Hote::Serveur(alias), false) => format!("Connexion à {}…", alias.texte()),
            (Hote::Serveur(alias), true) => format!("Lecture chez {}…", alias.texte()),
            (Hote::Telephone(_), false) => "Connexion au téléphone…".to_owned(),
            (Hote::Telephone(_), true) => "Lecture du téléphone…".to_owned(),
            (Hote::Multimedia(nom), _) => format!("Lecture de {}…", nom.texte()),
        }
    }
}

/// Ce que propose un lieu distant : sous sa phrase, ou à côté d'elle dans la barre d'état quand sa liste se montre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoutonDAilleurs {
    AjouterTelephone,
    SeConnecter,
    Reessayer,
    Arreter,
    /// Une connexion ordinaire, où OpenSSH demande si ce serveur est le bon (R2206).
    OuvrirUnTerminal,
}

impl BoutonDAilleurs {
    pub fn texte(self) -> &'static str {
        match self {
            Self::SeConnecter => "Se connecter",
            Self::AjouterTelephone => "Ajouter un téléphone",
            Self::Reessayer => "Réessayer",
            Self::Arreter => "Arrêter",
            Self::OuvrirUnTerminal => "Ouvrir un terminal",
        }
    }
}

/// Ce qui s'en montre.
impl Panneau {
    fn ailleurs_montre(&self) -> Option<&AilleursMontre> {
        match &self.emplacement {
            Emplacement::Ailleurs(montre) => Some(montre),
            _ => None,
        }
    }

    fn ailleurs_montre_mut(&mut self) -> Option<&mut AilleursMontre> {
        match &mut self.emplacement {
            Emplacement::Ailleurs(montre) => Some(montre),
            _ => None,
        }
    }

    /// Pourquoi la dernière lecture de ce lieu distant n'a pas abouti. Ce que la liste montrait déjà y reste.
    pub fn panne(&self) -> Option<Panne> {
        self.ailleurs_montre()?.lu?.err()
    }

    /// Rien n'est lu de ce lieu : ce qu'il dit prend la place de la liste, recherche ou non.
    fn rien_de_lu(&self) -> bool {
        if self.docker().is_some() {
            return self.parc().is_none();
        }
        (self.tout.as_ref()).map_or_else(|| self.contenu().entrees().is_empty(), Vec::is_empty)
    }

    /// Le temps qu'il reste à la lecture d'un lieu distant avant de se dire ; nul quand elle dure. `None` sans lecture.
    pub fn attente_d_ailleurs(&self) -> Option<Duration> {
        let montre = self.ailleurs_montre()?;
        self.chargement.as_ref()?;
        let depuis = horloge::maintenant().saturating_sub(montre.depuis);
        Some(LECTURE_LONGUE.saturating_sub(depuis))
    }

    /// Ce que dit un lieu distant dont rien n'est lu ; vide pendant une lecture qui ne dure pas encore, `None` s'il s'est
    /// lu comme un dossier.
    pub fn message_d_ailleurs(&self) -> Option<String> {
        let montre = self.ailleurs_montre()?;
        if !self.rien_de_lu() {
            // Les conteneurs ont leur vue.
            return self.docker().map(|_| String::new());
        }
        let dit = match (self.attente_d_ailleurs(), montre.lu) {
            (Some(Duration::ZERO), _) => return Some(montre.phrase_d_attente()),
            (Some(_), _) => "",
            (None, None) if let Some(panne) = montre.conteneurs.panne => phrase_de_docker(panne),
            (None, Some(Err(panne))) => panne.phrase(),
            // Rien que des éléments cachés.
            (None, Some(Ok(Lue::Debut))) => TROP_GRAND,
            (None, Some(Ok(Lue::Entiere))) if montre.lieu.dossier().is_some() => return None,
            (None, Some(Ok(Lue::Entiere))) => "Quel téléphone ?",
            (None, None) => "Pas connecté",
        };
        Some(dit.to_owned())
    }

    /// Ce que la barre d'état dit d'un lieu distant dont la liste, elle, se montre : la lecture qui dure, ou pourquoi la
    /// dernière n'a pas abouti.
    pub fn note_d_ailleurs(&self) -> Option<String> {
        let montre = self.ailleurs_montre()?;
        if self.rien_de_lu() {
            return None;
        }
        match self.attente_d_ailleurs() {
            Some(Duration::ZERO) => Some(montre.phrase_d_attente()),
            Some(_) => None,
            None if montre.lu == Some(Ok(Lue::Debut)) => Some(TROP_GRAND.to_owned()),
            None => match self.panne_de_docker() {
                Some(panne) => Some(phrase_de_docker(panne).to_owned()),
                None => self.panne().map(|panne| panne.to_string()),
            },
        }
    }

    /// Une liste montrée malgré une panne n'a pas de « Réessayer » : F5 la relit, comme une autre. Sauf quand Docker refuse ce
    /// compte : F5 ne le redemande pas à `sudo`, ce bouton si.
    pub fn bouton_d_ailleurs(&self) -> Option<BoutonDAilleurs> {
        let montre = self.ailleurs_montre()?;
        match (self.attente_d_ailleurs(), montre.lu) {
            (Some(reste), _) => reste.is_zero().then_some(BoutonDAilleurs::Arreter),
            _ if !self.rien_de_lu() => matches!(
                montre.conteneurs.panne,
                Some(PanneDocker::Refuse | PanneDocker::SudoRefuse)
            )
            .then_some(BoutonDAilleurs::Reessayer),
            (None, None) if let Some(panne) = montre.conteneurs.panne => {
                Self::bouton_de_docker(panne, montre.terminal_ouvert)
            }
            // Réessayer n'y changerait rien tant que la clé retenue par ce PC est l'ancienne (R2206).
            (None, Some(Err(Panne::CleChangee) | Ok(_))) => None,
            (None, Some(Err(Panne::HoteInconnu))) if !montre.terminal_ouvert => {
                Some(BoutonDAilleurs::OuvrirUnTerminal)
            }
            (None, Some(Err(Panne::AucunAppareil | Panne::SansSdk)))
                if matches!(self.ailleurs(), Some(Ailleurs::QuelTelephone)) =>
            {
                Some(BoutonDAilleurs::AjouterTelephone)
            }
            (None, Some(Err(_))) => Some(BoutonDAilleurs::Reessayer),
            (None, None) => Some(BoutonDAilleurs::SeConnecter),
        }
    }

    /// L'utilisateur y répond aux questions d'OpenSSH : « Réessayer » prend la place du bouton.
    /// Rien si ce lieu s'est relu depuis `generation`.
    pub fn terminal_ouvert(&mut self, generation: u64) {
        if self.generation == generation
            && let Some(montre) = self.ailleurs_montre_mut()
        {
            montre.terminal_ouvert = true;
        }
    }

    /// Les téléphones entre lesquels choisir, à la place de la liste.
    pub fn telephones(&self) -> &[Appareil] {
        (self.ailleurs_montre()).map_or(&[], |montre| &montre.telephones)
    }

    /// Celui qu'Entrée ouvrirait.
    pub fn telephone_vise(&self) -> usize {
        self.ailleurs_montre().map_or(0, |m| m.telephone_vise)
    }

    /// Le clavier en vise un autre, à `pas` de là ; il s'arrête au premier et au dernier.
    pub fn viser_un_telephone(&mut self, pas: isize) {
        if let Some(montre) = self.ailleurs_montre_mut() {
            let dernier = montre.telephones.len().saturating_sub(1);
            montre.telephone_vise = montre
                .telephone_vise
                .saturating_add_signed(pas)
                .min(dernier);
        }
    }

    /// L'heure de la dernière lecture de ce lieu distant qui a tout lu.
    pub fn lu_a(&self) -> Option<&str> {
        self.ailleurs_montre()?.lu_a.as_deref()
    }

    /// La place du volume de ce lieu distant, si son hôte l'a dite.
    pub fn place_d_ailleurs(&self) -> Option<Place> {
        self.ailleurs_montre()?.place
    }

    /// Vrai si l'hôte doit encore dire la place de son volume.
    pub fn attend_la_place(&self) -> bool {
        (self.ailleurs_montre()).is_some_and(|montre| montre.place_attendue)
    }

    /// Vrai si la liste de ce lieu distant vient d'une lecture qui a tout lu.
    pub fn est_entier_ailleurs(&self) -> bool {
        (self.ailleurs_montre()).is_some_and(|montre| montre.lu_a.is_some())
    }

    /// Tous les éléments de ce lieu distant, même ceux que la recherche ou leur nom cache ; `None` si la dernière lecture n'a pas
    /// tout lu.
    pub(super) fn tout_ailleurs(&self) -> Option<Vec<Entree>> {
        let montre = self.ailleurs_montre()?;
        let entier = montre.lu_a.is_some() && self.panne().is_none();
        entier.then(|| {
            let mut tout = self.dans_le_dossier(<[Entree]>::to_vec);
            tout.extend_from_slice(&montre.caches);
            tout
        })
    }

    /// Ce que l'utilisateur vient d'ôter de cet hôte quitte son choix, avant même que la liste ne le sache : elle ne le lui
    /// changera pas, et l'avis qui dit ce qui est parti tient.
    pub fn lacher_les_partis(&mut self, change: &HoteChange) {
        let Some(ici) = self.lieu_distant() else {
            return;
        };
        let parti = |entree: &Entree| {
            let element = entree.ailleurs.as_ref();
            element.is_some_and(|element| change.est_parti(&ici.joindre(&element.nom)))
        };
        self.contenu.borrow_mut().choisir(|selection, liste| {
            let restent: Vec<_> = liste.iter().filter(|e| !parti(e)).cloned().collect();
            if restent.len() < liste.len() {
                selection.retirer_absents(&restent);
            }
        });
    }

    /// Vrai si l'onglet est dans un lieu distant qu'un geste a demandé (voir [`Self::vouloir_ailleurs`]).
    pub fn est_voulu_ailleurs(&self) -> bool {
        self.ailleurs_montre().is_some_and(|montre| montre.voulu)
    }
}

/// La lecture.
impl Panneau {
    /// Un geste mène à ce lieu distant : son hôte peut se joindre, maintenant et à chaque relecture. Rien sur ce PC.
    pub(super) fn vouloir_ailleurs(&mut self) {
        if let Some(montre) = self.ailleurs_montre_mut() {
            montre.voulu = true;
        }
    }

    /// L'hôte a dit son dossier de départ : l'onglet qui l'attendait y est, sans un pas de plus ; s'il y était déjà
    /// au pas d'avant, les deux n'en font qu'un. Vrai si c'est lui.
    pub(super) fn prendre_le_depart(&mut self, lieu: LieuDistant) -> bool {
        let Emplacement::Ailleurs(montre) = &mut self.emplacement else {
            return false;
        };
        let depart = Ailleurs::Depart(lieu.hote.clone());
        if montre.lieu != depart {
            return false;
        }
        montre.lieu = lieu.into();
        let neuf = Lieu {
            ailleurs: Some(montre.lieu.clone()),
            ..self.historique.actuel().cloned().unwrap_or_default()
        };
        self.historique.oublier_les_pas(
            |pas| pas.ailleurs.as_ref() == Some(&depart),
            &neuf,
            |a, b| a.meme_endroit(b) && a.recherche == b.recherche,
        );
        true
    }

    /// La lecture d'un lieu distant a fini. En échec, ce qui a été remis, ou se montrait avant elle, reste.
    pub(super) fn finir_ailleurs(&mut self, resultat: Result<Lue, Panne>) -> bool {
        let (Emplacement::Ailleurs(montre), Some(chargement)) =
            (&mut self.emplacement, self.chargement.take())
        else {
            return false;
        };
        montre.lu = Some(resultat);
        if let (Ok(lue), Some(_)) = (resultat, montre.lieu.dossier()) {
            montre.lu_a = (lue == Lue::Entiere).then(jour::heure);
            montre.place_attendue = true;
        }
        if resultat.is_ok() && chargement.lus.is_some() {
            montre.caches.clear();
        }
        self.version_du_dossier += 1;
        if resultat.is_ok() {
            if let Some(lus) = chargement.lus {
                let lus = self.sans_les_caches(lus);
                self.prendre_la_relecture(lus);
            }
            if chargement.relecture {
                // La liste a changé de toute façon.
                let _ = self.reposer();
            }
            self.poursuivre_la_recherche();
        }
        self.liste_changee();
        true
    }

    /// Ce que [`Panneau::lire`] fait d'un lieu distant : rien ne le surveille (R2222), et sans un geste, son hôte ne se
    /// joint pas.
    pub(super) fn lire_ailleurs(&mut self, relecture: bool) {
        self.suivi.repartir(self.generation, false);
        self.chargement = None;
        // Une liste déjà montrée attend la lecture entière.
        let lus = (relecture && !self.rien_de_lu()).then(Vec::new);
        let Emplacement::Ailleurs(montre) = &mut self.emplacement else {
            return;
        };
        if !montre.voulu {
            return;
        }
        montre.lu = None;
        montre.conteneurs.panne = None;
        if lus.is_none() {
            // Ce qui va se montrer n'est pas encore une liste entière.
            montre.lu_a = None;
            montre.caches.clear();
        }
        montre.place_attendue = false;
        montre.depuis = horloge::maintenant();
        montre.telephones.clear();
        montre.terminal_ouvert = false;
        self.chargement = Some(Chargement {
            depuis: Instant::now(),
            relecture,
            lus,
        });
        let (generation, courante) = (self.generation, self.courante.clone());
        if let Some(alias) = montre.lieu.docker() {
            return lire_docker(alias.clone(), generation, courante, self.retour.clone());
        }
        let Some(hote) = montre.lieu.hote() else {
            return chercher_les_telephones(generation, courante, self.retour.clone());
        };
        let demande = DemandeAilleurs {
            hote,
            dossier: montre.lieu.dossier().map(|lieu| lieu.chemin.clone()),
            tri: self.du_dossier.tri,
            limite: limite_a_plat(),
            generation,
        };
        lire_ailleurs(demande, courante, self.retour.clone());
    }

    /// Ce qui se montre de `lus` ; d'un dossier distant, le reste se garde de côté.
    pub(super) fn sans_les_caches(&mut self, lus: Vec<Entree>) -> Vec<Entree> {
        let voir = caches::montres();
        let Some(montre) = self.ailleurs_montre_mut() else {
            return lus;
        };
        let (montres, cotes): (Vec<_>, Vec<_>) =
            (lus.into_iter()).partition(|e| attr::est_montre(e.attributs, voir));
        montre.caches.extend(cotes);
        montres
    }

    /// Un onglet endormi n'en garde rien.
    pub(super) fn oublier_les_caches(&mut self) {
        if let Some(montre) = self.ailleurs_montre_mut() {
            montre.caches = Vec::new();
        }
    }

    /// « Fichiers cachés » a changé : un dossier distant les montre, ou non, sans rien redemander à son hôte.
    pub(super) fn retrier_les_caches(&mut self) {
        let tri = self.du_dossier.tri;
        let Some(montre) = self.ailleurs_montre_mut() else {
            return;
        };
        let mut cotes = mem::take(&mut montre.caches);
        let mut tous = self.dans_le_dossier(<[Entree]>::to_vec);
        if cotes.is_empty() && !tous.iter().any(|e| attr::est_cache(e.attributs)) {
            return;
        }
        trier(&mut cotes, &tri);
        fusionner(&mut tous, cotes, &tri);
        let montres = self.sans_les_caches(tous);
        self.prendre_la_relecture(montres);
        self.liste_changee();
    }

    /// « Arrêter » : la lecture en cours est laissée tomber, connexion comprise. Il faudra un geste pour joindre l'hôte.
    pub fn arreter_ailleurs(&mut self) {
        let Some(montre) = self.ailleurs_montre_mut() else {
            return;
        };
        match montre.lieu.docker() {
            Some(_) => montre.conteneurs.panne = Some(Panne::Arretee.into()),
            None => montre.lu = Some(Err(Panne::Arretee)),
        }
        montre.voulu = false;
        self.laisser_la_lecture();
        self.liste_changee();
    }

    /// Personne n'attend plus la lecture en cours.
    pub(super) fn laisser_la_lecture(&mut self) {
        self.generation = nouvelle_generation();
        self.courante.store(self.generation, Ordering::Relaxed);
        self.chargement = None;
    }

    pub(super) fn recevoir_la_place(&mut self, place: Option<Place>) -> bool {
        let Some(montre) = self.ailleurs_montre_mut() else {
            return false;
        };
        montre.place_attendue = false;
        mem::replace(&mut montre.place, place) != place
    }

    /// Un seul téléphone : l'onglet y va, sans un pas de plus. Plusieurs : ils se montrent à la place de la liste.
    pub(super) fn recevoir_les_telephones(
        &mut self,
        trouves: Result<Vec<Appareil>, Panne>,
    ) -> bool {
        let mut trouves = match trouves {
            Ok(trouves) => trouves,
            Err(panne) => return self.finir_ailleurs(Err(panne)),
        };
        retenir_les_telephones(trouves.iter().map(|t| (t.serie.clone(), t.nom.clone())));
        if trouves.len() > 1 {
            if let Some(montre) = self.ailleurs_montre_mut() {
                // D'office, le premier qui est prêt.
                let pret = trouves.iter().position(|t| t.panne.is_none());
                montre.telephone_vise = pret.unwrap_or(0);
                montre.telephones = trouves;
            }
            return self.finir_ailleurs(Ok(Lue::Entiere));
        }
        match trouves.pop() {
            None => self.finir_ailleurs(Err(Panne::AucunAppareil)),
            Some(Appareil {
                panne: Some(panne), ..
            }) => self.finir_ailleurs(Err(panne)),
            Some(seul) => {
                self.aller_au_telephone(seul);
                true
            }
        }
    }

    /// Le téléphone de ce rang, parmi ceux qui se montrent. Faux s'il n'y est plus.
    pub fn choisir_le_telephone(&mut self, rang: usize) -> bool {
        let choisi = self.telephones().get(rang).cloned();
        choisi
            .map(|choisi| self.aller_au_telephone(choisi))
            .is_some()
    }

    /// La question n'est pas un endroit où revenir : son pas devient le téléphone.
    fn aller_au_telephone(&mut self, telephone: Appareil) {
        let lieu = Lieu::ailleurs(Ailleurs::Depart(Hote::Telephone(telephone.serie)));
        self.historique.remplacer_actuel(lieu.clone());
        self.ouvrir(lieu);
    }

    /// Où mène l'élément de ce rang de la liste, s'il est un dossier distant, ou un lien vers un dossier.
    pub fn dossier_distant_de(&self, rang: usize) -> Option<Lieu> {
        let contenu = self.contenu();
        let element = contenu.entrees().get(rang)?.ailleurs.as_ref()?;
        let ici = self.lieu_distant()?;
        (element.est_dossier()).then(|| Lieu::ailleurs(ici.joindre(&element.nom)))
    }

    /// Montre `elements`, comme lus chez l'hôte.
    #[cfg(test)]
    pub fn montrer_ailleurs(&mut self, elements: Vec<Entree>) {
        assert!(self.lieu_distant().is_some(), "hors d'un lieu distant");
        self.composer(Apport::Dossier(elements));
        self.liste_changee();
    }

    /// Le dossier distant au-dessus, où celui que l'on quitte est choisi ; au-dessus de ses conteneurs, le serveur.
    pub(super) fn parent_distant(&self) -> Option<Lieu> {
        if let Some(alias) = self.docker() {
            // Comme le dit son chemin : le serveur, puis « Docker ».
            let racine = LieuDistant {
                hote: Hote::Serveur(alias.clone()),
                chemin: CheminDistant::racine(),
            };
            return Some(Lieu::ailleurs(racine));
        }
        let lieu = self.lieu_distant()?;
        let quitte = lieu.chemin.nom()?;
        Some(Lieu {
            choix: vec![en_liste(&quitte)],
            ..Lieu::ailleurs(lieu.parent()?)
        })
    }

    /// Vrai si l'onglet peut remonter d'un dossier.
    pub fn a_un_parent(&self) -> bool {
        match self.ailleurs() {
            Some(_) => self.parent_distant().is_some(),
            None => (self.dossier_de_l_onglet()).is_some_and(|d| chemin::parent(d).is_some()),
        }
    }
}

#[cfg(test)]
mod tests;
