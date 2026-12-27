//! Supprimer un dossier et ce qu'il contient, élément par élément : du fond vers le haut, sans jamais suivre un lien (R2216).
//!
//! En deux temps. [`recenser`] lit tout, sans rien changer : la boîte de confirmation en dit le nombre. [`effacer`] n'efface que les
//! noms recensés : un nom arrivé depuis reste, et son dossier avec lui. Mais un fichier remplacé depuis par un autre du même nom
//! part aussi : après une longue attente, c'est à l'appelant de recenser de nouveau.

use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::{CheminDistant, Genre, Panne};

use crate::Lointain;
use crate::effacement::{Efface, Effaces, sort_d_un_seul};

/// Au-delà, la mémoire ne suffirait plus : le dossier ne se supprime pas d'ici.
const ELEMENTS_MAX: usize = 1_000_000;
/// De même, pour la place de tous leurs chemins.
const OCTETS_MAX: usize = 256 << 20;

struct Element {
    /// Son vrai chemin.
    chemin: CheminDistant,
    est_un_dossier: bool,
}

/// Un dossier recensé.
pub struct Contenu {
    /// Le dossier, tel qu'il a été demandé.
    demande: CheminDistant,
    /// Chaque dossier avant ce qu'il contient, et le contenu de chacun d'un seul tenant.
    elements: Vec<Element>,
}

impl Contenu {
    /// Combien d'éléments, le dossier lui-même compris.
    pub fn nombre(&self) -> usize {
        self.elements.len()
    }

    /// Le vrai chemin de chaque élément, et s'il est un dossier.
    pub fn elements(&self) -> impl Iterator<Item = (&CheminDistant, bool)> {
        (self.elements.iter()).map(|e| (&e.chemin, e.est_un_dossier))
    }

    /// Un élément, sous le dossier tel qu'il a été demandé.
    fn montrer(&self, vrai: &CheminDistant) -> CheminDistant {
        let debut = self.elements[0].chemin.segments().count();
        let dessous = vrai.segments().skip(debut);
        dessous.fold(self.demande.clone(), |chemin, nom| chemin.joindre(&nom))
    }
}

/// Ce qu'[`effacer`] a fait.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suppression {
    pub effaces: usize,
    /// Pourquoi elle s'est arrêtée.
    pub panne: Option<Panne>,
    /// Ce qui reste, le dossier lui-même en dernier ; en tête, ceux dont rien ne dit s'ils sont partis, puis ce qui a été refusé.
    pub restes: Vec<CheminDistant>,
    /// Combien de `restes` sont en doute.
    pub incertains: usize,
    /// Pourquoi chacun de ceux qui les suivent a été refusé.
    pub refus: Vec<Panne>,
}

/// Lit tout ce que contient `dossier`, sans suivre aucun lien ni rien changer. Un seul élément qui ne se lit pas, et rien ne s'efface :
/// la panne est rendue. De même pour un lien, un dossier [protégé](Lointain::est_protege), celui où mène un clic sur l'hôte, ou ce
/// qui le porte ; et pour un volume monté là ou dedans, si l'hôte le dit : [`Panne::VolumeMonte`].
///
/// Trois choses ne se voient pas d'ici :
/// - un même disque monté deux fois (`mount --bind`) ;
/// - deux volumes à qui l'hôte donne le même numéro, comme 0 pour certains ;
/// - un élément dont l'hôte tait le nom, faute de pouvoir le regarder : un montage mort (`sshfs` coupé) à côté d'autres éléments. Ses
///   voisins s'effacent, puis son dossier résiste, avec lui.
///
/// `avance` reçoit le nombre d'éléments vus.
pub fn recenser(
    session: &mut dyn Lointain,
    dossier: &CheminDistant,
    jeton: &Jeton,
    avance: &mut dyn FnMut(usize),
) -> Result<Contenu, Panne> {
    recenser_au_plus(session, dossier, jeton, avance, OCTETS_MAX)
}

/// [`recenser`], tant que les chemins tiennent dans `octets_max`.
fn recenser_au_plus(
    session: &mut dyn Lointain,
    dossier: &CheminDistant,
    jeton: &Jeton,
    avance: &mut dyn FnMut(usize),
    octets_max: usize,
) -> Result<Contenu, Panne> {
    if session.etat(dossier, jeton)?.genre != Genre::Dossier {
        return Err(Panne::PasUnDossier);
    }
    let vrai = session.chemin_reel(dossier, jeton)?;
    let depart = session.depart(jeton)?;
    // Un dossier de départ absent ne protège rien, et n'empêche rien.
    let depart = match session.chemin_reel(&depart, jeton) {
        Err(Panne::Introuvable | Panne::LienSansFin | Panne::DroitRefuse) => None,
        depart => Some(depart?),
    };
    if dossier.est_de_premier_niveau()
        || session.est_protege(&vrai, jeton)?
        || depart.is_some_and(|depart| depart.est_dans(&vrai))
    {
        return Err(Panne::PremierNiveau);
    }
    // Celui de son dossier : un volume monté à sa place ne s'effacerait pas non plus, une fois vidé.
    let dessus = vrai.parent().ok_or(Panne::PremierNiveau)?;
    let volume = session.volume(&dessus, jeton)?;
    let mut elements = vec![Element {
        chemin: vrai,
        est_un_dossier: true,
    }];
    let (mut rang, mut octets) = (0, 0);
    while rang < elements.len() {
        if elements[rang].est_un_dossier {
            let ici = elements[rang].chemin.clone();
            let porte = session.volume(&ici, jeton)?;
            if volume.zip(porte).is_some_and(|(a, b)| a != b) {
                return Err(Panne::VolumeMonte);
            }
            let mut refus = None;
            let lu = session.lister(&ici, jeton, &mut |lot| {
                for entree in lot {
                    if entree.etat.genre == Genre::Illisible {
                        refus = Some(Panne::Autre);
                    }
                    let chemin = ici.joindre(&entree.nom);
                    octets += chemin.octets().len();
                    elements.push(Element {
                        chemin,
                        est_un_dossier: entree.etat.genre == Genre::Dossier,
                    });
                }
                if elements.len() > ELEMENTS_MAX || octets > octets_max {
                    refus = Some(Panne::NonPrisEnCharge);
                }
                avance(elements.len());
                match refus {
                    Some(_) => ControlFlow::Break(()),
                    None => ControlFlow::Continue(()),
                }
            });
            refus.map_or(lu, Err)?;
        }
        rang += 1;
    }
    Ok(Contenu {
        demande: dossier.clone(),
        elements,
    })
}

/// Efface ce qui a été recensé, et s'arrête au premier refus. `avance` reçoit le nombre d'éléments effacés.
pub fn effacer(
    session: &mut dyn Lointain,
    contenu: &Contenu,
    jeton: &Jeton,
    avance: &mut dyn FnMut(usize),
) -> Suppression {
    let mut fait = Suppression::default();
    let mut verifie = None;
    let a_la_fois = session.suppressions_a_la_fois();
    let elements: Vec<&Element> = contenu.elements.iter().rev().collect();
    let mut reste = &elements[..];
    let mut montrer = |element: &&Element| fait.restes.push(contenu.montrer(&element.chemin));
    while !reste.is_empty() {
        let (lot, suite) = reste.split_at(un_lot(reste, a_la_fois));
        let (sorts, arret) = effacer_un_lot(session, lot, &mut verifie, jeton);
        let ceux = |voulu: fn(&Efface) -> bool| {
            let siens = lot.iter().zip(&sorts).filter(move |(_, sort)| voulu(sort));
            siens.map(|(element, _)| element)
        };
        fait.effaces += ceux(|sort| matches!(sort, Efface::Parti | Efface::Absent)).count();
        avance(fait.effaces);
        let refus = sorts.iter().filter_map(|sort| match sort {
            Efface::Refuse(panne) => Some(*panne),
            _ => None,
        });
        fait.refus = refus.collect();
        fait.panne = arret.err().or(fait.refus.first().copied());
        if fait.panne.is_some() {
            fait.incertains = ceux(|sort| *sort == Efface::Incertain).count();
            ceux(|sort| *sort == Efface::Incertain).for_each(&mut montrer);
            ceux(|sort| matches!(sort, Efface::Refuse(_))).for_each(&mut montrer);
            ceux(|sort| matches!(sort, Efface::PasTente | Efface::Garde)).for_each(&mut montrer);
            suite.iter().for_each(&mut montrer);
            break;
        }
        reste = suite;
    }
    fait
}

/// Combien des premiers partent ensemble : des fichiers d'un même dossier, ou un dossier seul.
fn un_lot(reste: &[&Element], a_la_fois: usize) -> usize {
    let dossier = reste[0].chemin.parent();
    let voisins = reste
        .iter()
        .take(a_la_fois)
        .take_while(|element| !element.est_un_dossier && element.chemin.parent() == dossier);
    voisins.count().max(1)
}

/// `verifie` : le dernier dossier dont on a vu qu'il est toujours le même.
fn effacer_un_lot(
    session: &mut dyn Lointain,
    lot: &[&Element],
    verifie: &mut Option<CheminDistant>,
    jeton: &Jeton,
) -> Effaces {
    let tous = |sort| vec![sort; lot.len()];
    let Some(dossier) = lot[0].chemin.parent() else {
        return (tous(Efface::PasTente), Err(Panne::PremierNiveau));
    };
    if verifie.as_ref() != Some(&dossier) {
        // Remplacé entre-temps par un lien, il mènerait ailleurs.
        match session.chemin_reel(&dossier, jeton) {
            Ok(vrai) if vrai == dossier => *verifie = Some(dossier),
            Ok(_) => return (tous(Efface::PasTente), Err(Panne::AChange)),
            // Parti, avec tout ce qu'il contenait.
            Err(Panne::Introuvable) => return (tous(Efface::Absent), Ok(())),
            Err(panne) => return (tous(Efface::PasTente), Err(panne)),
        }
    }
    if lot[0].est_un_dossier {
        let (sort, fait) = sort_d_un_seul(session.supprimer_dossier_vide(&lot[0].chemin, jeton));
        return (vec![sort], fait);
    }
    let chemins: Vec<_> = lot.iter().map(|element| &element.chemin).collect();
    session.supprimer_fichiers(&chemins, None, jeton)
}

#[cfg(test)]
mod tests;
