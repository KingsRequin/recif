//! Ce que devient un fichier lu au lancement : réécrit ou non, d'après ce qu'on y a trouvé.

use std::io;
use std::path::Path;

use recif_core::pages::Constat;
use recif_core::stockage::mettre_de_cote;

use crate::journal;

pub enum Ecriture {
    /// Ce qui change s'y écrit.
    Permise,
    /// Il ne doit pas se réécrire : ce qui change se perdra.
    Impossible,
    /// Cette instance n'écrit rien (un essai).
    Aucune,
}

/// D'après le `constat` de sa lecture. Un fichier abîmé, même en partie, est d'abord mis de côté ; celui qu'un Récif
/// plus récent a écrit, ou qui n'a pas pu se mettre de côté, ne sera pas réécrit. En erreur, Windows ne l'a pas laissé
/// lire. Sans `ecrire`, rien ne se touche.
pub fn ecriture(constat: Constat, chemin: &Path, ecrire: bool) -> io::Result<Ecriture> {
    let reecrit = match constat {
        Constat::Bon => true,
        Constat::PlusRecent(_) => false,
        Constat::Illisible(e) => return Err(e),
        Constat::Pertes(_) | Constat::Abime => ecrire
            && mettre_de_cote(chemin)
                .inspect_err(|e| {
                    journal::avertissement(format_args!(
                        "{} n'a pas pu être mis de côté : {e} ; il ne sera pas réécrit avant la \
                             prochaine session",
                        chemin.display()
                    ));
                })
                .is_ok(),
    };
    Ok(match (ecrire, reecrit) {
        (false, _) => Ecriture::Aucune,
        (true, true) => Ecriture::Permise,
        (true, false) => Ecriture::Impossible,
    })
}
