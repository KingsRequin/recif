//! La recherche fictive, parmi les éléments que l'essai a donnés, aussitôt ou quand il répond lui-même.

use std::fmt;
use std::io;
use std::path::Path;

use recif_core::entree::{Entree, attr};
use recif_core::requete::{Endroit, Portee, Recherche};
use recif_core::texte::Motif;

use super::{Fictif, PANNE_DE_LANCEMENT};
use crate::ouvriers::Retour;
use crate::ouvriers::parcours::BilanDuParcours;
use crate::ouvriers::recherche::{DemandeRecherche, Echec, Sans, Trouvailles};

/// Une recherche demandée, à laquelle l'essai répond.
pub struct RechercheRetenue {
    pub demande: DemandeRecherche,
    retour: Retour<Trouvailles>,
}

impl fmt::Debug for RechercheRetenue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("RechercheRetenue")
            .field(&self.demande)
            .finish_non_exhaustive()
    }
}

/// Un lancement d'Everything, que l'essai fait aboutir ou non.
pub struct LancementRetenu {
    pub attendu: Box<dyn Fn() -> bool + Send>,
    pub retour: Retour<io::Result<()>>,
}

impl fmt::Debug for LancementRetenu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LancementRetenu")
    }
}

#[cfg_attr(not(test), expect(dead_code, reason = "seuls les tests échouent"))]
impl RechercheRetenue {
    /// Rend un étage, qu'il soit encore attendu ou non : le vrai ouvrier peut se faire doubler.
    pub fn rendre(&self, endroit: Endroit, total: u32, entrees: Vec<Entree>, finie: bool) {
        let entrees = (entrees.into_iter())
            .map(|e| Entree { endroit, ..e })
            .collect();
        (self.retour)(Trouvailles::Etage {
            onglet: self.demande.onglet,
            generation: self.demande.generation,
            endroit,
            total,
            entrees,
            finie,
        });
    }

    /// Everything ne répond pas.
    pub fn sans(&self, sans: Sans) {
        (self.retour)(Trouvailles::Sans {
            onglet: self.demande.onglet,
            generation: self.demande.generation,
            sans,
        });
    }

    /// Un lot du parcours, chaque élément à son étage.
    pub fn lot(&self, entrees: Vec<Entree>) {
        (self.retour)(Trouvailles::Lot {
            onglet: self.demande.onglet,
            generation: self.demande.generation,
            entrees,
        });
    }

    /// La fin du parcours.
    pub fn parcouru(&self, bilan: BilanDuParcours) {
        (self.retour)(Trouvailles::Parcouru {
            onglet: self.demande.onglet,
            generation: self.demande.generation,
            bilan,
        });
    }

    pub fn echouer(&self, echec: Echec) {
        (self.retour)(Trouvailles::Echec {
            onglet: self.demande.onglet,
            generation: self.demande.generation,
            echec,
        });
    }
}

impl Fictif {
    pub(in crate::exterieur) fn chercher(
        &self,
        demande: DemandeRecherche,
        retour: Retour<Trouvailles>,
    ) {
        let recherche = RechercheRetenue { demande, retour };
        if self.retenir_les_recherches.get() {
            self.recherches.borrow_mut().push(recherche);
            return;
        }
        let trouves = self.trouves(&recherche.demande);
        let (techniques, courants): (Vec<_>, Vec<_>) =
            (trouves.into_iter()).partition(|e| e.endroit == Endroit::Technique);
        let premier = match recherche.demande.recherche.portee {
            Portee::Ici => Endroit::SousDossiers,
            Portee::Partout => Endroit::Courant,
        };
        if let Some(sans) = self.sans_everything.get() {
            recherche.sans(sans);
            if recherche.demande.recherche.portee == Portee::Ici {
                let endroit = |endroit| move |e| Entree { endroit, ..e };
                let courants = courants.into_iter().map(endroit(premier));
                let techniques = techniques.into_iter().map(endroit(Endroit::Technique));
                recherche.lot(courants.chain(techniques).collect());
                recherche.parcouru(self.parcours.get());
            }
            return;
        }
        for (endroit, mut trouves) in [(premier, courants), (Endroit::Technique, techniques)] {
            let total = trouves.len() as u32;
            trouves.truncate(self.trouves_au_plus.get().unwrap_or(usize::MAX));
            recherche.rendre(endroit, total, trouves, endroit == Endroit::Technique);
        }
    }

    /// Finit les lancements d'Everything encore attendus ; vrai : il répond, désormais.
    pub fn finir_le_lancement(&self, repond: bool) {
        if repond {
            self.sans_everything.set(None);
        }
        let encore = |lancement: &LancementRetenu| (lancement.attendu)();
        let lancements = self.lancements_d_everything.take();
        for lancement in lancements.into_iter().filter(encore) {
            (lancement.retour)(match repond {
                true => Ok(()),
                false => Err(io::Error::other(PANNE_DE_LANCEMENT)),
            });
        }
    }

    /// Ce que cette demande trouve parmi [`Fictif::indexes`], nommé comme le vrai ouvrier : en « Ici »,
    /// depuis le dossier, sans ce qu'il contient lui-même.
    fn trouves(&self, demande: &DemandeRecherche) -> Vec<Entree> {
        let Recherche {
            texte,
            portee,
            filtres,
        } = &demande.recherche;
        let motif = Motif::new(texte);
        let nomme = |entree: &Entree| -> Option<Entree> {
            let chemin = Path::new(&entree.nom);
            let nom = match portee {
                Portee::Partout => chemin,
                Portee::Ici => (chemin.strip_prefix(demande.dossier.as_ref()?).ok())
                    .filter(|nom| nom.components().count() > 1)?,
            };
            let entree = Entree {
                nom: nom.into(),
                ..entree.clone()
            };
            let trouve = attr::est_montre(entree.attributs, demande.voir_caches)
                && filtres.montre(&entree)
                && motif.trouve_dans(&entree.nom_affiche(), &entree.nom.to_string_lossy());
            trouve.then_some(entree)
        };
        self.indexes.borrow().iter().filter_map(nomme).collect()
    }
}
