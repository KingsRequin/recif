//! `Debug` des messages : leur genre et leur longueur seulement. Ni nom, ni chemin, ni contenu n'ira au journal par mégarde.

use std::fmt;

use super::{Demande, Nomme, Reponse};

impl fmt::Debug for Demande<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        dire("Demande", &self.ecrire(0), f)
    }
}

impl fmt::Debug for Reponse<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Statut(statut) => write!(f, "Statut({statut})"),
            _ => dire("Reponse", &self.ecrire(0), f),
        }
    }
}

impl fmt::Debug for Nomme<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Nomme(…)")
    }
}

fn dire(quoi: &str, paquet: &[u8], f: &mut fmt::Formatter) -> fmt::Result {
    write!(f, "{quoi}(genre {}, {} octets)", paquet[4], paquet.len())
}
