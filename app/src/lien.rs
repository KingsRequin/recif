//! « Ouvrir les dossiers de Windows dans Récif » (`recif_lien::explorateur`), vu de l'appli : un seul interrupteur pour toutes
//! les fenêtres. Son état se relit au registre chaque fois que la page de réglages s'ouvre ; le registre ne se touche que
//! sur un ouvrier. Une instance d'essai ne le montre pas, et n'y touche pas.

pub mod installation;

use std::cell::Cell;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

use recif_lien::explorateur::{Interrupteur, VueDeWindows};
use recif_lien::lieu;
use recif_lien::pose::Etat;
use recif_lien::registre::RegistreDeWindows;

use crate::choix;
use crate::exterieur::{self, Exterieur};
use crate::incidents::sur_la_boucle;
use crate::journal;
use crate::liaison::a_chaque_fenetre;
use crate::ouvriers::{Retour, lancer, nouvelle_generation};
use crate::vie;

/// Vrai dans l'instance installée, et nulle part ailleurs : une fenêtre d'essai n'a pas toujours un autre nom qu'elle.
static PERMIS: AtomicBool = AtomicBool::new(false);

/// Ce processus est l'instance installée : il peut toucher aux clés de Windows. À dire avant la première fenêtre.
pub fn permettre() {
    PERMIS.store(true, Ordering::Relaxed);
}

pub fn permis() -> bool {
    PERMIS.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demande {
    Relire,
    Allumer,
    Eteindre,
    /// Éteindre si la porte est partie : plus aucun dossier ne s'ouvrirait.
    Verifier,
}

/// Ce que rend un ouvrier.
#[derive(Clone, Debug, Default)]
pub struct Reponse {
    /// `None` s'il ne s'est pas lu.
    pub etat: Option<Etat>,
    pub echec: Option<Echec>,
    /// La porte est posée.
    pub porte: bool,
    /// La vérification a trouvé la porte partie, et rendu les clés.
    pub porte_partie: bool,
}

/// Ce qui a manqué ; `detail` va au journal seulement.
#[derive(Clone, Debug)]
pub struct Echec {
    pub detail: String,
    pub sans_porte: bool,
}

impl From<io::Error> for Echec {
    fn from(erreur: io::Error) -> Self {
        Self {
            detail: erreur.to_string(),
            sans_porte: erreur.kind() == io::ErrorKind::NotFound,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Suivi {
    /// Le dernier état lu.
    etat: Option<Etat>,
    /// La porte était là, à cette lecture.
    porte: bool,
    /// La demande en cours : seule sa réponse compte.
    demande: Option<u64>,
}

thread_local! {
    static SUIVI: Cell<Suivi> = const { Cell::new(Suivi { etat: None, porte: false, demande: None }) };
}

/// Ce qu'en dit la page de réglages : `None`, il ne se change pas ; sinon l'état lu, s'il l'est. Sans la porte, il ne se
/// change que si des clés sont encore à Récif : il n'y a rien à allumer.
pub fn montre() -> Option<Option<Etat>> {
    let Suivi { etat, porte, .. } = SUIVI.get();
    let a_rendre = etat.is_some_and(|etat| etat != Etat::Eteint);
    (a_le_lien() && (porte || a_rendre)).then_some(etat)
}

fn a_le_lien() -> bool {
    exterieur::avec(Exterieur::a_le_lien)
}

/// Relit le registre. Pendant un geste, sa réponse le fera.
pub fn relire() {
    if a_le_lien() && SUIVI.get().demande.is_none() {
        demander(Demande::Relire, |reponse| {
            if let Some(echec) = &reponse.echec {
                journal::avertissement(format_args!(
                    "L'état du lien avec Windows ne se lit pas : {}",
                    echec.detail
                ));
            }
        });
    }
}

/// Au démarrage, une fois : la porte partie, des clés qui la visent encore ne laisseraient plus rien s'ouvrir.
pub fn verifier() {
    if !a_le_lien() {
        return;
    }
    demander(Demande::Verifier, |reponse| {
        if reponse.porte_partie {
            journal::avertissement("Le programme du lien a disparu : clés rendues à Windows");
            vie::dire_des_que_possible(PORTE_PARTIE);
        } else if let Some(echec) = &reponse.echec {
            let detail = &echec.detail;
            journal::avertissement(format_args!(
                "Le lien avec Windows ne se vérifie pas : {detail}"
            ));
        }
        if reponse.etat == Some(Etat::SansPorte) {
            vie::dire_des_que_possible(PORTE_PARTIE_CLES_LA);
        }
    });
}

const PORTE_PARTIE: &str = "Le lien avec Windows a disparu : l'Explorateur a repris les dossiers";
const PORTE_PARTIE_CLES_LA: &str =
    "Les autres applis ne peuvent plus ouvrir de dossier : voir les réglages";

/// Un clic sur la ligne, dans la fenêtre `numero` : éteint s'il est allumé ; sinon, en partie compris, l'allume. Rien
/// pendant un geste. Tant qu'on ne sait pas où il en est, le relit, et dit si cela ne se peut pas.
pub fn basculer(numero: u64) {
    let Suivi { etat, demande, .. } = SUIVI.get();
    if demande.is_some() {
        return;
    }
    choix::oublier_le_message();
    let geste = match etat {
        None => Demande::Relire,
        Some(Etat::Allume | Etat::SansPorte) => Demande::Eteindre,
        Some(Etat::Eteint | Etat::EnPartie) => Demande::Allumer,
    };
    demander(geste, move |reponse| {
        let Some(echec) = &reponse.echec else {
            return;
        };
        let texte = match geste {
            Demande::Allumer if echec.sans_porte => {
                "L'Explorateur n'a pas été remplacé : il faut réinstaller Récif"
            }
            Demande::Allumer => "L'Explorateur n'a pas pu être remplacé",
            Demande::Eteindre => "L'Explorateur n'a pas pu reprendre les dossiers",
            Demande::Relire | Demande::Verifier => "Windows ne dit pas qui ouvre les dossiers",
        };
        journal::avertissement(format_args!("{texte} : {}", echec.detail));
        choix::dire_l_echec(numero, texte);
    });
}

/// `suite` reçoit la réponse, si aucune autre demande n'est partie entre-temps.
fn demander(quoi: Demande, suite: impl Fn(&Reponse) + Clone + Send + Sync + 'static) {
    let generation = nouvelle_generation();
    let demande = Some(generation);
    SUIVI.set(Suivi {
        demande,
        ..SUIVI.get()
    });
    let retour: Retour<Reponse> = std::sync::Arc::new(move |reponse: Reponse| {
        let suite = suite.clone();
        let quoi = || "l'état du lien avec Windows";
        sur_la_boucle(quoi, move || {
            if SUIVI.get().demande != demande {
                return;
            }
            SUIVI.set(Suivi {
                etat: reponse.etat,
                porte: reponse.porte,
                demande: None,
            });
            a_chaque_fenetre(|liaison| liaison.poser_les_reglages());
            suite(&reponse);
        });
    });
    exterieur::avec(|e| e.demander_au_lien(quoi, retour));
}

/// Le vrai : le geste d'abord, s'il y en a un, puis relire.
pub fn demander_a_windows(quoi: Demande, retour: Retour<Reponse>) {
    if !permis() {
        let refus = io::Error::other("ce Récif n'est pas celui qui est installé");
        return retour(Reponse {
            echec: Some(refus.into()),
            ..Reponse::default()
        });
    }
    let reponse = retour.clone();
    let lance = lancer("recif-lien", move || {
        let geste = avec_l_interrupteur(|i| match quoi {
            Demande::Relire => Ok(false),
            Demande::Allumer => i.allumer().map(|()| false),
            Demande::Eteindre => i.eteindre().map(|()| false),
            Demande::Verifier => i.eteindre_sans_porte(),
        });
        let etat = avec_l_interrupteur(|i| i.etat());
        let porte_partie = matches!(geste, Ok(true));
        let (etat, illisible) = match etat {
            Ok(etat) => (Some(etat), None),
            Err(e) => (None, Some(e)),
        };
        reponse(Reponse {
            etat,
            porte: matches!(avec_l_interrupteur(|i| Ok(i.a_la_porte())), Ok(true)),
            echec: geste.err().or(illisible).map(Echec::from),
            porte_partie,
        });
    });
    if let Err(e) = lance {
        retour(Reponse {
            echec: Some(e.into()),
            ..Reponse::default()
        });
    }
}

/// Lit ou écrit le registre : sur un ouvrier.
fn avec_l_interrupteur<T>(geste: impl FnOnce(&Interrupteur) -> io::Result<T>) -> io::Result<T> {
    geste(&Interrupteur {
        registre: &RegistreDeWindows::des_classes(),
        vue: &VueDeWindows,
        dossier: &lieu::dossier_de_la_porte()?,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};

    use super::*;

    /// Une fenêtre d'essai a l'extérieur réel, et souvent le nom de l'installée : elle n'a pas l'interrupteur.
    #[test]
    fn l_exterieur_reel_n_a_pas_l_interrupteur_sans_y_etre_autorise() {
        assert!(!Exterieur::Reel.a_le_lien());
        for quoi in [
            Demande::Relire,
            Demande::Allumer,
            Demande::Eteindre,
            Demande::Verifier,
        ] {
            let (envoi, recue) = mpsc::channel();
            let envoi = std::sync::Mutex::new(envoi);
            let retour: Retour<Reponse> =
                Arc::new(move |reponse| envoi.lock().unwrap().send(reponse).unwrap());
            Exterieur::Reel.demander_au_lien(quoi, retour);
            // Refusée ici même, avant tout ouvrier : rien n'a pu se lire ni s'écrire.
            let reponse = recue.try_recv().unwrap();
            assert_eq!(reponse.etat, None);
            assert!(reponse.echec.is_some());
        }
    }
}
