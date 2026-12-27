//! Les ouvriers qui parlent à un hôte distant : la lecture d'un dossier, le menu de ses sous-dossiers et la recherche des
//! téléphones. Un dossier se lit sur le fil de la session de son hôte (voir [`regarder`]) ; ce qui en revient passe par le
//! même chemin que la lecture d'un dossier de ce PC.

use std::cell::Cell;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use recif_core::apercu::Jeton;
use recif_core::distant::{CheminDistant, EntreeDistante, Etat, Hote, LieuDistant, Panne};
use recif_core::historique::Lieu;
use recif_core::tri::{Tri, trier};
use recif_distant::Lointain;
use recif_sys::temps::date_locale_de_ms;

use super::lecture::Lecture;
use super::{Retour, lancer, limite_a_plat};
use crate::ailleurs::{Session, regarder};
use crate::exterieur::{self, Exterieur};
use crate::journal;
use crate::sous_dossiers::{Destination, SousDossiers, ranger};

/// Ce qui part si l'ouvrier s'en va sans avoir répondu : une panique, un fil qui n'a pas pu naître. Sans quoi l'onglet
/// attendrait toujours.
pub(super) struct Reponse<T> {
    retour: Retour<T>,
    a_defaut: Option<T>,
}

impl<T> Reponse<T> {
    pub fn ou(retour: Retour<T>, a_defaut: T) -> Self {
        let a_defaut = Some(a_defaut);
        Self { retour, a_defaut }
    }

    pub fn rendre(mut self, reponse: T) {
        self.a_defaut = None;
        (self.retour)(reponse);
    }
}

impl<T> Drop for Reponse<T> {
    fn drop(&mut self) {
        if let Some(a_defaut) = self.a_defaut.take() {
            (self.retour)(a_defaut);
        }
    }
}

/// Ce qu'une lecture sans panne a remis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lue {
    Entiere,
    /// Le début seulement : l'hôte a dit plus d'éléments que Récif n'en prend.
    Debut,
}

/// Une demande de lecture d'un lieu distant.
pub struct DemandeAilleurs {
    pub hote: Hote,
    /// `None` : celui où mène un clic sur l'hôte, qu'il dira ([`Lecture::DepartAilleurs`]).
    pub dossier: Option<CheminDistant>,
    pub tri: Tri,
    /// Ce qu'elle prend au plus, les éléments cachés compris, qu'elle rend aussi : un hôte peut en inventer sans fin.
    pub limite: usize,
    pub generation: u64,
}

/// La place des noms d'une liste, au plus : cent mille noms aussi longs que Linux les permet y tiennent.
const NOMS_MAX: usize = 32 << 20;

/// Combien des premiers éléments de `lot` se retiennent : `reste` au plus, tant que leurs noms tiennent dans `octets`, qui en est réduit.
fn qui_tiennent(lot: &[EntreeDistante], reste: usize, octets: &mut usize) -> usize {
    let premiers = lot.iter().take(reste);
    let tiennent = premiers.take_while(|entree| {
        let la = octets.checked_sub(entree.nom.octets().len());
        *octets = la.unwrap_or(0);
        la.is_some()
    });
    tiennent.count()
}

/// Lit `dossier` jusqu'à `limite` éléments, ou [`NOMS_MAX`].
fn lister_au_plus(
    lointain: &mut dyn Lointain,
    dossier: &CheminDistant,
    jeton: &Jeton,
    limite: usize,
    mut prendre: impl FnMut(Vec<EntreeDistante>),
) -> Result<Lue, Panne> {
    let (mut reste, mut octets) = (limite, NOMS_MAX);
    let mut lue = Lue::Entiere;
    let fin = lointain.lister(dossier, jeton, &mut |mut lot| {
        if jeton.perime() {
            return ControlFlow::Break(());
        }
        let tiennent = qui_tiennent(&lot, reste, &mut octets);
        if tiennent < lot.len() {
            lot.truncate(tiennent);
            lue = Lue::Debut;
        }
        reste -= lot.len();
        prendre(lot);
        match lue {
            Lue::Entiere => ControlFlow::Continue(()),
            Lue::Debut => ControlFlow::Break(()),
        }
    });
    match lue {
        // L'arrêt est le nôtre.
        Lue::Debut => Ok(lue),
        Lue::Entiere => fin.map(|()| lue),
    }
}

/// Où est vraiment le fichier `lieu`, aucun lien suivi, et ce que son hôte en dit.
pub fn situer(lieu: LieuDistant, jeton: Jeton, retour: Retour<Result<(LieuDistant, Etat), Panne>>) {
    let reponse = Reponse::ou(retour, Err(Panne::Interne));
    let hote = lieu.hote.clone();
    let _ = regarder(&hote, move |session| {
        let trouve = session.faire(&jeton, |lointain| {
            let chemin = lointain.chemin_reel(&lieu.chemin, &jeton)?;
            let etat = lointain.etat(&chemin, &jeton)?;
            Ok((lieu.avec(chemin), etat))
        });
        reponse.rendre(trouve);
    });
}

/// Lit un dossier chez son hôte : des lots triés, la fin, puis la place de son volume. `courante` : comme pour
/// [`lire_dossier`](super::lire_dossier) ; périmée, la demande est laissée tomber, même pendant la connexion.
pub fn lire_ailleurs(demande: DemandeAilleurs, courante: Arc<AtomicU64>, retour: Retour<Lecture>) {
    let generation = demande.generation;
    let fin = move |resultat| Lecture::FinAilleurs {
        generation,
        resultat,
    };
    let reponse = Reponse::ou(retour.clone(), fin(Err(Panne::Interne)));
    let hote = demande.hote.clone();
    // Un fil qui ne naît pas lâche la réponse, qui part donc.
    let _ = regarder(&hote, move |session| {
        let jeton = Jeton::new(courante, generation);
        let lu = lire(session, &demande, &jeton, &*retour);
        reponse.rendre(fin(lu.as_ref().map(|(_, lue)| *lue).map_err(|p| *p)));
        // Après la fin : un hôte lent à la dire ne retient pas la liste.
        if let Ok((dossier, _)) = lu {
            let place = session.faire(&jeton, |lointain| lointain.place(&dossier, &jeton));
            let place = place.ok().flatten();
            retour(Lecture::PlaceAilleurs { generation, place });
        }
    });
}

/// Rend le dossier lu, et ce qui en a été remis.
fn lire(
    session: &mut Session,
    demande: &DemandeAilleurs,
    jeton: &Jeton,
    retour: &(dyn Fn(Lecture) + Send + Sync),
) -> Result<(CheminDistant, Lue), Panne> {
    let debut = Instant::now();
    let remis = Cell::new(0);
    let dit_joint = Cell::new(session.est_ouverte());
    let dire = |joint| {
        if dit_joint.replace(joint) != joint {
            retour(Lecture::HoteJoint {
                generation: demande.generation,
            });
        }
    };
    let une_fois = |lointain: &mut dyn Lointain| {
        dire(true);
        let dossier = match &demande.dossier {
            Some(dossier) => dossier.clone(),
            None => {
                let chemin = lointain.depart(jeton)?;
                retour(Lecture::DepartAilleurs {
                    generation: demande.generation,
                    lieu: LieuDistant {
                        hote: demande.hote.clone(),
                        chemin: chemin.clone(),
                    },
                });
                chemin
            }
        };
        let lue = lister_au_plus(lointain, &dossier, jeton, demande.limite, |lot| {
            let lot = lot.into_iter().map(|e| e.en_liste(date_locale_de_ms));
            let mut entrees: Vec<_> = lot.collect();
            if !entrees.is_empty() {
                remis.set(remis.get() + entrees.len());
                trier(&mut entrees, &demande.tri);
                retour(Lecture::Lot {
                    generation: demande.generation,
                    tri: demande.tri,
                    entrees,
                });
            }
        })?;
        Ok((dossier, lue))
    };
    // Des lots déjà remis viendraient deux fois.
    let peut_se_refaire = || {
        let rien_de_remis = remis.get() == 0;
        if rien_de_remis {
            dire(false);
        }
        rien_de_remis
    };
    let lu = en_insistant(session, jeton, peut_se_refaire, une_fois);
    journal::debug(format_args!(
        "Lecture chez {} : {}, {} éléments, en {} ms",
        demande.hote.genre(),
        match &lu {
            Ok((_, Lue::Entiere)) => "finie",
            Ok((_, Lue::Debut)) => "arrêtée à sa limite",
            Err(panne) => panne.phrase(),
        },
        remis.get(),
        debut.elapsed().as_millis()
    ));
    lu
}

/// Fait `f`. Une session ouverte depuis un moment a pu mourir sans que rien ne le dise : `f` se refait alors dans une
/// neuve, une fois, si `peut_se_refaire`, demandé juste avant (R2207).
pub fn en_insistant<R>(
    session: &mut Session,
    jeton: &Jeton,
    peut_se_refaire: impl Fn() -> bool,
    f: impl Fn(&mut dyn Lointain) -> Result<R, Panne>,
) -> Result<R, Panne> {
    let deja_ouverte = session.est_ouverte();
    match session.faire(jeton, &f) {
        Err(panne) if deja_ouverte && panne.se_retente() && peut_se_refaire() => {
            session.faire(jeton, &f)
        }
        rendu => rendu,
    }
}

const TROP_GRAND_POUR_UN_MENU: &str = "Ce dossier a trop d'éléments pour ce menu.";

/// Lit chez leur hôte les sous-dossiers de `dossier`, pour le menu du chemin (voir
/// [`lire_sous_dossiers`](crate::sous_dossiers::lire_sous_dossiers)).
pub fn lire_les_sous_dossiers_d_ailleurs(
    dossier: LieuDistant,
    voir_caches: bool,
    generation: u64,
    courante: Arc<AtomicU64>,
    retour: Retour<SousDossiers>,
) {
    let limite = limite_a_plat();
    let reponse = move |resultat| SousDossiers {
        generation,
        resultat,
    };
    let a_rendre = Reponse::ou(retour, reponse(Err(Panne::Interne.to_string())));
    let hote = dossier.hote.clone();
    let _ = regarder(&hote, move |session| {
        let jeton = Jeton::new(courante, generation);
        let lus = en_insistant(
            session,
            &jeton,
            || true,
            |lointain| {
                let mut lus = Vec::new();
                let lue = lister_au_plus(lointain, &dossier.chemin, &jeton, limite, |lot| {
                    let montre = |cache: bool| voir_caches || !cache;
                    let dossiers = lot.iter().filter(|e| e.est_dossier());
                    let dossiers = dossiers.filter(|e| montre(e.nom.est_cache()));
                    lus.extend(dossiers.map(|e| Destination {
                        nom: e.nom.affiche(),
                        lieu: Lieu::ailleurs(dossier.joindre(&e.nom)),
                    }));
                })?;
                Ok((lus, lue))
            },
        );
        a_rendre.rendre(reponse(match lus {
            Ok((mut lus, Lue::Entiere)) => {
                ranger(&mut lus);
                Ok(lus)
            }
            // Un menu qui en tairait passerait pour entier.
            Ok((_, Lue::Debut)) => Err(TROP_GRAND_POUR_UN_MENU.to_owned()),
            Err(panne) => Err(panne.to_string()),
        }));
    });
}

/// Cherche les téléphones joints à ce PC, sur un geste (R2208).
pub fn chercher_les_telephones(generation: u64, courante: Arc<AtomicU64>, retour: Retour<Lecture>) {
    let trouves = move |resultat| Lecture::Telephones {
        generation,
        resultat,
    };
    let reponse = Reponse::ou(retour, trouves(Err(Panne::Interne)));
    let annuaire = exterieur::avec(Exterieur::lieux);
    let _ = lancer("recif-telephones", move || {
        let jeton = Jeton::new(courante, generation);
        reponse.rendre(trouves(annuaire.telephones(true, &jeton)));
    });
}

#[cfg(test)]
mod tests {
    use recif_core::distant::NomDistant;

    use super::*;

    /// Un hôte peut donner peu de noms, tous démesurés : la liste s'arrête là aussi, et se dit incomplète.
    #[test]
    fn une_liste_se_borne_aussi_en_octets() {
        let lot = [3, 4, 1].map(|longueur| EntreeDistante {
            nom: NomDistant::new("n".repeat(longueur)).unwrap(),
            etat: Etat::default(),
            cible: None,
        });
        let combien = |reste, mut octets| qui_tiennent(&lot, reste, &mut octets);
        assert_eq!(combien(5, 8), 3);
        assert_eq!(combien(2, 8), 2);
        // Le dernier y tiendrait, mais après un trou.
        assert_eq!(combien(5, 6), 1);
        let mut octets = 9;
        qui_tiennent(&lot, 5, &mut octets);
        assert_eq!(octets, 1);
    }
}
