//! Lister ce qu'une copie va prendre chez l'hôte, en entier, avant le premier octet : l'hôte peut mentir, boucler ou ne jamais
//! finir, et tout ce qui se garde de lui est borné.

use std::ffi::OsStr;
use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::arrivee::noms_d_arrivee;
use recif_core::distant::{CheminDistant, Defaut, Etat, Genre, NomDistant, Panne};
use recif_core::extraction::{Borne, Bornes, Compte, PROFONDEUR_MAX};
use recif_distant::Lointain;

use super::super::archives::suivi::{Arret, ECHEC_INTERNE, PAS_DE_PLACE, Suivi};
use super::arbre::{Arbre, DEJA_PRIS, Element, Quoi};

/// Ce que l'arbre peut prendre de mémoire, au plus.
const MEMOIRE_MAX: u64 = 32 << 20;
/// Ce qu'un élément y prend en plus de ses noms.
const D_UN_ELEMENT: u64 = size_of::<Element>() as u64;
/// Ce que prennent, le temps de nommer un dossier, les listes de ses éléments, au plus ; et ce que chacun y compte, sans son
/// nom puis en fois son nom : la liste reçue, les noms corrigés, leurs clés, et ce qui en sort.
const TRAVAIL_MAX: u64 = 96 << 20;
const TRAVAIL_D_UN_ELEMENT: u64 = 320;
const TRAVAIL_DU_NOM: u64 = 6;

pub(super) const UN_LIEN: &str = "C'est un lien : Récif ne les suit pas.";
const SPECIAL: &str = "Ce n'est ni un fichier, ni un dossier.";
pub(super) const TROP_D_ELEMENTS: &str =
    "Il y a trop d'éléments à copier d'un coup : prends-en une partie à la fois.";
pub(super) const TROP_PROFOND: &str = "Ces dossiers s'emboîtent trop profondément.";

/// Liste un arbre, dans ses bornes : une seule vaut pour tout ce qui est demandé.
pub(super) struct Listeur<'a, 'b> {
    pub lointain: &'a mut dyn Lointain,
    pub jeton: &'a Jeton,
    pub suivi: &'a mut Suivi<'b>,
    compte: Compte,
    arbre: Arbre,
}

impl<'a, 'b> Listeur<'a, 'b> {
    pub fn nouveau(
        lointain: &'a mut dyn Lointain,
        jeton: &'a Jeton,
        suivi: &'a mut Suivi<'b>,
        bornes: Bornes,
    ) -> Self {
        // Rien n'est comprimé ici : ce que dit l'hôte se lit tel quel.
        let bornes = Bornes {
            noms: MEMOIRE_MAX,
            ..bornes.sans_taux()
        };
        Self {
            lointain,
            jeton,
            suivi,
            compte: Compte::new(&bornes, 0),
            arbre: Arbre::default(),
        }
    }

    /// L'arbre de ces éléments de `de`, sauf ceux de premier niveau que `ecarter` ne veut pas, par leur nom d'arrivée ; et
    /// combien il en a écarté.
    pub fn lister(
        mut self,
        de: &CheminDistant,
        noms: &[NomDistant],
        ecarter: impl Fn(&OsStr) -> bool,
    ) -> Result<(Arbre, usize), Arret> {
        let mut choisis = Vec::with_capacity(noms.len());
        for nom in noms {
            compter(&mut self.compte, nom).map_err(phrase)?;
            match self.lointain.etat(&de.joindre(nom), self.jeton) {
                Ok(etat) => choisis.push((nom.clone(), etat)),
                Err(panne) => {
                    self.survivre(panne)?;
                    self.arbre.rater(None, nom, panne.phrase().into());
                }
            }
            self.suivi.passer(0, None);
        }
        let ecartes = self.ranger(None, choisis, ecarter)?;
        let mut rang = 0;
        while rang < self.arbre.elements.len() {
            if self.arbre.elements[rang].quoi.est_un_dossier() {
                self.ouvrir(de, rang)?;
            }
            rang += 1;
        }
        Ok((self.arbre, ecartes))
    }

    /// Une panne après laquelle l'hôte répond encore ; les autres arrêtent tout.
    fn survivre(&self, panne: Panne) -> Result<(), Arret> {
        match panne {
            Panne::Arretee => Err(self.suivi.arret()),
            panne if panne.ferme_la_session() => Err(Arret::Echec(panne.phrase().to_owned())),
            _ => Ok(()),
        }
    }

    /// Range ce que contient le dossier de ce `rang`.
    fn ouvrir(&mut self, de: &CheminDistant, rang: usize) -> Result<(), Arret> {
        let chemin = self.arbre.la_bas(de, rang);
        let mut lus = Vec::new();
        let mut borne = None;
        let mut travail = 0_u64;
        let (compte, suivi) = (&mut self.compte, &mut *self.suivi);
        let fin = (self.lointain).lister(&chemin, self.jeton, &mut |lot| {
            suivi.passer(0, None);
            for entree in lot {
                let du_nom = TRAVAIL_DU_NOM * entree.nom.octets().len() as u64;
                travail += TRAVAIL_D_UN_ELEMENT + du_nom;
                let compte = match travail > TRAVAIL_MAX {
                    true => Err(Borne::Memoire),
                    false => compter(compte, &entree.nom),
                };
                if let Err(depassee) = compte {
                    borne = Some(depassee);
                    return ControlFlow::Break(());
                }
                lus.push((entree.nom, entree.etat));
            }
            ControlFlow::Continue(())
        });
        if let Some(borne) = borne {
            return Err(phrase(borne));
        }
        if !lus.is_empty() && self.arbre.lignee(rang).count() >= PROFONDEUR_MAX {
            return Err(phrase(Borne::Profondeur));
        }
        if let Err(panne) = fin {
            self.survivre(panne)?;
            let element = &self.arbre.elements[rang];
            if element.parent.is_none() && lus.is_empty() {
                self.arbre.abandonner(rang, panne.phrase());
                return Ok(());
            }
            // Il arrive avec ce qu'il a donné.
            self.arbre.incomplets.insert(rang);
            (self.arbre).signaler(rang, Defaut::Incomplet, panne.phrase());
        }
        self.ranger(Some(rang), lus, |_| false).map(drop)
    }

    /// Nomme et ajoute les éléments d'un même dossier ; rend combien `ecarter` en a refusé.
    fn ranger(
        &mut self,
        parent: Option<usize>,
        lus: Vec<(NomDistant, Etat)>,
        ecarter: impl Fn(&OsStr) -> bool,
    ) -> Result<usize, Arret> {
        let arbre = &mut self.arbre;
        let mut noms = Vec::with_capacity(lus.len());
        let mut quoi = Vec::with_capacity(lus.len());
        for (nom, etat) in lus {
            let vu = match etat.genre {
                Genre::Dossier => Quoi::Dossier {
                    modifie: etat.modifie,
                },
                Genre::Fichier => Quoi::Fichier {
                    taille: etat.taille,
                    modifie: etat.modifie,
                },
                // Jamais suivis, jamais lus (R2220).
                Genre::Lien => {
                    arbre.liens += 1;
                    arbre.incomplets.extend(parent);
                    arbre.manquer(parent, &nom, Defaut::Lien, UN_LIEN.into());
                    continue;
                }
                Genre::Special => {
                    arbre.speciaux += 1;
                    arbre.incomplets.extend(parent);
                    arbre.manquer(parent, &nom, Defaut::Special, SPECIAL.into());
                    continue;
                }
                Genre::Illisible => {
                    arbre.rater(parent, &nom, Panne::DroitRefuse.phrase().into());
                    continue;
                }
            };
            noms.push((nom, vu.est_un_dossier()));
            quoi.push(vu);
        }
        let arrivants = noms_d_arrivee(&noms);
        let mut ecartes = 0;
        for (((nom, _), quoi), arrivant) in noms.into_iter().zip(quoi).zip(arrivants) {
            if ecarter(&arrivant.nom) {
                ecartes += 1;
                arbre.manquer(parent, &nom, Defaut::Ignore, DEJA_PRIS.into());
                continue;
            }
            if let Quoi::Fichier { taille, .. } = quoi {
                self.compte.ecrire(taille).map_err(phrase)?;
                arbre.octets = arbre.octets.saturating_add(taille);
            }
            let corrige = arrivant.corrige.then(|| arrivant.nom.into_boxed_os_str());
            if let Some(corrige) = &corrige {
                (self.compte.garder(corrige.len() as u64)).map_err(phrase)?;
            }
            arbre.elements.push(Element {
                parent,
                nom,
                corrige,
                quoi,
            });
        }
        Ok(ecartes)
    }
}

/// Un élément de plus, et ce qu'il va prendre de mémoire.
fn compter(compte: &mut Compte, nom: &NomDistant) -> Result<(), Borne> {
    compte.entree()?;
    compte.garder(D_UN_ELEMENT + nom.octets().len() as u64)
}

fn phrase(borne: Borne) -> Arret {
    let phrase = match borne {
        Borne::Place => PAS_DE_PLACE,
        Borne::Entrees | Borne::Memoire => TROP_D_ELEMENTS,
        Borne::Profondeur => TROP_PROFOND,
        // Seule une archive les a.
        Borne::Taux | Borne::FluxCaches => ECHEC_INTERNE,
    };
    Arret::Echec(phrase.to_owned())
}
