//! La boucle du fil de surveillance : ses attentes, la rupture du verrou, les ordres du volume et
//! les reprises de la poignée.

use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{INFINITE, WaitForMultipleObjects, WaitForSingleObject};

use super::chemin_reel::{Chemin, Constat};
#[cfg(test)]
use super::controle::compter;
use super::controle::{Controle, Ordre};
use super::identite::identite;
use super::lecture::{Lecture, recevoir};
use super::lot::Lot;
use super::retenue::{APRES_UNE_RUPTURE, Retenue};
#[cfg(test)]
use super::verrou;
use super::verrou::{Ancre, Fin, Verrou};
use super::{Changement, Poignee, Reglages};
use crate::erreurs::{dit_introuvable, erreur_io};
use crate::incidents::appeler;

/// Ce qu'attend le fil quand il n'a plus de poignée ouverte sur le dossier.
enum Attente {
    /// Rien : il tient sa poignée, ou l'a perdue pour de bon et s'arrête au prochain rappel.
    Rien,
    /// Lâchée à la demande de Windows (retrait, verrou du volume) : une annonce dira la suite.
    Annonce {
        /// Vrai si la poignée peut se rouvrir sans verrou (voir [`Lecture::ouvrir`]).
        repli: bool,
    },
    /// Lâchée au démontage du volume ou à la rupture du verrou : des essais de la rouvrir.
    Reprise(Reprise),
}

/// Les essais de rouvrir la poignée : le prochain part à `quand` ; s'il échoue, le suivant
/// part après le délai `suivant` des reprises.
struct Reprise {
    suivant: usize,
    quand: Instant,
    /// Après une rupture, le dossier ouvert par son numéro : il dit où le rouvrir.
    ancre: Option<Ancre>,
    /// Lâchée à la rupture du verrou, le volume toujours là : un dossier introuvable que
    /// l'ancre ne retrouve pas est parti pour de bon. Après un démontage, il peut revenir avec
    /// le volume.
    apres_rupture: bool,
    /// Vrai si la poignée peut se rouvrir sans verrou : elle ne l'avait pas (le volume le
    /// refuse). Une poignée qui l'avait ne se rouvre qu'avec lui, sauf sur un volume revenu qui
    /// ne le prend plus en charge (voir [`Lecture::ouvrir`]).
    repli: bool,
}

impl Attente {
    fn quand(&self) -> Option<Instant> {
        match self {
            Attente::Reprise(reprise) => Some(reprise.quand),
            Attente::Rien | Attente::Annonce { .. } => None,
        }
    }

    /// Vrai pendant les essais de rouvrir la poignée lâchée à la rupture du verrou.
    fn apres_rupture(&self) -> bool {
        matches!(
            self,
            Attente::Reprise(Reprise {
                apres_rupture: true,
                ..
            })
        )
    }
}

/// La boucle du fil de surveillance. Elle rend la main sur l'événement d'arrêt (le lot en
/// attente est jeté), ou quand le dossier est perdu et que son `ARelire` est parti. Une
/// poignée lâchée pour le volume ou à la rupture du verrou attend la suite : une annonce, ou
/// ses essais de réouverture ; après une rupture, le lot l'attend aussi ([`Retenue`]).
pub(super) fn suivre(
    lecture: Lecture,
    mut chemin: Chemin,
    controle: &Controle,
    reglages: Reglages,
    rappel: Box<dyn Fn(Vec<Changement>) + Send>,
) {
    let mut lecture = Some(lecture);
    let mut attente = Attente::Rien;
    let mut lot = Lot::default();
    let mut echeance: Option<Instant> = None;
    let mut retenue = Retenue::default();
    loop {
        retenue.noter(attente.apres_rupture(), Instant::now(), reglages);
        // Vérifiée à chaque tour, et pas seulement à l'expiration de l'attente : un dossier
        // très actif rend sans cesse la lecture prête et priverait le rappel de son tour.
        if let Some(fin) = echeance
            && Instant::now() >= fin
            && !retenue.retient(attente.apres_rupture(), Instant::now())
        {
            if arret_demande(&controle.arret) {
                return;
            }
            // Une rupture du verrou passe avant le rappel, qui lit le disque : l'opération qui
            // attend la fermeture de la poignée n'attend pas qu'il finisse (R242). Le lot attend
            // alors la reprise.
            veiller_au_verrou(&mut lecture, &mut attente, controle, reglages, &mut retenue);
            if !retenue.retient(attente.apres_rupture(), Instant::now()) {
                echeance = None;
                retenue.lot_parti();
                // À la fin de chaque salve : le dossier a pu changer de chemin pendant qu'elle
                // arrivait (renommé par un autre programme, qui écrit ensuite dedans).
                chemin.relire(&mut lecture, controle, &mut lot);
                let changements = lot.prendre();
                // La poignée perdue pour de bon, ce lot est le dernier : c'est dit avant le
                // rappel, pour que l'appli qui le reçoit sache qu'aucun autre ne suivra.
                let dernier = lecture.is_none() && matches!(attente, Attente::Rien);
                if dernier {
                    controle.finie.store(true, Ordering::Release);
                }
                // Un rappel qui panique perd son lot (la panique est signalée) ; en débogage, la
                // surveillance continue : l'état du fil ne dépend pas de ce que fait le rappel.
                appeler("Rappel de la surveillance", || rappel(changements));
                if dernier {
                    return;
                }
            }
        }
        if attente.quand().is_some_and(|quand| Instant::now() >= quand) {
            let Attente::Reprise(reprise) = std::mem::replace(&mut attente, Attente::Rien) else {
                unreachable!("seule une reprise a une échéance");
            };
            let apres_rupture = reprise.apres_rupture;
            let deplace;
            (attente, deplace) = reprendre(
                reprise,
                &mut lecture,
                &mut chemin,
                controle,
                &mut lot,
                reglages,
            );
            if deplace {
                // Le nouveau chemin part sans attendre la fin de la fenêtre.
                echeance = Some(Instant::now());
                retenue.lever(Instant::now());
            } else if apres_rupture && lecture.is_some() {
                echeance = Some(retenue.apres_une_reouverture(Instant::now(), reglages));
            }
        }
        if echeance.is_none() && !lot.est_vide() {
            echeance = Some(Instant::now() + reglages.fenetre);
        }

        let verrou = lecture.as_ref().and_then(|l| l.verrou.as_ref().ok());
        // Retenu, le lot attend la reprise, ou la fin de la retenue.
        let lot_du = if retenue.retient(attente.apres_rupture(), Instant::now()) {
            retenue.fin()
        } else {
            echeance
        };
        let prochaine = [
            lot_du,
            attente.quand(),
            verrou.and_then(Verrou::redemande_prevue),
            lecture
                .as_ref()
                .and_then(|l| l.relance.as_ref().map(|relance| relance.quand)),
        ]
        .into_iter()
        .flatten()
        .min();
        let delai = prochaine.map_or(INFINITE, ms_restantes);
        // L'arrêt en premier, prioritaire s'ils sont signalés ensemble.
        let mut objets = [
            controle.arret.0,
            controle.reveil.0,
            HANDLE::default(),
            HANDLE::default(),
        ];
        let mut nombre = 2;
        if let Some(l) = &lecture {
            objets[nombre] = l.evenement.0;
            nombre += 1;
        }
        if let Some(evenement) = verrou.and_then(Verrou::evenement) {
            objets[nombre] = evenement;
            nombre += 1;
        }
        // SAFETY: événements valides, tenus par le contrôle et la lecture pendant l'attente.
        let fin_d_attente = unsafe { WaitForMultipleObjects(&objets[..nombre], false, delai) };
        // Expirée, l'attente laisse passer une échéance, une reprise (vues plus haut) ou la
        // redemande du verrou (vue plus bas).
        if fin_d_attente != WAIT_TIMEOUT {
            match fin_d_attente.0.wrapping_sub(WAIT_OBJECT_0.0) {
                0 => return,
                1 => {
                    for ordre in controle.prendre_ordres() {
                        obeir(
                            ordre,
                            &mut lecture,
                            &mut attente,
                            &chemin.a_rouvrir,
                            controle,
                            &mut lot,
                            reglages,
                        );
                    }
                    controle.ordres_obeis();
                    let verifier = controle.verifier.swap(false, Ordering::AcqRel);
                    let confirmer = controle.confirmer.swap(false, Ordering::AcqRel);
                    // Au retour sur la fenêtre, un verrou refusé cette fois est redemandé.
                    if verifier && let Some(l) = lecture.as_mut() {
                        l.relancer_le_verrou(reglages.demande_du_verrou, reglages.reprises, true);
                    }
                    if (verifier || confirmer)
                        && verifier_le_chemin(
                            confirmer,
                            &mut lecture,
                            &mut chemin,
                            controle,
                            &mut lot,
                        )
                    {
                        // Demandé (au retour sur la fenêtre, ou par l'appli qui attend) : le
                        // rappel part sans attendre la fin de la fenêtre de regroupement.
                        echeance = Some(Instant::now());
                    }
                }
                // La lecture ou le verrou : les deux sont regardés plus bas.
                2 | 3 => {}
                // Une attente en échec (impossible avec des poignées valides) : ne pas tourner
                // en boucle, mais dire que la suite ne viendra plus.
                _ => {
                    controle.finie.store(true, Ordering::Release);
                    if !arret_demande(&controle.arret) {
                        appeler("Rappel de la surveillance", || {
                            rappel(vec![Changement::ARelire]);
                        });
                    }
                    return;
                }
            }
        }
        // Les deux, à chaque réveil : l'attente ne rend que le premier objet signalé, et un
        // dossier très actif priverait l'autre de son tour.
        if let Some(l) = lecture.as_mut()
            && l.prete()
        {
            #[cfg(test)]
            compter(&controle.compteurs.lectures_finies);
            if !recevoir(l, &mut lot) {
                // Plus rien à lire : la poignée du dossier est rendue tout de suite.
                lecture = None;
                controle.marquer(false);
            }
        }
        if let Some(l) = lecture.as_mut() {
            l.relancer_le_verrou(reglages.demande_du_verrou, reglages.reprises, false);
        }
        veiller_au_verrou(&mut lecture, &mut attente, controle, reglages, &mut retenue);
    }
}

/// Vérifie le chemin du dossier à la demande ([`Chemin::verifier`]). À une confirmation, le fil
/// qui tient sa poignée répond toujours : rien n'a bougé, ou il ne peut pas le dire, et tout est
/// à relire (`ARelire`). Sans poignée, la reprise ou l'annonce du volume en cours répondra, et
/// un fil qui s'arrête remet son dernier lot. Vrai si le lot a reçu quelque chose.
fn verifier_le_chemin(
    confirmer: bool,
    lecture: &mut Option<Lecture>,
    chemin: &mut Chemin,
    controle: &Controle,
    lot: &mut Lot,
) -> bool {
    if chemin.verifier(lecture, controle, lot) {
        return true;
    }
    if confirmer && lecture.is_some() {
        lot.ajouter(Changement::ARelire);
        return true;
    }
    false
}

/// Lit la fin de la demande du verrou, ou le redemande à l'heure prévue ; à une rupture qui
/// demande de lâcher le dossier, le lâche ([`rompre`]), après le délai que donne la retenue
/// (R256).
fn veiller_au_verrou(
    lecture: &mut Option<Lecture>,
    attente: &mut Attente,
    controle: &Controle,
    reglages: Reglages,
    retenue: &mut Retenue,
) {
    let Some(Ok(verrou)) = lecture.as_mut().map(|l| &mut l.verrou) else {
        return;
    };
    let fin = if verrou.rompu() {
        verrou.entretenir()
    } else {
        verrou.redemander_a_l_heure()
    };
    #[cfg(test)]
    controle
        .compteurs
        .verrou_tenu
        .store(verrou.tenu(), Ordering::SeqCst);
    match fin {
        Fin::ALacher => {
            let delai = retenue.rompre(Instant::now(), reglages);
            *attente = rompre(lecture, controle, reglages, delai);
        }
        #[cfg(test)]
        Fin::OuvertureEnAttente(suite) => {
            compter(&controle.compteurs.ouvertures_en_attente);
            if suite == verrou::Suite::Redemander {
                compter(&controle.compteurs.redemandes_aussitot);
            }
        }
        #[cfg(not(test))]
        Fin::OuvertureEnAttente(_) => {}
        Fin::Rien => {}
    }
}

/// À la rupture du verrou, quand une opération attend que la poignée se ferme (le dossier ou
/// un parent renommé, déplacé, supprimé) : ouvre l'ancre du dossier, ferme sa poignée, et
/// prévoit de la rouvrir dans `delai`, quand l'opération a pu finir.
fn rompre(
    lecture: &mut Option<Lecture>,
    controle: &Controle,
    reglages: Reglages,
    delai: Duration,
) -> Attente {
    let ancre = lecture
        .as_ref()
        .filter(|_| reglages.ancre)
        .and_then(|l| Ancre::ouvrir(l.dossier.0));
    // L'opération qui attendait part ici. Ce qui change dans le dossier jusqu'à la
    // réouverture est perdu : la reprise fera tout relire.
    *lecture = None;
    #[cfg(test)]
    compter(&controle.compteurs.fermetures_sur_rupture);
    controle.marquer(ancre.is_some());
    Attente::Reprise(Reprise {
        suivant: 0,
        quand: Instant::now() + delai,
        ancre,
        apres_rupture: true,
        repli: false,
    })
}

/// Applique un ordre des annonces du volume.
fn obeir(
    ordre: Ordre,
    lecture: &mut Option<Lecture>,
    attente: &mut Attente,
    dossier: &Path,
    controle: &Controle,
    lot: &mut Lot,
    reglages: Reglages,
) {
    match ordre {
        Ordre::Lacher => {
            // Une reprise en cours aussi : son ancre est une poignée sur le volume, et un
            // verrou après un démontage attend son déverrouillage.
            let repli = match (lecture.take(), &*attente) {
                (Some(l), _) => Some(l.verrou.is_err()),
                (None, Attente::Reprise(reprise)) => Some(reprise.repli),
                (None, Attente::Rien | Attente::Annonce { .. }) => None,
            };
            if let Some(repli) = repli {
                *attente = Attente::Annonce { repli };
                controle.marquer(false);
            }
        }
        Ordre::Demonte => {
            // Déjà lâchée pour un verrou ou un retrait : leur annonce dira la suite.
            if let Some(l) = lecture.take() {
                let repli = l.verrou.is_err();
                drop(l);
                controle.marquer(false);
                *attente = match reglages.reprises.first() {
                    Some(delai) => Attente::Reprise(Reprise {
                        suivant: 1,
                        quand: Instant::now() + *delai,
                        ancre: None,
                        apres_rupture: false,
                        repli,
                    }),
                    None => {
                        lot.ajouter(Changement::ARelire);
                        Attente::Rien
                    }
                };
            } else if let Attente::Reprise(reprise) = attente {
                // Le dossier d'une rupture peut revenir avec le volume, et son ancre ne vaut
                // plus rien sur un volume démonté : la reprise rouvrira le dernier chemin connu.
                reprise.apres_rupture = false;
                if reprise.ancre.take().is_some() {
                    controle.marquer(false);
                }
            }
        }
        Ordre::Reprendre => {
            let repli = match attente {
                Attente::Rien => return,
                Attente::Annonce { repli } => *repli,
                Attente::Reprise(reprise) => reprise.repli,
            };
            *attente = Attente::Rien;
            // Ce qui a changé pendant que la poignée était fermée est perdu : tout relire.
            match rouvrir(dossier, controle, reglages, repli) {
                Ok(l) => {
                    *lecture = Some(l);
                    lot.ajouter(Changement::ARelire);
                }
                // Le verrou refusé à une poignée qui l'avait : les essais de la reprise.
                Err(e) if !repli && !dit_introuvable(&e) => {
                    controle.marquer(false);
                    *attente = Attente::Reprise(Reprise {
                        suivant: 0,
                        quand: Instant::now() + APRES_UNE_RUPTURE,
                        ancre: None,
                        apres_rupture: false,
                        repli,
                    });
                }
                // La relecture dira pourquoi, et le fil s'arrête.
                Err(_) => {
                    controle.marquer(false);
                    lot.ajouter(Changement::ARelire);
                }
            }
        }
        Ordre::Perdu => {
            *lecture = None;
            *attente = Attente::Rien;
            controle.marquer(false);
            lot.ajouter(Changement::ARelire);
        }
    }
}

/// Un essai de rouvrir le dossier, après un démontage ou une rupture du verrou. Après une
/// rupture, l'ancre dit d'abord ce qu'est devenu le dossier : supprimé ou parti à la corbeille,
/// tout est relu et le fil s'arrête ; ailleurs, son nouveau chemin part dans le lot. Rouvert,
/// tout est relu (sauf si un nouveau chemin le fera relire). Introuvable après une rupture sans
/// qu'une ancre dise où il est, tout est relu et le fil s'arrête aussitôt ; sinon, l'essai
/// suivant est prévu, ou, après le dernier, tout est relu et le fil s'arrête. Un autre dossier
/// ouvert à ce chemin que celui de l'ancre n'est pas le dossier rouvert. Rend la suite, et vrai
/// si le lot a reçu un nouveau chemin.
fn reprendre(
    reprise: Reprise,
    lecture: &mut Option<Lecture>,
    chemin: &mut Chemin,
    controle: &Controle,
    lot: &mut Lot,
    reglages: Reglages,
) -> (Attente, bool) {
    let Reprise {
        suivant,
        ancre,
        apres_rupture,
        repli,
        ..
    } = reprise;
    let constat = ancre.as_ref().map(|a| {
        if a.supprime() {
            Constat::Corbeille
        } else {
            chemin.constater_sur(a.poignee())
        }
    });
    let mut deplace = match constat {
        Some(Constat::Deplace(actuel)) => {
            lot.ajouter(Changement::Deplace(actuel));
            true
        }
        // Supprimé, ou dans la corbeille (supprimé pour Récif, R230).
        Some(Constat::Corbeille) => {
            drop(ancre);
            controle.marquer(false);
            lot.ajouter(Changement::ARelire);
            return (Attente::Rien, false);
        }
        Some(Constat::Rien) | None => false,
    };
    let mut rouverte = rouvrir(&chemin.a_rouvrir, controle, reglages, repli);
    // Déplacé et remplacé depuis la lecture de l'ancre, ou un chemin donné qui mène désormais
    // ailleurs : l'essai suivant le cherchera où l'ancre le dit.
    if let (Some(ancre), Ok(l)) = (&ancre, &rouverte)
        && sont_deux(ancre.poignee(), l.dossier.0)
    {
        deplace |= chemin.quitter(lot);
        rouverte = Err(io::Error::other("un autre dossier est à cette place"));
    }
    match rouverte {
        Ok(l) => {
            #[cfg(test)]
            compter(&controle.compteurs.reouvertures);
            *lecture = Some(l);
            if !deplace {
                lot.ajouter(Changement::ARelire);
            }
            return (Attente::Rien, deplace);
        }
        // Parti, sans ancre ou sans qu'elle puisse dire où : les essais n'y changeront rien.
        Err(e)
            if apres_rupture
                && dit_introuvable(&e)
                && (ancre.is_none() || chemin.reel().is_none()) => {}
        // Le verrou refusé, un volume pas encore revenu, un autre dossier : l'essai suivant.
        Err(_) => {
            if let Some(delai) = reglages.reprises.get(suivant) {
                #[cfg(test)]
                compter(&controle.compteurs.reouvertures_remises);
                // L'ancre reste ouverte jusqu'à l'essai suivant.
                controle.marquer(ancre.is_some());
                let attente = Attente::Reprise(Reprise {
                    suivant: suivant + 1,
                    quand: Instant::now() + *delai,
                    ancre,
                    apres_rupture,
                    repli,
                });
                return (attente, deplace);
            }
        }
    }
    drop(ancre);
    controle.marquer(false);
    lot.ajouter(Changement::ARelire);
    (Attente::Rien, deplace)
}

/// Vrai si ces poignées sont ouvertes sur deux dossiers différents ; faux si on ne peut pas le dire.
fn sont_deux(a: HANDLE, b: HANDLE) -> bool {
    matches!((identite(a), identite(b)), (Some(a), Some(b)) if a != b)
}

/// Rouvre la poignée du dossier (voir [`Lecture::ouvrir`] pour `repli`) et relance sa lecture.
/// Elle est marquée ouverte avant de l'être : une nouvelle demande de retrait attend alors que
/// le fil la referme, au lieu d'échouer sur une poignée tout juste rouverte. En cas d'échec,
/// l'appelant marque ce qu'il tient encore.
fn rouvrir(
    dossier: &Path,
    controle: &Controle,
    reglages: Reglages,
    repli: bool,
) -> io::Result<Lecture> {
    controle.marquer(true);
    Lecture::ouvrir(dossier, reglages.demande_du_verrou, repli, reglages).and_then(|mut l| {
        l.armer().map_err(erreur_io)?;
        Ok(l)
    })
}

fn arret_demande(arret: &Poignee) -> bool {
    // SAFETY: événement valide ; attente nulle.
    unsafe { WaitForSingleObject(arret.0, 0) == WAIT_OBJECT_0 }
}

/// Millisecondes jusqu'à `echeance`, arrondies au-dessus : l'attente ne finit pas avant.
fn ms_restantes(echeance: Instant) -> u32 {
    let reste = echeance.saturating_duration_since(Instant::now());
    u32::try_from(reste.as_nanos().div_ceil(1_000_000)).unwrap_or(INFINITE - 1)
}
