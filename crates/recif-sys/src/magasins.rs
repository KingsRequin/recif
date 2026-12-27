//! Trouver les jeux de ce PC, en lecture seule : le registre et les fichiers des magasins, que lit
//! `recif_core::magasins`, puis la présence de chaque dossier et la jaquette de chaque jeu.
//!
//! Un échec n'écarte que son magasin, sa bibliothèque ou son jeu ; un disque muet ne retient que ses jeux ([`voies`]).

mod declares;
mod fichiers;
mod jaquettes;
mod patience;
mod recherche;
mod registre;
mod voies;

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Instant, SystemTime};

use recif_core::magasins::releve::{Releve, Trouvaille};
use recif_core::magasins::{Magasin, Raison};
use windows::Win32::UI::Shell::FOLDERID_ProgramData;

use crate::disques::lettres_logiques;
use crate::dossiers::dossier_connu;
use fichiers::{Fichiers, FichiersDeWindows};
use patience::{DELAIS, patience};
use recherche::{Perte, Recherche};
use registre::{Registre, RegistreDeWindows};
use voies::Voies;

/// Ce qu'une recherche a donné.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resultat {
    pub trouvaille: Trouvaille,
    /// Ce qui a été écarté, ou n'a pas pu se lire : pour le journal.
    pub ecarts: Vec<Ecart>,
}

/// Pourquoi un jeu ou une bibliothèque manque. Ne nomme ni jeu, ni chemin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ecart {
    pub magasin: Magasin,
    pub cause: Cause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// Ce que le magasin a écrit ne fait pas un jeu.
    Raison(Raison),
    /// Windows a refusé la lecture, avec ce code.
    Windows(i32),
    Muet,
    /// La lecture a paniqué : le journal en dit plus.
    Panique,
}

impl fmt::Display for Ecart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} : ", self.magasin.nom())?;
        match self.cause {
            Cause::Raison(raison) => raison.fmt(f),
            Cause::Windows(code) => write!(f, "erreur Windows {code}"),
            Cause::Muet => f.write_str("le disque ne répond pas"),
            Cause::Panique => f.write_str("la lecture a échoué dans Récif"),
        }
    }
}

/// Où chercher ce que le registre ne dit pas.
struct Lieux {
    /// `C:\ProgramData`
    communs: Option<PathBuf>,
    /// Les racines des disques, où Xbox dit où sont ses jeux.
    racines: Vec<PathBuf>,
}

/// Cherche les jeux de ce PC, dont `avant` est le dernier relevé. Bloque jusqu'à la réponse de chaque disque, 30
/// secondes au plus : sur un ouvrier. Si elle dure plus d'une seconde, `premier` reçoit, une fois, ce que les disques
/// ont déjà dit : ce qui manque y est inconnu ([`Trouvaille::inconnus`]) ou pas su. Les deux résultats suivent
/// `avant`, jamais l'un l'autre.
pub fn chercher(avant: &Releve, premier: &mut dyn FnMut(Resultat)) -> Resultat {
    /// Un disque resté muet l'est aussi pour la recherche suivante.
    static VOIES: LazyLock<Arc<Voies>> = LazyLock::new(Arc::default);
    let racines = lettres_logiques().into_iter();
    let lieux = Lieux {
        communs: dossier_connu(&FOLDERID_ProgramData),
        racines: racines.map(|l| PathBuf::from(format!("{l}:\\"))).collect(),
    };
    let fichiers = Arc::new(FichiersDeWindows);
    let debut = Instant::now();
    let mut attendre = patience(DELAIS);
    let recherche = commencer(&RegistreDeWindows, fichiers, &lieux, &VOIES, avant);
    dater(recherche.finir(
        &mut attendre,
        &|| DELAIS.permet_de_revoir(debut.elapsed()),
        &mut |resultat| premier(dater(resultat)),
    ))
}

fn dater(mut resultat: Resultat) -> Resultat {
    let epoque = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    resultat.trouvaille.heure = epoque.map_or(0, |duree| duree.as_secs());
    resultat
}

type Attendre<'a> = voies::Attendre<'a, Recherche, Perte>;

/// Une recherche dont les premières lectures sont demandées : reste à la finir.
fn commencer(
    registre: &dyn Registre,
    fichiers: Arc<dyn Fichiers>,
    lieux: &Lieux,
    voies: &Arc<Voies>,
    avant: &Releve,
) -> Recherche {
    let mut recherche = Recherche::nouvelle(Arc::clone(voies), fichiers, avant.clone());
    recherche.commencer(declares::lire(registre), lieux);
    recherche
}

#[cfg(test)]
mod tests;
