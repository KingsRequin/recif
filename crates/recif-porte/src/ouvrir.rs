//! Ce que Windows ouvre : Récif le montre et le dit dans un temps borné ; sinon, l'Explorateur. Jamais rien.

use std::ffi::OsStr;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::Duration;

use recif_sys::instance::{Quoi, chemin_des_unites};

use crate::cible::{pour_recif, se_montre};
use crate::monde::{Issue, Monde, Suivi};
use crate::passage::Passage;

/// Le temps laissé à une instance qui tourne pour montrer ce qu'on lui demande.
const PATIENCE: Duration = Duration::from_secs(1);
/// Le même, son démarrage compris.
const PATIENCE_AU_LANCEMENT: Duration = Duration::from_secs(5);

/// Un dossier, un disque ou un objet du shell ; `None` si Windows n'a rien dit de lisible.
pub fn ouvrir(monde: &dyn Monde, objet: Option<&OsStr>) -> bool {
    a_coup_sur(monde, objet, || trier(monde, objet))
}

fn trier(monde: &dyn Monde, objet: Option<&OsStr>) -> bool {
    match objet.and_then(|objet| pour_recif(monde, objet)) {
        Some(quoi) => montrer(monde, quoi, objet),
        None => rendre(monde, objet),
    }
}

/// Une panique de la porte ouvre l'Explorateur.
fn a_coup_sur(monde: &dyn Monde, objet: Option<&OsStr>, geste: impl FnOnce() -> bool) -> bool {
    sans_panique(geste)
        .or_else(|| sans_panique(|| rendre(monde, objet)))
        .unwrap_or_else(|| monde.ouvrir_l_explorateur(None).is_ok())
}

fn sans_panique<T>(geste: impl FnOnce() -> T) -> Option<T> {
    // Rien de ce qu'une panique laisse à moitié fait ne se relit : chaque geste repart du disque ou de Windows.
    catch_unwind(AssertUnwindSafe(geste)).ok()
}

fn montrer(monde: &dyn Monde, quoi: Quoi, objet: Option<&OsStr>) -> bool {
    // Rendu à l'instant, il revient sans que personne l'ait redemandé : l'Explorateur nous l'a renvoyé.
    let renvoye = monde.retour(objet).is_some_and(|retour| !retour.geste);
    if renvoye {
        return rendre(monde, objet);
    }
    match dans_recif(monde, &quoi) {
        Rendu::Montre => choisir_ensuite(monde, &quoi, objet),
        rendu => conclure(monde, objet, rendu),
    }
}

/// Ce qu'a donné Récif.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rendu {
    /// Il le montre, et l'on peut y choisir un élément.
    Montre,
    /// Un Récif d'avant l'ouvre.
    Ouvert,
    Rien,
    /// Il n'est plus installé.
    SansRecif,
}

fn dans_recif(monde: &dyn Monde, quoi: &Quoi) -> Rendu {
    if monde.installation_en_cours() {
        return Rendu::Rien;
    }
    let (reussi, rendu) = match monde.demander(quoi, PATIENCE) {
        Issue::Montre => (true, Rendu::Montre),
        Issue::Muette => (false, Rendu::Rien),
        // Un Récif d'avant : il ne sait ouvrir que son propre lancement.
        Issue::Incomprise => match (quoi, monde.recif()) {
            (Quoi::Dossier(unites), Some(recif)) => {
                let dossier: PathBuf = chemin_des_unites(unites);
                let lance = monde.lancer_recif(&recif, Some(&dossier));
                (lance.is_ok(), Rendu::Ouvert)
            }
            _ => (false, Rendu::Rien),
        },
        Issue::Absente => match monde.recif() {
            Some(recif) => {
                let montre = monde.lancer_recif(&recif, None).is_ok()
                    && monde.demander_au_neuf(quoi, PATIENCE_AU_LANCEMENT) == Issue::Montre;
                (montre, Rendu::Montre)
            }
            None => (true, Rendu::SansRecif),
        },
    };
    if reussi { rendu } else { Rendu::Rien }
}

fn conclure(monde: &dyn Monde, objet: Option<&OsStr>, rendu: Rendu) -> bool {
    match rendu {
        Rendu::Montre | Rendu::Ouvert => true,
        Rendu::Rien => rendre(monde, objet),
        Rendu::SansRecif => sans_recif(monde, objet),
    }
}

/// Le dossier se montre : une appli qui voulait y montrer un élément le dit maintenant. Si Récif ne l'y choisit pas, on
/// y est parti ailleurs, et la demande était peut-être celle d'un second geste, que la porte a prise à Windows : le
/// dossier se rouvre.
fn choisir_ensuite(monde: &dyn Monde, quoi: &Quoi, objet: Option<&OsStr>) -> bool {
    let Quoi::Dossier(unites) = quoi else {
        return true;
    };
    let dossier: PathBuf = chemin_des_unites(unites);
    // Le dossier est ouvert : une panique ici n'en ouvre pas un second.
    let Some(nom) = sans_panique(|| monde.attendre_un_choix(&dossier)).flatten() else {
        return true;
    };
    let choisi = || sans_panique(|| monde.choisir(&dossier, &nom)).unwrap_or(false);
    if choisi() {
        return true;
    }
    let rendu = dans_recif(monde, quoi);
    if rendu == Rendu::Montre {
        // Rouvert, il se voit : un second refus n'y change rien.
        choisi();
    }
    conclure(monde, objet, rendu)
}

/// Récif n'est plus là où l'installation l'a mis : Windows reprend ses dossiers.
fn sans_recif(monde: &dyn Monde, objet: Option<&OsStr>) -> bool {
    let rendues = monde.rendre_les_cles();
    let ouvert = rendre(monde, objet);
    monde.dire(&match rendues {
        Ok(()) => "Récif est introuvable : l'Explorateur de Windows a repris l'ouverture des dossiers.".to_owned(),
        Err(erreur) => format!("Récif est introuvable, et l'ouverture des dossiers n'a pas pu être rendue à Windows : {erreur}. {}", a_la_main(monde)),
    });
    ouvert
}

/// Ce que l'utilisateur tape si même la porte n'y arrive pas.
fn a_la_main(monde: &dyn Monde) -> String {
    let secours = monde.secours();
    format!(
        "Pour la rendre : touche Windows, taper « powershell », Entrée, puis :\n\npowershell -ExecutionPolicy Bypass -File \"{}\"",
        secours.display()
    )
}

/// Un moyen d'ouvrir l'Explorateur pendant que nos clés sont là.
struct Moyen {
    ouvrir: fn(&dyn Monde, Option<&OsStr>) -> io::Result<()>,
    /// Comment se reconnaît l'objet, si ce moyen nous le renvoie ; `None` s'il ne le peut pas.
    suivi: Option<Suivi>,
}

/// Dans l'ordre où ils s'essaient ; le dernier se répète. L'ordre et le suivi ne se disent qu'ici.
const MOYENS: [Moyen; 2] = [
    Moyen {
        ouvrir: |monde, objet| monde.par_la_cle_de_la_machine(objet),
        suivi: Some(Suivi::Herite),
    },
    // Personne n'a encore vu si `explorer.exe <dossier>` nous revient : il est suivi comme s'il le faisait. S'il ne
    // revient jamais, `None` lui épargne sa marque.
    Moyen {
        ouvrir: |monde, objet| monde.ouvrir_l_explorateur(objet),
        suivi: Some(Suivi::Fichier),
    },
];

/// Rend l'objet à l'Explorateur. S'il revient ici, Windows nous le renvoie : le moyen suivant, puis le dernier encore.
/// Nos clés ne se rendent que s'il revient sans fin, ou si rien n'ouvre l'Explorateur.
pub fn rendre(monde: &dyn Monde, objet: Option<&OsStr>) -> bool {
    let montrable = objet.filter(|objet| se_montre(monde, objet));
    let retour = monde.retour(objet);
    if !retour.is_some_and(|retour| retour.sans_fin()) {
        // Redemandé par quelqu'un, il repart du premier.
        let renvoye = retour.filter(|retour| !retour.geste);
        let premier = renvoye.map_or(0, |retour| retour.passage.rang + 1);
        let deja = retour.map_or(Passage::default(), |retour| retour.passage);
        let suite = MOYENS.iter().enumerate();
        for (rang, moyen) in suite.skip(premier.min(MOYENS.len() - 1)) {
            // Sans cette marque, une boucle n'aurait pas de fin.
            let suivi = moyen.suivi.map_or(Ok(()), |suivi| {
                monde.marquer(objet, Passage { rang, ..deja }, suivi)
            });
            match suivi.and_then(|()| (moyen.ouvrir)(monde, montrable)) {
                Ok(()) => return true,
                // Il peut encore aboutir : un autre moyen ouvrirait une seconde fenêtre.
                Err(erreur) if erreur.kind() == io::ErrorKind::TimedOut => {
                    monde.dire("L'Explorateur de Windows ne répond pas : le dossier s'ouvrira quand il répondra.");
                    match monde.attendre_la_cle_de_la_machine() {
                        Ok(()) => return true,
                        Err(erreur) if erreur.kind() == io::ErrorKind::TimedOut => return false,
                        // Il a fini par refuser.
                        Err(_) => {}
                    }
                }
                Err(_) => {}
            }
        }
    }
    let rendues = monde.rendre_les_cles();
    // Les clés rendues, il ne peut plus revenir ; encore là, il reviendrait sans fin.
    let ouvert = rendues.is_ok() && monde.ouvrir_l_explorateur(montrable).is_ok();
    monde.dire(&match rendues {
        Ok(()) => "L'Explorateur ne s'ouvrait pas à travers Récif : il a repris l'ouverture des dossiers. Elle se rend à Récif dans ses réglages.".to_owned(),
        Err(erreur) => format!("L'Explorateur ne s'ouvre pas à travers Récif, et l'ouverture des dossiers n'a pas pu être rendue à Windows : {erreur}. {}", a_la_main(monde)),
    });
    ouvert
}

#[cfg(test)]
mod tests;
