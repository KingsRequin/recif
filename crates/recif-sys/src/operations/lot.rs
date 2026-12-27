//! Renommer plusieurs éléments ensemble, en deux étages au plus (R1713, R1714) : une opération de Windows par étage,
//! et au besoin une ou deux de plus, pour ce qui est resté entre ses deux noms. Le disque est relu avant chacune :
//! aucun nom pris ne s'écrase, et aucun « x (2) » ne reste.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use recif_core::annulation::{Faite, Inverse};
use recif_core::chemin::CleDeChemin;
use recif_core::citation::citer;
use recif_core::lot::{Paire, Place, etages, nom_provisoire, places};
use windows::Win32::UI::Shell::FILEOPERATION_FLAGS;
use windows_core::ComObject;

use super::bilan::erreur_interne;
use super::conduite::mener;
use super::mise_en_file::{Suivi, nom_deja_pris, pris_par_un_autre, refus_trop_long, trop_long};
use super::puits::Puits;
use super::rappel::Rappel;
use super::recolte::{Recolte, Sorte, nom_affiche, voisin};
#[cfg(test)]
use super::reglages_d_essai::{self, Moment};
use super::trace::{disparu, trace};
use super::{Annulation, Bilan, Demande, Options};
use crate::incidents;

/// Les deux étages, puis de quoi rendre deux fois leur ancien nom à ceux qui n'ont pas eu le nouveau.
const PASSES_MAX: usize = 4;

/// Mène `demande` si elle renomme un lot. Un refus avant de partir retient le lot entier (R1716) ; son inverse, lui,
/// rend tout ce qui peut l'être.
pub(super) fn mener_un_lot(
    demande: &Demande,
    options: &Options,
    drapeaux: FILEOPERATION_FLAGS,
    annulation: &Annulation,
    rappel: &Rc<Rappel>,
) -> Option<Bilan> {
    let (paires, retour) = match demande {
        Demande::RenommerEnLot { paires } => (paires, false),
        Demande::Inverse(Inverse::RenommerEnLot { paires }) => (paires, true),
        _ => return None,
    };
    let demandes: Vec<&Paire> = paires
        .iter()
        .filter(|(avant, apres)| avant != apres)
        .collect();
    let Depart {
        gardes,
        absents,
        erreurs,
        etages,
    } = Depart::prevoir(&demandes, retour);
    let elements = (demandes.iter().enumerate()).map(|(rang, (avant, apres))| Element {
        avant,
        apres,
        ici: avant.clone(),
        absent: absents.contains(&rang),
    });
    let mut lot = Lot {
        elements: elements.collect(),
        options,
        drapeaux,
        annulation,
        rappel,
        nombre: etages.iter().filter(|etage| !etage.is_empty()).count(),
        refuse: false,
        bilan: Bilan {
            erreurs,
            ..Bilan::default()
        },
    };
    let [premier, second] = etages;
    let premier = gardes.into_iter().zip(premier);
    let premier: Vec<_> = premier.map(|(rang, (_, vers))| (rang, vers)).collect();
    let carnet = options.carnet.as_deref();
    let note = carnet.filter(|_| !second.is_empty()).map(|carnet| {
        let etapes = premier
            .iter()
            .map(|(rang, vers)| (demandes[*rang], &**vers));
        carnet.noter(etapes.filter(|((_, apres), vers)| *vers != apres))
    });
    let note = match note.transpose() {
        Ok(note) => {
            lot.executer(premier);
            note
        }
        // Une coupure entre les deux étages perdrait les noms d'origine.
        Err(e) => {
            incidents::signaler(format_args!(
                "Un renommage en lot n'a pas pu se noter : {e}"
            ));
            lot.dire(
                "Récif n'a pas pu noter les noms d'origine, qu'une coupure aurait perdus.".into(),
            );
            None
        }
    };
    let bilan = lot.bilan();
    if let Some(carnet) = carnet {
        carnet.finir(note, &bilan);
    }
    Some(bilan)
}

/// Ce qui part, une fois le lot vérifié.
struct Depart {
    /// Le rang de chaque élément qui part, dans l'ordre du premier étage.
    gardes: Vec<usize>,
    /// Ceux qui n'existaient plus.
    absents: HashSet<usize>,
    erreurs: Vec<String>,
    etages: [Vec<Paire>; 2],
}

impl Depart {
    fn prevoir(demandes: &[&Paire], retour: bool) -> Self {
        let mut examen = Examen::de(demandes);
        examen.refuser_les_noms_pris(retour);
        let mut depart = examen.gardes();
        // Le nom provisoire d'un élément est parfois plus long que les deux siens.
        loop {
            let paires: Vec<Paire> = depart.iter().map(|&i| demandes[i].clone()).collect();
            let etages = etages(&paires, |avant, _| provisoire(avant));
            let trop_longs: Vec<usize> = (depart.iter().zip(&etages[0]))
                .filter(|(_, (_, vers))| trop_long(vers))
                .map(|(&i, _)| i)
                .collect();
            if !trop_longs.is_empty() {
                for i in trop_longs {
                    examen.refuser(i, refus_trop_long(&nom_affiche(&demandes[i].0)), retour);
                }
                depart = examen.gardes();
                continue;
            }
            let retenu = !retour && examen.refuses > 0;
            let (gardes, etages) = match retenu {
                true => Default::default(),
                false => (depart, etages),
            };
            return Self {
                gardes,
                absents: examen.absents,
                erreurs: examen.erreurs.into_iter().flatten().collect(),
                etages,
            };
        }
    }
}

/// Un nom provisoire que rien ne porte. Le rang ne se reprend jamais : deux lots menés à la fois n'ont pas le même.
fn provisoire(avant: &Path) -> PathBuf {
    static RANG: AtomicUsize = AtomicUsize::new(0);
    loop {
        let nom = nom_provisoire(std::process::id(), RANG.fetch_add(1, Ordering::Relaxed));
        let chemin = voisin(avant, nom.as_ref());
        if trace(&chemin).is_none() {
            return chemin;
        }
    }
}

fn cle(chemin: &Path) -> CleDeChemin {
    CleDeChemin::des_composants(chemin)
}

fn deja_pris((avant, apres): (&Path, &Path)) -> String {
    nom_deja_pris(&nom_affiche(avant), &nom_affiche(apres))
}

/// Ce qui empêche des éléments de partir.
struct Examen<'a> {
    demandes: &'a [&'a Paire],
    departs: HashMap<CleDeChemin, usize>,
    voulus: HashMap<CleDeChemin, usize>,
    /// Pourquoi chacun ne part pas.
    erreurs: Vec<Option<String>>,
    absents: HashSet<usize>,
    /// Combien restent alors qu'ils sont là.
    refuses: usize,
}

impl<'a> Examen<'a> {
    /// Ce qui se voit sans regarder qui tient les noms voulus.
    fn de(demandes: &'a [&'a Paire]) -> Self {
        let mut examen = Self {
            demandes,
            departs: HashMap::with_capacity(demandes.len()),
            voulus: HashMap::with_capacity(demandes.len()),
            erreurs: vec![None; demandes.len()],
            absents: HashSet::new(),
            refuses: 0,
        };
        for (i, (avant, _)) in demandes.iter().enumerate() {
            examen.departs.entry(cle(avant)).or_insert(i);
        }
        let mut contenus: HashMap<&Path, bool> = HashMap::new();
        for (i, (avant, apres)) in demandes.iter().enumerate() {
            let nom = nom_affiche(avant);
            // Il ne tient plus son nom, et ne retient personne.
            if trace(avant).is_none() {
                examen.erreurs[i] = Some(format!("{} n'existe plus.", citer(&nom)));
                examen.departs.remove(&cle(avant));
                examen.absents.insert(i);
                continue;
            }
            let dossier = avant.parent().unwrap_or(avant);
            let departs = &examen.departs;
            let contenu = *contenus
                .entry(dossier)
                .or_insert_with(|| dossier.ancestors().any(|d| departs.contains_key(&cle(d))));
            let refus = if apres.parent().map(cle) != avant.parent().map(cle) {
                format!("{} : un renommage ne change pas de dossier.", citer(&nom))
            } else if trop_long(avant) || trop_long(apres) {
                refus_trop_long(&nom)
            } else if examen.departs.get(&cle(avant)) != Some(&i) {
                format!("{} est deux fois dans le lot.", citer(&nom))
            } else if contenu {
                format!(
                    "{} : un dossier qui le contient est dans le même lot.",
                    citer(&nom)
                )
            } else if let Entry::Vacant(place) = examen.voulus.entry(cle(apres)) {
                place.insert(i);
                continue;
            } else {
                format!(
                    "{} : un autre élément du lot prend déjà le nom {}.",
                    citer(&nom),
                    citer(&nom_affiche(apres))
                )
            };
            examen.erreurs[i] = Some(refus);
            examen.refuses += 1;
        }
        examen
    }

    fn gardes(&self) -> Vec<usize> {
        let rangs = 0..self.demandes.len();
        rangs.filter(|&i| self.erreurs[i].is_none()).collect()
    }

    fn refuser_les_noms_pris(&mut self, retour: bool) {
        for i in self.gardes() {
            let (avant, apres) = self.demandes[i];
            // Un autre du lot le tient : il le quitte, s'il part.
            let tenant = self.departs.get(&cle(apres));
            let pris = match tenant {
                Some(&tenant) => tenant != i && self.erreurs[tenant].is_some(),
                None => pris_par_un_autre(avant, apres),
            };
            if pris {
                self.refuser(i, deja_pris((avant, apres)), retour);
            }
        }
    }

    /// `i` garde son nom : avec `cascade`, celui qui le voulait garde aussi le sien, et ainsi de suite.
    fn refuser(&mut self, i: usize, raison: String, cascade: bool) {
        let mut suivant = Some((i, raison));
        while let Some((i, raison)) = suivant.take() {
            if self.erreurs[i].is_some() {
                return;
            }
            self.erreurs[i] = Some(raison);
            self.refuses += 1;
            let attend = self.voulus.get(&cle(&self.demandes[i].0));
            suivant = attend
                .filter(|&&autre| cascade && autre != i)
                .map(|&autre| {
                    let (avant, apres) = self.demandes[autre];
                    (autre, deja_pris((avant, apres)))
                });
        }
    }
}

/// Un élément du lot, et où il en est.
struct Element<'a> {
    avant: &'a Path,
    apres: &'a Path,
    ici: PathBuf,
    /// Il n'existe plus, au départ ou en route : ce qui porte son nom à la fin est un autre.
    absent: bool,
}

impl Element<'_> {
    /// Il a le nom demandé, à la casse près si c'est Windows qui l'a changée.
    fn est_arrive(&self) -> bool {
        self.ici == self.apres
            || (cle(self.ici.as_path()) == cle(self.apres) && cle(self.avant) != cle(self.apres))
    }

    fn est_en_route(&self) -> bool {
        !self.absent && self.ici != self.avant && !self.est_arrive()
    }
}

struct Lot<'a> {
    elements: Vec<Element<'a>>,
    options: &'a Options,
    drapeaux: FILEOPERATION_FLAGS,
    annulation: &'a Annulation,
    rappel: &'a Rc<Rappel>,
    /// Combien d'étages sont prévus.
    nombre: usize,
    /// Une place s'est prise au dernier moment : la passe s'est arrêtée là.
    refuse: bool,
    /// Les erreurs et l'arrêt, au fil des passes.
    bilan: Bilan,
}

impl Lot<'_> {
    /// Mène le premier étage, `passe` (le rang de chaque élément, et où il va), puis ce qui reste à faire.
    fn executer(&mut self, mut passe: Vec<(usize, PathBuf)>) {
        let mut finir = true;
        for rang in 0..PASSES_MAX {
            if passe.is_empty() {
                return;
            }
            let menee = self.passer(rang, &passe, finir);
            // Le second étage est le dernier à donner un nom voulu pour finir : après lui, chacun rentre.
            finir = finir && menee && rang == 0;
            #[cfg(test)]
            reglages_d_essai::au_moment(Moment::AvantDeVoir(rang + 1));
            if rang == 0 && self.annulation.est_levee() {
                let en_route = self.elements.iter().any(Element::est_en_route);
                self.bilan.annulee |= en_route;
                finir = false;
            }
            if rang + 1 == PASSES_MAX {
                return;
            }
            if !finir && self.elements.iter().any(Element::est_en_route) {
                #[cfg(test)]
                reglages_d_essai::au_moment(Moment::Repit(rang + 1));
                thread::sleep(self.options.repit);
            }
            passe = self.suivante(finir);
        }
    }

    /// Ceux que quelqu'un a supprimés pendant qu'ils étaient entre leurs deux noms.
    fn retirer_les_disparus(&mut self) {
        for i in 0..self.elements.len() {
            let element = &mut self.elements[i];
            if element.est_en_route() && disparu(&element.ici) {
                element.absent = true;
                let nom = citer(&nom_affiche(element.avant));
                if !self.bilan.erreurs.iter().any(|e| e.starts_with(&nom)) {
                    self.dire(format!("{nom} n'existe plus."));
                }
            }
        }
    }

    /// Où vont maintenant ceux qui sont entre leurs deux noms.
    fn suivante(&mut self, finir: bool) -> Vec<(usize, PathBuf)> {
        self.retirer_les_disparus();
        let rangs = 0..self.elements.len();
        let en_route: Vec<usize> = rangs.filter(|&i| self.elements[i].est_en_route()).collect();
        let paires: Vec<Paire> = (en_route.iter())
            .map(|&i| (self.elements[i].avant.into(), self.elements[i].apres.into()))
            .collect();
        let places = places(&paires, finir, |chemin| trace(chemin).is_some());
        let mut passe = Vec::with_capacity(en_route.len());
        for ((i, (avant, apres)), place) in en_route.into_iter().zip(paires).zip(places) {
            if finir && place != Place::Voulu {
                self.dire(deja_pris((&avant, &apres)));
            }
            match place {
                Place::Voulu => passe.push((i, apres)),
                Place::Ancien => passe.push((i, avant)),
                Place::Ici => {}
            }
        }
        passe
    }

    /// Une opération de Windows. Faux si rien ne doit la suivre : arrêtée, ou en échec entier. Avec `finir`, elle
    /// s'arrête si on le demande ; sans, elle rend des noms, et va au bout même si le rappel a paniqué.
    fn passer(&mut self, rang: usize, passe: &[(usize, PathBuf)], finir: bool) -> bool {
        let (annulation, rappel) = match finir {
            true => (self.annulation.clone(), self.rappel.clone()),
            false if self.rappel.casse() => {
                (Annulation::new(), Rc::new(Rappel::new(Box::new(|_| {}))))
            }
            false => (Annulation::new(), self.rappel.clone()),
        };
        let recolte = Recolte::new(Sorte::RenommageEnLot);
        let puits = ComObject::new(Puits::new(recolte, annulation, rappel));
        puits.a_l_etage(rang.min(self.nombre.saturating_sub(1)), self.nombre);
        for &(i, _) in passe {
            let Element { avant, ici, .. } = &self.elements[i];
            puits.retenir_l_origine(ici, nom_affiche(avant));
        }
        let (options, drapeaux, elements) = (self.options, self.drapeaux, &self.elements);
        // Une panique ici laisserait des noms provisoires : elle finit la passe, pas le lot.
        let menee = incidents::intercepter("Renommage en lot", || {
            mener(options, drapeaux, &puits, &mut Suivi::default(), |file| {
                let renommer = |(i, vers): &(usize, PathBuf)| {
                    file.renommer(&elements[*i].ici, vers.file_name().unwrap_or_default());
                };
                #[cfg(test)]
                if reglages_d_essai::lire().a_l_envers {
                    passe.iter().rev().for_each(renommer);
                    return;
                }
                passe.iter().for_each(renommer);
                #[cfg(test)]
                reglages_d_essai::au_moment(Moment::AvantDAgir(rang));
            })
        });
        let Bilan {
            faite,
            erreurs,
            annulee,
            sautes,
            ..
        } = puits.prendre().bilan();
        self.refuse |= puits.a_refuse();
        self.situer(passe, faite);
        erreurs.into_iter().for_each(|erreur| self.dire(erreur));
        self.bilan.annulee |= annulee;
        self.bilan.sautes += sautes;
        menee.unwrap_or_else(|message| {
            self.dire(erreur_interne(&message));
            false
        })
    }

    /// Une fois chacune : un second essai du même élément répète la première.
    fn dire(&mut self, erreur: String) {
        if !self.bilan.erreurs.contains(&erreur) {
            self.bilan.erreurs.push(erreur);
        }
    }

    /// Où en est chaque élément de `passe`, d'après Windows, sinon d'après le disque.
    fn situer(&mut self, passe: &[(usize, PathBuf)], faite: Option<Faite>) {
        let dites = match faite {
            Some(Faite::RenommageEnLot { paires }) => paires,
            _ => Vec::new(),
        };
        let dites: HashMap<CleDeChemin, PathBuf> = (dites.into_iter())
            .map(|(de, vers)| (cle(&de), vers))
            .collect();
        for (i, vers) in passe {
            let element = &mut self.elements[*i];
            if let Some(rendu) = dites.get(&cle(&element.ici)) {
                // Le nom que Windows a donné compte, pas celui qui était demandé.
                element.ici = voisin(vers, rendu.file_name().unwrap_or_default());
                if cle(&element.ici) != cle(vers) && *vers == element.apres {
                    let refus = deja_pris((element.avant, element.apres));
                    self.dire(refus);
                }
            } else if disparu(&element.ici) && trace(vers).is_some() {
                element.ici = vers.clone();
            }
        }
    }

    /// Les noms quittés où il y a de nouveau quelque chose. Celui d'un élément arrivé peut l'être par un autre du lot :
    /// sa paire dit où il est, comme `provisoires` de celui qui est resté en route. Rien ne le dit de celui qui n'existe
    /// plus.
    fn repris(&self) -> Vec<PathBuf> {
        let arrives = self.elements.iter().filter(|e| e.est_arrive());
        let arrivees: HashSet<_> = arrives.map(|e| cle(&e.ici)).collect();
        let quittes = self.elements.iter().filter(|e| match e.est_arrive() {
            true => !arrivees.contains(&cle(e.avant)),
            false => e.absent,
        });
        (quittes.filter(|e| trace(e.avant).is_some()))
            .map(|e| e.avant.to_owned())
            .collect()
    }

    /// Une erreur par élément qui n'a pas son nouveau nom, et aucune pour ceux qui l'ont eu à un second essai.
    fn accorder_les_erreurs(&mut self) {
        let nom = |e: &Element| citer(&nom_affiche(e.avant));
        if !self.bilan.erreurs.is_empty() {
            let rates = self.elements.iter().filter(|e| !e.est_arrive());
            let rates: HashSet<String> = rates.map(nom).collect();
            let arrives = self.elements.iter().filter(|e| e.est_arrive());
            let arrives: Vec<String> = arrives.map(nom).filter(|n| !rates.contains(n)).collect();
            let a_un_nom = |erreur: &String| arrives.iter().any(|nom| erreur.starts_with(nom));
            self.bilan.erreurs.retain(|erreur| !a_un_nom(erreur));
        }
        if self.refuse && !self.bilan.annulee {
            let dites = self.bilan.erreurs.clone();
            let retenus = self
                .elements
                .iter()
                .filter(|e| !e.absent && e.ici == e.avant);
            let retenus = retenus.map(nom);
            let retenus = retenus.filter(|nom| !dites.iter().any(|e| e.starts_with(nom)));
            let arrete =
                |nom| format!("{nom} garde son nom : le renommage s'est arrêté avant lui.");
            self.bilan.erreurs.extend(retenus.map(arrete));
        }
    }

    fn bilan(mut self) -> Bilan {
        self.retirer_les_disparus();
        self.accorder_les_erreurs();
        let repris = self.repris();
        let mut paires = Vec::new();
        let mut restes = Vec::new();
        let mut provisoires = Vec::new();
        for element in self.elements {
            let avant = element.avant.to_owned();
            if element.absent {
                continue;
            }
            if element.est_arrive() {
                paires.push((avant, element.ici));
            } else if element.ici != avant {
                provisoires.push((avant, element.ici));
            } else if !disparu(&avant) {
                restes.push(avant);
            }
        }
        Bilan {
            avance: !(paires.is_empty() && provisoires.is_empty()),
            crees: paires.iter().map(|(_, apres)| apres.clone()).collect(),
            faite: (!paires.is_empty()).then_some(Faite::RenommageEnLot { paires }),
            restes,
            provisoires,
            repris,
            ..self.bilan
        }
    }
}
