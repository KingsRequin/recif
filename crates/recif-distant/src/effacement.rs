//! Effacer plusieurs fichiers d'un coup (R2749) : chacun est revu juste avant, relu juste après, et a son propre sort.

use recif_core::apercu::Jeton;
use recif_core::distant::{CheminDistant, Etat, Panne};

use crate::Lointain;

/// Vrai si celui de ce rang, qui est là-bas dans cet état, peut encore s'effacer : demandé au dernier moment.
pub type Juger<'a> = dyn FnMut(usize, &Etat) -> bool + 'a;

/// Ce que devient chacun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Efface {
    Parti,
    /// Il n'y était déjà plus.
    Absent,
    /// [`Juger`] l'a gardé.
    Garde,
    /// Il est encore là : relu, ou rien ne lui a été demandé.
    Refuse(Panne),
    /// Demandé, sans que rien dise si c'est fait. Va toujours avec une panne qui [ferme la session](Panne::ferme_la_session) : une neuve
    /// peut encore le dire.
    Incertain,
    /// Tout s'est arrêté avant lui : il est tel qu'avant.
    PasTente,
}

/// Le sort de chacun, dans l'ordre, et ce qui a tout arrêté.
pub type Effaces = (Vec<Efface>, Result<(), Panne>);

/// Le sort d'un seul, d'après ce qu'a rendu son geste ; et ce qui arrête aussi les suivants.
pub fn sort_d_un_seul(fait: Result<(), Panne>) -> (Efface, Result<(), Panne>) {
    match fait {
        Ok(()) => (Efface::Parti, Ok(())),
        Err(Panne::Introuvable) => (Efface::Absent, Ok(())),
        Err(Panne::Arretee) => (Efface::PasTente, fait),
        Err(panne) if panne.ferme_la_session() => (Efface::Incertain, fait),
        Err(panne) => (Efface::Refuse(panne), Ok(())),
    }
}

/// L'un après l'autre.
pub fn un_par_un<L: Lointain + ?Sized>(
    session: &mut L,
    chemins: &[&CheminDistant],
    mut juger: Option<&mut Juger>,
    jeton: &Jeton,
) -> Effaces {
    let mut sorts = vec![Efface::PasTente; chemins.len()];
    for (rang, chemin) in chemins.iter().enumerate() {
        if let Some(juger) = &mut juger {
            match session.etat(chemin, jeton) {
                Ok(etat) if juger(rang, &etat) => {}
                Ok(_) => {
                    sorts[rang] = Efface::Garde;
                    continue;
                }
                // Rien ne lui a été demandé : aucun doute.
                Err(panne) if panne.ferme_la_session() => return (sorts, Err(panne)),
                Err(panne) => {
                    let (sort, fait) = sort_d_un_seul(Err(panne));
                    sorts[rang] = sort;
                    if fait.is_err() {
                        return (sorts, fait);
                    }
                    continue;
                }
            }
        }
        let (sort, fait) = sort_d_un_seul(session.supprimer_fichier(chemin, jeton));
        sorts[rang] = sort;
        if fait.is_err() {
            return (sorts, fait);
        }
    }
    (sorts, Ok(()))
}
