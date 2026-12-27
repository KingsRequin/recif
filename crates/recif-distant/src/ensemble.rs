//! Envoyer d'un coup plusieurs petits fichiers d'un même dossier (R2741) : chacun passe par les mêmes étapes qu'un fichier seul, mais
//! une étape se demande pour tous à la fois. Seul, un petit fichier passe l'essentiel de son temps à attendre des réponses.

use std::io::Cursor;
use std::sync::Arc;

use recif_core::apercu::Jeton;
use recif_core::distant::{CheminDistant, Etat, Panne, Voulu};

use crate::Lointain;

/// Le plus de fichiers d'un ensemble : au-delà, l'attente ne compte déjà plus.
pub const FICHIERS_MAX: usize = 64;

/// Le plus long fichier qui s'y prend : ensuite, c'est le débit qui compte, et un fichier seul l'a déjà.
pub const TAILLE_MAX: u64 = 256 << 10;

/// Le plus d'octets d'un ensemble, qui est tout entier en mémoire.
pub const OCTETS_MAX: u64 = 4 << 20;

/// Un petit fichier, lu en entier.
pub struct Petit {
    /// Un [provisoire](CheminDistant::est_provisoire), dans le même dossier que l'arrivée.
    pub provisoire: CheminDistant,
    pub arrivee: CheminDistant,
    pub octets: Vec<u8>,
    pub voulu: Voulu,
}

/// Ce que devient chacun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// À sa place. `ecrit` : l'état relu avant qu'il la prenne ; `droits` : ceux qu'il y a.
    La { ecrit: Etat, droits: Option<u32> },
    /// Refusé, comme par [`Lointain::ecrire_provisoire`] ou [`Lointain::mettre_en_place`] : rien n'est arrivé sous son nom, et son
    /// provisoire est effacé.
    Refuse(Panne),
    /// Parti vers sa place, sans que rien dise s'il y est. Écrit ainsi.
    Incertain(Etat),
    /// Tout s'est arrêté avant qu'il parte vers sa place.
    PasParti,
}

/// Le sort de chacun, dans l'ordre, et ce qui a tout arrêté.
pub type Envoyes = (Vec<Sort>, Result<(), Panne>);

/// L'ensemble, un fichier après l'autre.
pub fn un_par_un<L: Lointain + ?Sized>(
    session: &mut L,
    petits: &[Petit],
    jeton: &Jeton,
) -> Envoyes {
    let mut sorts = vec![Sort::PasParti; petits.len()];
    for (petit, sort) in petits.iter().zip(&mut sorts) {
        match un_seul(session, petit, jeton) {
            Ok(fait) => *sort = fait,
            Err((dernier, panne)) => {
                *sort = dernier;
                return (sorts, Err(panne));
            }
        }
    }
    (sorts, Ok(()))
}

/// Le sort d'un fichier ; une panne qui arrête aussi les suivants est à part.
fn un_seul<L: Lointain + ?Sized>(
    session: &mut L,
    petit: &Petit,
    jeton: &Jeton,
) -> Result<Sort, (Sort, Panne)> {
    let Petit {
        provisoire,
        arrivee,
        octets,
        voulu,
    } = petit;
    let arrete_tout = |panne: Panne| panne.ferme_la_session() || panne == Panne::Arretee;
    let (source, taille) = (&mut Cursor::new(octets), octets.len() as u64);
    let ecrit = session.ecrire_provisoire(provisoire, source, taille, voulu, jeton, &mut |_| {});
    let ecrit = match ecrit {
        Ok(ecrit) => ecrit,
        Err(panne) if arrete_tout(panne) => return Err((Sort::PasParti, panne)),
        Err(panne) => return Ok(Sort::Refuse(panne)),
    };
    let Err(panne) = session.mettre_en_place(provisoire, arrivee, jeton) else {
        // Une panne ici ne change rien à ce qui est arrivé : le suivant la verra.
        let la = session.etat_suivi(arrivee, jeton);
        let droits = la.ok().and_then(|la| la.droits);
        return Ok(Sort::La { ecrit, droits });
    };
    if panne.ferme_la_session() {
        return Err((Sort::Incertain(ecrit), panne));
    }
    // Même après un arrêt ; s'il reste, le carnet le dit.
    let _ = session.supprimer_fichier(provisoire, &Jeton::new(Arc::default(), 0));
    match arrete_tout(panne) {
        true => Err((Sort::PasParti, panne)),
        false => Ok(Sort::Refuse(panne)),
    }
}
