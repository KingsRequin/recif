//! Ce que les deux moteurs partagent pour écrire un provisoire.

use std::io::{ErrorKind, Read};

use recif_core::distant::{CheminDistant, Panne, nom_provisoire};

/// Les droits d'un fichier dont l'appelant ne dit rien.
pub const DROITS: u32 = 0o644;

/// Rien d'autre qu'un provisoire ne s'écrit ni ne se met en place (R2210).
pub fn un_provisoire(chemin: &CheminDistant) -> Result<(), Panne> {
    chemin.est_provisoire().then_some(()).ok_or(Panne::Interne)
}

/// Le second nom de ce provisoire, dans le même dossier : toujours le même, et jamais celui d'un autre.
pub fn jumeau(provisoire: &CheminDistant) -> Option<CheminDistant> {
    let (dossier, nom) = (provisoire.parent()?, provisoire.nom()?);
    let nom = str::from_utf8(nom.octets()).ok()?;
    let marque = nom.strip_prefix(".recif-")?.strip_suffix(".partiel")?;
    let marque = u64::from_str_radix(marque, 16).ok()?;
    let second = dossier.joindre(&nom_provisoire(!marque));
    second.est_provisoire().then_some(second)
}

/// Remplit `place`, sauf si la source finit avant ; rend combien d'octets.
pub fn remplir(source: &mut dyn Read, place: &mut [u8]) -> Result<usize, Panne> {
    let mut lus = 0;
    while lus < place.len() {
        match source.read(&mut place[lus..]) {
            Ok(0) => break,
            Ok(n) => lus += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Err(Panne::SourceIllisible),
        }
    }
    Ok(lus)
}
