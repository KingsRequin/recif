//! Des résultats justes après une opération de Récif. Everything met un instant à la voir : ce qu'elle a
//! touché se relit sur le disque tout de suite, et la recherche se relance une fois, un peu après la
//! dernière. Entre-temps le disque a raison : un étage ne ramène pas ce qui n'existe plus, et n'emporte pas
//! ce qui vient d'arriver ou de changer de nom.

mod relance;

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use recif_core::chemin::CleDeChemin;
use recif_core::depot::Dossiers;
use recif_core::entree::{Entree, attr, sous_dossier};
use recif_core::noms_suivis::{Deplacements, Suivi};
use recif_core::requete::{Endroit, est_technique};
use recif_core::tri::{Tri, trier};
use slint::Timer;

use super::{Etage, Resultats};
use crate::apercu::horloge;
use crate::caches;

/// Laissé à un disque qui n'a pas laissé relire un élément.
pub(in crate::panneau) const AVANT_DE_REDEMANDER: Duration = Duration::from_secs(10);

/// Ce que le disque a dit depuis, que les étages ne savent peut-être pas.
#[derive(Default)]
pub(super) struct Fraicheur {
    /// Montrés quoi qu'en disent la recherche et Everything : renommés ou arrivés depuis.
    tenus: HashSet<OsString>,
    /// Ils n'existent plus, eux ni ce qu'ils contenaient.
    disparus: HashSet<OsString>,
    /// Les renommages validés ici, de quel nom à quel nom : la surveillance peut les voir avant leur fin.
    valides: Vec<(OsString, OsString)>,
    /// Ce qu'un étage a contredit, à relire.
    a_relire: Vec<OsString>,
    /// Les disparus que la recherche rend, et que Windows n'a pas laissé relire : déjà redemandés une fois.
    mal_relus: HashSet<OsString>,
    /// Quand la recherche se relancera après une opération, à l'horloge de l'appli.
    echeance: Option<Duration>,
    /// Quand elle se relancera pour ce qui ne s'est pas laissé relire : à part, pour que la plus proche des
    /// deux sonne d'abord (R1220).
    seconde_chance: Option<Duration>,
    /// La fenêtre est revenue, et le disque se repose : la recherche se relancera après.
    revenue: bool,
    /// L'heure où la minuterie sonnera.
    armee: Option<Duration>,
    minuterie: Timer,
}

impl Fraicheur {
    /// La recherche change : ce qui était tenu ne l'est plus. Dans une autre portée, les noms s'écrivent
    /// autrement.
    pub(super) fn changer(&mut self, autre_portee: bool) {
        self.tenus.clear();
        self.valides.clear();
        if autre_portee {
            self.disparus.clear();
            self.mal_relus.clear();
        }
    }

    /// Une demande part, ou plus aucune : elle verra ce qui a changé avant le retour de la fenêtre, et ce
    /// qu'a fait une opération assez ancienne.
    pub(super) fn taire(&mut self) {
        self.revenue = false;
        let maintenant = horloge::maintenant();
        for echeance in [&mut self.echeance, &mut self.seconde_chance] {
            *echeance = echeance.filter(|&heure| heure > maintenant);
        }
        self.armee = None;
        self.minuterie.stop();
    }

    /// Windows n'a pas laissé relire ces éléments. Les disparus qu'un étage rend resteraient cachés : la
    /// recherche repartira une fois, plus tard, pour les redemander.
    fn redemander_plus_tard(&mut self, illisibles: Vec<OsString>) {
        if self.echeance.or(self.seconde_chance).is_some() {
            return;
        }
        let mut neufs = false;
        for nom in illisibles {
            neufs |= self.disparus.contains(&nom) && self.mal_relus.insert(nom);
        }
        if neufs {
            self.seconde_chance = Some(horloge::maintenant() + AVANT_DE_REDEMANDER);
        }
    }

    pub(super) fn tient(&self, nom: &OsStr) -> bool {
        self.tenus.contains(nom)
    }

    /// Ce qui n'existe plus ; `None` si tout est là.
    pub(super) fn disparus(&self) -> Option<Sous> {
        (!self.disparus.is_empty()).then(|| Sous::de(self.disparus.iter()))
    }
}

/// Des chemins ou des noms, et tout ce qui est dessous.
pub(super) struct Sous {
    eux_memes: HashSet<CleDeChemin>,
    dossiers: Dossiers,
}

impl Sous {
    fn de<'a>(noms: impl Iterator<Item = &'a OsString> + Clone) -> Self {
        Self {
            eux_memes: noms.clone().map(CleDeChemin::de).collect(),
            dossiers: Dossiers::de(noms.map(Path::new)),
        }
    }

    pub(super) fn contient(&self, nom: &OsStr) -> bool {
        self.eux_memes.contains(&CleDeChemin::de(nom)) || self.dossiers.contiennent(Path::new(nom))
    }
}

impl Etage {
    /// Garde les entrées qui passent `garder` ; combien s'en vont.
    fn garder(&mut self, garder: impl FnMut(&Entree) -> bool) -> usize {
        let avant = self.entrees.len();
        self.entrees.retain(garder);
        let partis = avant - self.entrees.len();
        self.total = self.total.map(|n| n.saturating_sub(partis as u32));
        partis
    }

    fn ajouter(&mut self, entrees: impl IntoIterator<Item = Entree>, tri: &Tri) {
        let avant = self.entrees.len();
        self.entrees.extend(entrees);
        let arrives = self.entrees.len() - avant;
        if arrives > 0 {
            self.total = self.total.map(|n| n.saturating_add(arrives as u32));
            trier(&mut self.entrees, tri);
        }
    }
}

impl Resultats {
    /// `neuf` remplace `ancien` : il perd ce qui n'existe plus, et garde ce qui est tenu. Ce qu'il en
    /// ignorait se relira.
    pub(super) fn corriger(&mut self, neuf: &mut Etage, ancien: Option<&Etage>, tri: &Tri) {
        let fraicheur = &mut self.fraicheur;
        if !fraicheur.disparus.is_empty() {
            let mut revenus = HashSet::new();
            let disparus = Sous::de(fraicheur.disparus.iter());
            neuf.garder(|e| {
                let parti = disparus.contient(&e.nom);
                if parti {
                    revenus.insert(CleDeChemin::de(&e.nom));
                    let dossiers = Path::new(&e.nom).ancestors().skip(1);
                    revenus.extend(dossiers.map(CleDeChemin::de));
                }
                !parti
            });
            let contredits = fraicheur.disparus.iter();
            let contredits = contredits.filter(|nom| revenus.contains(&CleDeChemin::de(nom)));
            fraicheur.a_relire.extend(contredits.cloned());
        }
        if let Some(ancien) = ancien.filter(|_| !fraicheur.tenus.is_empty()) {
            let rendus: HashSet<_> = neuf.entrees.iter().map(|e| e.nom.as_os_str()).collect();
            let manque =
                |e: &&Entree| fraicheur.tenus.contains(&e.nom) && !rendus.contains(&*e.nom);
            let manquants: Vec<Entree> = ancien.entrees.iter().filter(manque).cloned().collect();
            fraicheur
                .a_relire
                .extend(manquants.iter().map(|e| e.nom.clone()));
            neuf.ajouter(manquants, tri);
        }
        // Un élément arrivé entre-temps a pu être mis à un autre étage que le sien.
        if !fraicheur.tenus.is_empty() {
            let rendus: HashSet<_> = neuf.entrees.iter().map(|e| e.nom.as_os_str()).collect();
            for autre in self.etages.iter_mut().filter(|e| e.endroit != neuf.endroit) {
                autre.garder(|e| !rendus.contains(&*e.nom));
            }
        }
    }

    /// Un étage qu'Everything ne rend plus ne garde que ce qui est tenu. Vrai s'il en reste.
    pub(super) fn reduire(&mut self, etage: &mut Etage) -> bool {
        let fraicheur = &mut self.fraicheur;
        etage.entrees.retain(|e| fraicheur.tenus.contains(&e.nom));
        etage.total = Some(etage.entrees.len() as u32);
        fraicheur
            .a_relire
            .extend(etage.entrees.iter().map(|e| e.nom.clone()));
        !etage.entrees.is_empty()
    }

    /// Le renommage de l'élément `nom` s'ouvre : sa ligne reste jusqu'à une autre recherche.
    pub(in crate::panneau) fn tenir(&mut self, nom: &OsStr) {
        self.fraicheur.tenus.insert(nom.to_os_string());
    }

    /// L'élément `ancien` va s'appeler `nouveau` : sa ligne restera, même s'il ne correspond plus.
    pub(in crate::panneau) fn attendre_le_renommage(&mut self, ancien: &OsStr, nouveau: OsString) {
        let valides = &mut self.fraicheur.valides;
        valides.push((ancien.to_os_string(), nouveau));
    }

    /// Le dossier montré dit `ancien` devenu `nouveau` : tenu, si le renommage a été validé ici.
    pub(in crate::panneau) fn voir_un_renommage(&mut self, ancien: &OsStr, nouveau: &OsStr) {
        let mut valides = self.fraicheur.valides.iter();
        if valides.any(|(a, n)| a == ancien && n == nouveau) {
            self.tenir(nouveau);
        }
    }

    /// F5 : la liste redevient ce que la recherche rend.
    pub(in crate::panneau) fn ne_plus_rien_tenir(&mut self) {
        self.fraicheur.tenus.clear();
        self.fraicheur.valides.clear();
    }

    /// Ces noms n'existent plus : eux et ce qu'ils contenaient quittent les étages. Vrai si ce qui se
    /// montre change.
    fn perdre(&mut self, noms: &[OsString]) -> bool {
        let partis = Sous::de(noms.iter());
        self.fraicheur.tenus.retain(|nom| !partis.contient(nom));
        for nom in noms {
            self.fraicheur.mal_relus.remove(nom);
        }
        self.fraicheur.disparus.extend(noms.iter().cloned());
        let mut change = false;
        for etage in &mut self.etages {
            change |= etage.garder(|e| !partis.contient(&e.nom)) > 0;
        }
        change
    }

    /// Les étages suivent `deplacements` ; `dossier` : celui d'où partent leurs noms, s'ils ne sont pas
    /// entiers. Rend l'ancien nom et le nouveau de chaque élément qui en a changé, et vrai si l'un d'eux
    /// est sorti.
    fn suivre(
        &mut self,
        deplacements: &Deplacements,
        dossier: Option<&Path>,
        tri: &Tri,
    ) -> (HashMap<OsString, OsString>, bool) {
        let suivis = deplacements.dans(dossier);
        let mut renommes = HashMap::new();
        let mut sortis = false;
        let tenus = std::mem::take(&mut self.fraicheur.tenus);
        let mut tenus: Vec<OsString> = tenus.into_iter().collect();
        suivis.suivre_tous(&mut tenus);
        self.fraicheur.tenus.extend(tenus);
        for (ancien, nouveau) in std::mem::take(&mut self.fraicheur.valides) {
            if suivis.suivre(&ancien) == Suivi::Devient(nouveau.clone()) {
                self.fraicheur.tenus.insert(nouveau.clone());
            }
            // La surveillance du dossier montré ne l'a peut-être pas encore vu.
            self.fraicheur.valides.push((ancien, nouveau));
        }
        let mut etages = std::mem::take(&mut self.etages);
        for etage in &mut etages {
            let avant = renommes.len();
            sortis |= etage.garder(|e| suivis.suivre(&e.nom) != Suivi::Sort) > 0;
            for entree in &mut etage.entrees {
                if let Suivi::Devient(nouveau) = suivis.suivre(&entree.nom) {
                    let ancien = std::mem::replace(&mut entree.nom, nouveau.clone());
                    renommes.insert(ancien, nouveau);
                    if !self.correspond(entree) {
                        self.fraicheur.tenus.insert(entree.nom.clone());
                    }
                }
            }
            if renommes.len() > avant {
                // Ce qu'un déplacement a remplacé portait déjà ce nom.
                let mut vus = HashSet::new();
                etage.garder(|e| vus.insert(CleDeChemin::de(&e.nom)));
                trier(&mut etage.entrees, tri);
            }
        }
        self.etages = etages;
        if let Some(parcours) = &mut self.repli.parcours {
            parcours.suivre(&suivis);
            self.noter_ce_qui_se_montre();
        }
        (renommes, sortis)
    }

    /// Ce que le disque dit de ces noms remplace ce que les étages en disaient. `dossier` : celui que la
    /// liste montre ; à plat, sa vue tient lieu d'étages. Sans lui, chaque nom est un chemin entier. Vrai si
    /// ce qui se montre change.
    fn mettre_a_jour(
        &mut self,
        presents: Vec<(OsString, Entree)>,
        dossier: Option<&Path>,
        a_plat: bool,
        tri: &Tri,
    ) -> bool {
        let dossier = dossier.unwrap_or(Path::new(""));
        let voir_caches = caches::montres();
        let ici = !self.partout();
        let mut relus: HashMap<CleDeChemin, Entree> = HashMap::new();
        for (nom, mut entree) in presents {
            if self.fraicheur.disparus.remove(&nom) {
                self.fraicheur.mal_relus.remove(&nom);
                // Un dossier revenu ramène ce qu'il contient.
                self.fraicheur
                    .echeance
                    .get_or_insert_with(horloge::maintenant);
            }
            entree.nom = match sous_dossier(&nom) {
                Some(dossier) => Path::new(dossier).join(&entree.nom).into(),
                None => entree.nom,
            };
            relus.insert(CleDeChemin::de(&nom), entree);
        }
        let mut change = false;
        let mut etages = std::mem::take(&mut self.etages);
        for etage in &mut etages {
            let mut touche = false;
            let partis = etage.garder(|e| match relus.get(&CleDeChemin::de(&e.nom)) {
                Some(relu) => self.se_montre(relu, voir_caches),
                None => true,
            });
            for entree in &mut etage.entrees {
                if let Some(relu) = relus.remove(&CleDeChemin::de(&entree.nom)) {
                    // Le disque ne dit pas la taille d'un dossier.
                    let connue = relu.taille_connue().is_none() && entree.est_dossier;
                    let relu = Entree {
                        endroit: entree.endroit,
                        taille: if connue { entree.taille } else { relu.taille },
                        ..relu
                    };
                    touche |= relu != *entree;
                    *entree = relu;
                }
            }
            if touche {
                trier(&mut etage.entrees, tri);
            }
            change |= touche || partis > 0;
        }
        self.etages = etages;
        if !self.demande() || ici && a_plat {
            return change;
        }
        for entree in relus.into_values() {
            // Le dossier même a sa surveillance.
            let du_dossier = ici && sous_dossier(&entree.nom).is_none();
            if du_dossier || !self.se_montre(&entree, voir_caches) {
                continue;
            }
            let technique = est_technique(&dossier.join(&entree.nom));
            let endroit = match (ici, technique) {
                (true, true) if est_technique(dossier) => Endroit::SousDossiers,
                (_, true) => Endroit::Technique,
                (true, false) => Endroit::SousDossiers,
                (false, false) => Endroit::Courant,
            };
            self.fraicheur.tenus.insert(entree.nom.clone());
            let entree = Entree { endroit, ..entree };
            self.etage_mut(endroit).ajouter([entree], tri);
            change = true;
        }
        if change {
            self.noter_ce_qui_se_montre();
        }
        change
    }

    fn se_montre(&self, entree: &Entree, voir_caches: bool) -> bool {
        attr::est_montre(entree.attributs, voir_caches)
            && (self.fraicheur.tient(&entree.nom) || self.correspond(entree))
    }

    pub(super) fn etage_mut(&mut self, endroit: Endroit) -> &mut Etage {
        let rang = match self.etages.binary_search_by_key(&endroit, |e| e.endroit) {
            Ok(rang) => rang,
            Err(rang) => {
                let vide = Etage {
                    endroit,
                    total: Some(0),
                    entrees: Vec::new(),
                    generation: self.generation,
                };
                self.etages.insert(rang, vide);
                rang
            }
        };
        &mut self.etages[rang]
    }
}
