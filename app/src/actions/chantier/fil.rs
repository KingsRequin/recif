//! Le chantier du fil de l'interface, et le chemin de ses nouvelles par la boucle d'événements.

use std::cell::RefCell;
use std::fmt;
use std::panic::Location;
use std::sync::Arc;
use std::time::Duration;

use recif_core::distant::DemandeDistante;
use recif_core::format::elements;
use recif_sys::operations::Demande;

use super::{Chantier, Nouvelle, Suite};
use crate::essai::arrets;
use crate::incidents::{remettre, signaler, sur_la_boucle};
use crate::liaison::actions::appliquer;
use crate::ouvriers::Retour;

thread_local! {
    /// Le chantier du fil de l'interface, créé à sa première action.
    static CHANTIER: RefCell<Option<Chantier>> = const { RefCell::new(None) };
}

/// Fait `f` avec le chantier du fil de l'interface, puis remet ses suites aux fenêtres, après
/// l'emprunt. Si le chantier est déjà pris (une action née de ce qu'il fait), `f` attend le tour
/// suivant de la boucle d'événements, comme `liaison::agir`. Le chemin des actions de
/// l'interface (tâches 8 à 11) et des nouvelles des ouvriers.
#[track_caller]
pub fn agir_au_chantier(f: impl FnOnce(&mut Chantier) -> Vec<Suite> + 'static) {
    let appelant = Location::caller();
    if !chantier_libre() {
        slint::Timer::single_shot(Duration::ZERO, move || agir_au_chantier(f));
        return;
    }
    arrets::pendant(
        || arrets::lieu(appelant),
        || {
            if let Some(suites) = arrets::pendant(|| "le chantier", || avec_chantier(f)) {
                arrets::pendant(|| "ses suites", || appliquer(suites));
            }
        },
    );
}

/// Fait `f` avec le chantier du fil de l'interface et rend son résultat ; `None`, sans rien
/// faire, si le chantier est déjà pris (jamais de panique). Pour lire son état, ou décider
/// d'un arrêt ; ses suites éventuelles restent à appliquer par l'appelant.
pub fn avec_chantier<R>(f: impl FnOnce(&mut Chantier) -> R) -> Option<R> {
    CHANTIER.with(|chantier| {
        let mut chantier = chantier.try_borrow_mut().ok()?;
        Some(f(
            chantier.get_or_insert_with(|| Chantier::new(par_la_boucle()))
        ))
    })
}

/// L'utilisateur a renoncé à répondre à la question de `operation` : elle s'oublie, avec son mot de passe.
pub fn oublier_la_question(operation: u64) {
    oublier(move |chantier| {
        chantier.arreter(operation);
        None
    });
}

/// La question de `operation` disparaît sans qu'il l'ait voulu : elle s'oublie aussi, et un avis le dit.
pub fn laisser_sans_reponse(operation: u64) {
    oublier(move |chantier| chantier.laisser_sans_reponse(operation));
}

/// Fait `f` tout de suite si le chantier est libre, et dit l'avis qu'elle rend. Une fenêtre se détruit parfois avec le fil, après
/// le chantier : il n'y a alors plus rien à oublier.
fn oublier(f: impl FnOnce(&mut Chantier) -> Option<(u64, String)> + 'static) {
    let mut f = Some(f);
    let avis = CHANTIER.try_with(|chantier| {
        let mut chantier = chantier.try_borrow_mut().ok()?;
        let f = f.take()?;
        chantier.as_mut().and_then(f)
    });
    match (avis, f) {
        // La fenêtre est prise, ou se détruit : l'avis attend la boucle.
        (Ok(Some((fenetre, texte))), _) => sur_la_boucle(
            || "l'avis d'une question sans réponse",
            move || appliquer(vec![Suite::Avis { fenetre, texte }]),
        ),
        (Ok(None), Some(f)) => agir_au_chantier(|chantier| {
            let avis = f(chantier).map(|(fenetre, texte)| Suite::Avis { fenetre, texte });
            avis.into_iter().collect()
        }),
        _ => {}
    }
}

/// Vrai si le chantier du fil de l'interface n'est pas emprunté (voir
/// `liaison::rien_d_emprunte`).
pub fn chantier_libre() -> bool {
    CHANTIER.with(|chantier| chantier.try_borrow_mut().is_ok())
}

/// Les nouvelles des ouvriers reviennent au fil de l'interface par la boucle d'événements de
/// Slint, passent au chantier, et ses suites vont aux fenêtres. Une boucle déjà arrêtée ne les
/// reçoit plus : le journal dit la fin ou la lecture perdue (une avancée perdue est sans suite).
fn par_la_boucle() -> Retour<Nouvelle> {
    Arc::new(|nouvelle| {
        let perte = perte(&nouvelle);
        if let Err(e) = remettre(move || {
            let recevoir = || agir_au_chantier(move |chantier| chantier.recevoir(nouvelle));
            arrets::pendant(|| "une nouvelle du chantier", recevoir);
        }) && let Some(perte) = perte
        {
            signaler(format_args!(
                "La boucle de l'interface est arrêtée ({e}) : {perte} est perdue"
            ));
        }
    })
}

/// Ce que perd l'utilisateur si une nouvelle n'arrive pas. Le journal n'en dit que le genre et le nombre :
/// jamais un chemin.
#[derive(Clone, Copy)]
enum Perte {
    Fin { id: u64 },
    Operation { genre: &'static str, nombre: usize },
    Collage,
    Vidage,
}

impl fmt::Display for Perte {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Perte::Fin { id } => write!(f, "la fin de l'opération {id}"),
            Perte::Operation { genre, nombre } => write!(f, "{genre} de {}", elements(nombre)),
            Perte::Collage => f.write_str("la lecture du presse-papiers pour un collage"),
            Perte::Vidage => f.write_str("la fin du vidage de la corbeille"),
        }
    }
}

fn perte(nouvelle: &Nouvelle) -> Option<Perte> {
    Some(match nouvelle {
        Nouvelle::Finie { id, .. } => Perte::Fin { id: *id },
        Nouvelle::Avancee { .. }
        | Nouvelle::Temoins { .. }
        | Nouvelle::PosesRelues { .. }
        | Nouvelle::Renoncee { .. } => return None,
        Nouvelle::Relus { demande, .. } => {
            let (genre, nombre) = match demande {
                Demande::Copier { sources, .. } => ("la copie", sources.len()),
                Demande::Deplacer { sources, .. } => ("le déplacement", sources.len()),
                Demande::Corbeille { cibles } => ("la mise à la corbeille", cibles.len()),
                Demande::Supprimer { cibles } => ("la suppression", cibles.len()),
                Demande::Renommer { .. } => ("le renommage", 1),
                Demande::RenommerEnLot { paires } => ("le renommage", paires.len()),
                Demande::Creer { .. } => ("la création", 1),
                Demande::Compresser { sources, .. } => ("la compression", sources.len()),
                Demande::Extraire { .. } => ("l'extraction", 1),
                Demande::Inverse(_) => ("l'annulation", 1),
                Demande::Distante(demande) => {
                    let genre = match demande {
                        DemandeDistante::Rapporter { .. } | DemandeDistante::Envoyer { .. } => {
                            "la copie"
                        }
                        DemandeDistante::Creer { .. } => "la création",
                        DemandeDistante::Renommer { .. } => "le renommage",
                        DemandeDistante::Deplacer { .. } => "le déplacement",
                        DemandeDistante::Supprimer { .. } => "la suppression",
                    };
                    (genre, demande.nombre())
                }
            };
            Perte::Operation { genre, nombre }
        }
        Nouvelle::PressePapiers { .. } => Perte::Collage,
        Nouvelle::Videe { .. } => Perte::Vidage,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Instant;

    use super::*;

    #[test]
    fn le_journal_ne_dit_aucun_chemin() {
        let prive = |nom: &str| PathBuf::from(r"C:\Privé").join(nom);
        let cibles = vec![prive("a.txt"), prive("b.txt")];
        let relus = |demande| Nouvelle::Relus {
            id: 1,
            origine: 1.into(),
            demande,
            relus: Vec::new(),
            demandee: Instant::now(),
        };
        let sources = cibles.clone();
        let nom = "Privé.txt".into();
        for (nouvelle, attendu) in [
            (
                relus(Demande::Corbeille { cibles }),
                "la mise à la corbeille de 2 éléments",
            ),
            (
                relus(Demande::Copier {
                    sources,
                    dossier: prive("c"),
                }),
                "la copie de 2 éléments",
            ),
            (
                relus(Demande::Renommer {
                    chemin: prive("a.txt"),
                    nom,
                }),
                "le renommage de 1 élément",
            ),
            (
                Nouvelle::PressePapiers {
                    id: 1,
                    fenetre: 1,
                    dossier: prive("c"),
                    lecture: Ok(None),
                    demandee: Instant::now(),
                },
                "la lecture du presse-papiers pour un collage",
            ),
        ] {
            assert_eq!(perte(&nouvelle).unwrap().to_string(), attendu);
        }
    }
}
