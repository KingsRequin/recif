//! Ce qui se fait chez un hôte distant, hors du fil de l'interface.

mod a_envoyer;
mod arbre;
mod ecriture;
mod envoyer;
mod forcage;
mod gestes;
mod la_bas;
mod listeur;
mod nom_libre;
mod rapporter;
mod supprimer;
#[cfg(test)]
mod tests;

use std::io;
use std::sync::{Arc, mpsc};

use recif_core::annulation::Inverse;
use recif_core::chemin::CleDeChemin;
use recif_core::distant::{BilanDistant, DemandeDistante, LieuDistant, Original};
use recif_distant::Annuaire;
use recif_sys::operations::{
    self, Annulation, Avancee, Bilan, Demande, GARDE_DES_ESSAIS, Options, Patience, chemins_de,
    hors_de_la_racine, place_libre,
};

use super::archives::provisoires;
use super::archives::suivi::{DELAIS, Moyens, mener};
use crate::ouvriers;
use envoyer::Envoi;
use forcage::forcer;
use rapporter::{Rapport, Travail};
use supprimer::Suppression;

/// Met à la corbeille de Windows, ou en restaure, et rend le bilan.
pub(super) type Corbeille = Box<dyn Fn(Demande) -> Bilan + Send>;

/// Mène `demande`, qui est distante ([`Demande::est_distante`]), sur les hôtes de `lieux` ; `rappel` reçoit son avancée, puis
/// sa fin. `options.racine`, dans un essai, borne ce qu'elle touche sur ce PC. Rend une erreur, sans appeler `rappel`, si
/// elle n'a pas pu commencer.
pub(super) fn operer(
    lieux: Arc<dyn Annuaire>,
    demande: Demande,
    options: Options,
    annulation: Annulation,
    rappel: Box<dyn Fn(Avancee) + Send>,
) -> io::Result<()> {
    let corbeille = corbeille_de_windows(&options);
    operer_avec(lieux, demande, options, annulation, corbeille, rappel)
}

/// De même, ce qui se remplace allant à cette `corbeille`.
pub(super) fn operer_avec(
    lieux: Arc<dyn Annuaire>,
    demande: Demande,
    options: Options,
    annulation: Annulation,
    corbeille: Corbeille,
    rappel: Box<dyn Fn(Avancee) + Send>,
) -> io::Result<()> {
    debug_assert!(demande.est_distante(), "elle se mène sur ce PC");
    if let Some(racine) = &options.racine
        && let Some(dehors) = hors_de_la_racine(&demande, racine)
    {
        panic!("{} est hors de la racine d'essai", dehors.display());
    }
    if options.racine.is_none() {
        assert!(
            !GARDE_DES_ESSAIS || chemins_de(&demande).is_empty(),
            "copie d'essai sans racine"
        );
    }
    let mener = chez_l_hote(demande)?;
    let provisoires = provisoires();
    ouvriers::lancer("recif-copie-distante", move || {
        if let Some(retenue) = &options.retenue {
            retenue.attendre();
        }
        let bilan = mener(Outils {
            lieux: &*lieux,
            corbeille: &*corbeille,
            moyens: Moyens {
                annulation: &annulation,
                provisoires: &provisoires,
                place: &place_libre,
                rappel: &*rappel,
                delais: DELAIS,
            },
        });
        rappel(Avancee::Fin(Box::new(bilan)));
    })
}

/// Ce par quoi une demande agit.
struct Outils<'a> {
    lieux: &'a dyn Annuaire,
    corbeille: &'a dyn Fn(Demande) -> Bilan,
    moyens: Moyens<'a>,
}

type Travaux = Box<dyn FnOnce(Outils) -> Bilan + Send>;

/// Ce qui mène `demande`, à faire hors du fil de l'interface.
fn chez_l_hote(demande: Demande) -> io::Result<Travaux> {
    let demande = match demande {
        Demande::Distante(demande) => demande,
        Demande::Inverse(Inverse::RenommageDistant { paires }) => {
            return Ok(renommer(paires, true));
        }
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    Ok(match demande {
        DemandeDistante::Rapporter {
            de,
            noms,
            dossier,
            si_pris,
            cites,
            liste_incomplete,
            pour_deplacer,
        } => {
            if !dossier.is_absolute() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let rapport = Rapport {
                de,
                noms,
                dossier,
                si_pris,
                cites: cites.iter().map(CleDeChemin::de).collect(),
                liste_incomplete,
                pour_deplacer,
            };
            Box::new(move |outils| rapporter(&outils, &rapport))
        }
        DemandeDistante::Envoyer {
            sources,
            vers,
            si_pris,
            cites,
            attendus,
            recreer,
            nuage_accepte,
        } => {
            let dedans = |a: &Original| a.chemin.parent().as_ref() == Some(&vers.chemin);
            if !attendus.is_empty()
                && (attendus.len() != sources.len() || !attendus.iter().all(dedans))
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            Box::new(move |outils| {
                let envoi = Envoi {
                    sources: &sources,
                    vers: &vers,
                    si_pris,
                    cites: cites.into_iter().collect(),
                    attendus: &attendus,
                    recreer,
                    nuage_accepte,
                };
                mener(|| envoyer::envoyer(outils.lieux, outils.moyens, &envoi))
            })
        }
        DemandeDistante::Creer { dans, nom, dossier } => Box::new(move |outils| {
            let annulation = outils.moyens.annulation;
            mener(|| gestes::creer(outils.lieux, annulation, &dans, &nom, dossier))
        }),
        DemandeDistante::Renommer { dans, nom, nouveau } => {
            renommer(vec![(dans.joindre(&nom), dans.joindre(&nouveau))], false)
        }
        DemandeDistante::Deplacer { de, noms, vers } => {
            let vers = de.avec(vers);
            let paires = noms.iter().map(|nom| (de.joindre(nom), vers.joindre(nom)));
            renommer(paires.collect(), false)
        }
        DemandeDistante::Supprimer { de, noms, quoi } => Box::new(move |outils| {
            let suppression = Suppression {
                de: &de,
                noms: &noms,
                quoi: &quoi,
            };
            mener(|| supprimer::supprimer(outils.lieux, outils.moyens, &suppression))
        }),
    })
}

fn renommer(paires: Vec<(LieuDistant, LieuDistant)>, inverse: bool) -> Travaux {
    Box::new(move |outils| {
        let departs: Vec<_> = paires.iter().map(|(de, _)| de.clone()).collect();
        let annulation = outils.moyens.annulation;
        let mut bilan = mener(|| gestes::renommer(outils.lieux, annulation, paires, inverse));
        // Rien n'a commencé : tout reste à sa place.
        bilan.distant.get_or_insert_with(|| BilanDistant {
            restes: departs,
            ..BilanDistant::default()
        });
        bilan
    })
}

fn rapporter(outils: &Outils, rapport: &Rapport) -> Bilan {
    let travail = Travail {
        lieux: outils.lieux,
        corbeille: outils.corbeille,
        moyens: outils.moyens,
        patience: &Patience::default(),
        forcer: &forcer,
    };
    let mut bilan = mener(|| travail.rapporter(rapport));
    let distant = bilan.distant.get_or_insert_default();
    distant.liste_incomplete = rapport.liste_incomplete;
    bilan
}

/// Celle de Windows, pour de bon ou pas du tout : ce qu'elle ne peut pas garder ne s'y met pas.
pub(super) fn corbeille_de_windows(options: &Options) -> Corbeille {
    let options = Options {
        proprietaire: options.proprietaire,
        sans_fenetre: options.sans_fenetre,
        racine: options.racine.clone(),
        ramasse: options.ramasse,
        corbeille_ou_rien: true,
        ..Options::default()
    };
    Box::new(move |demande| {
        let (envoi, reception) = mpsc::channel();
        let rappel = Box::new(move |avancee| {
            if let Avancee::Fin(bilan) = avancee {
                // Celui qui attend est là jusqu'à la fin.
                let _ = envoi.send(*bilan);
            }
        });
        let lancee = operations::lancer(demande, options.clone(), Annulation::new(), rappel);
        let rendu = lancee.ok().and_then(|()| reception.recv().ok());
        rendu.unwrap_or_default()
    })
}
