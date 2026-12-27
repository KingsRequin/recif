//! Le carnet des provisoires qu'une écriture a laissés chez un hôte (R2213) : notés avant d'exister, rayés une fois effacés ou à
//! leur place. Seul un provisoire noté s'efface, à son nom exact ; tout autre reste, même s'il lui ressemble.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use recif_core::distant::{CheminDistant, Hote, LieuDistant};
use recif_core::stockage::{ecrire_json, lire_octets, mettre_de_cote};
use recif_sys::incidents::signaler;

/// Le fichier n'existe que s'il y a quelque chose à noter ; un seul Récif l'ouvre.
pub struct Carnet {
    fichier: PathBuf,
    /// Lues au premier besoin.
    notes: Mutex<Option<Notes>>,
}

#[derive(Default)]
struct Notes {
    /// Ceux dont plus aucune session ne s'occupe.
    laisses: Vec<LieuDistant>,
    en_cours: Vec<LieuDistant>,
    /// Le fichier est là, et ne s'est pas laissé lire : le réécrire perdrait ce qu'il dit.
    illisible: bool,
}

impl Notes {
    fn lire(fichier: &PathBuf) -> Self {
        let mut notes = Self::default();
        match lire_octets(fichier) {
            Ok(None) => {}
            Ok(Some(lu)) => match serde_json::from_slice(&lu) {
                Ok(laisses) => notes.laisses = laisses,
                Err(_) => {
                    let ote = mettre_de_cote(fichier).and_then(|_| fs::remove_file(fichier));
                    notes.illisible = ote.is_err();
                    signaler("Le carnet des envois en cours est abîmé : il est mis de côté");
                }
            },
            Err(e) => {
                notes.illisible = true;
                signaler(format_args!(
                    "Le carnet des envois en cours ne se lit pas : {}",
                    e.kind()
                ));
            }
        }
        // Retouché à la main, il ne désigne rien d'autre que des provisoires.
        notes.laisses.retain(|lieu| lieu.chemin.est_provisoire());
        notes
    }

    /// Vrai s'il y était.
    fn oter(&mut self, lieu: &LieuDistant) -> bool {
        let avant = self.laisses.len() + self.en_cours.len();
        self.laisses.retain(|autre| autre != lieu);
        self.en_cours.retain(|autre| autre != lieu);
        avant != self.laisses.len() + self.en_cours.len()
    }

    fn ecrire(&self, fichier: &PathBuf) {
        if self.illisible {
            return;
        }
        let tous: Vec<_> = self.laisses.iter().chain(&self.en_cours).collect();
        let ecrit = match tous.is_empty() {
            false => ecrire_json(fichier, &tous),
            true => match fs::remove_file(fichier) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                autre => autre,
            },
        };
        if let Err(e) = ecrit {
            signaler(format_args!(
                "Le carnet des envois en cours ne s'est pas écrit : {}",
                e.kind()
            ));
        }
    }
}

impl Carnet {
    pub fn nouveau(fichier: PathBuf) -> Self {
        Self {
            fichier,
            notes: Mutex::new(None),
        }
    }

    fn avec<R>(&self, f: impl FnOnce(&mut Notes, &PathBuf) -> R) -> R {
        let mut notes: MutexGuard<Option<Notes>> =
            self.notes.lock().unwrap_or_else(PoisonError::into_inner);
        f(
            notes.get_or_insert_with(|| Notes::lire(&self.fichier)),
            &self.fichier,
        )
    }
}

/// Ce qu'une session note au carnet ; lâchée, ce qu'elle n'a pas rayé est laissé là-bas.
#[derive(Default)]
pub struct Suivi(Option<(Arc<Carnet>, Hote, Vec<LieuDistant>)>);

impl Suivi {
    pub fn nouveau(carnet: Arc<Carnet>, hote: Hote) -> Self {
        Self(Some((carnet, hote, Vec::new())))
    }

    /// Ceux qui ont été laissés dans ce dossier de cet hôte.
    pub fn laisses(&self, dossier: &CheminDistant) -> Vec<CheminDistant> {
        let Some((carnet, hote, _)) = &self.0 else {
            return Vec::new();
        };
        let ici = |lieu: &&LieuDistant| {
            lieu.hote == *hote && lieu.chemin.parent().as_ref() == Some(dossier)
        };
        carnet.avec(|notes, _| {
            let laisses = notes.laisses.iter().filter(ici);
            laisses.map(|lieu| lieu.chemin.clone()).collect()
        })
    }

    pub fn noter(&mut self, chemin: &CheminDistant) {
        self.noter_tous([chemin]);
    }

    /// Le fichier ne s'écrit qu'une fois.
    pub fn noter_tous<'a>(&mut self, chemins: impl IntoIterator<Item = &'a CheminDistant>) {
        let Some((carnet, hote, siens)) = &mut self.0 else {
            return;
        };
        let lieux = lieux(hote, chemins);
        siens.extend_from_slice(&lieux);
        carnet.avec(|notes, fichier| {
            for lieu in lieux {
                notes.oter(&lieu);
                notes.en_cours.push(lieu);
            }
            notes.ecrire(fichier);
        });
    }

    pub fn rayer(&mut self, chemin: &CheminDistant) {
        self.rayer_tous([chemin]);
    }

    /// Le fichier ne s'écrit qu'une fois, et seulement s'il change.
    pub fn rayer_tous<'a>(&mut self, chemins: impl IntoIterator<Item = &'a CheminDistant>) {
        let Some((carnet, hote, siens)) = &mut self.0 else {
            return;
        };
        let lieux = lieux(hote, chemins);
        siens.retain(|autre| !lieux.contains(autre));
        carnet.avec(|notes, fichier| {
            let otes = lieux.iter().filter(|lieu| notes.oter(lieu)).count();
            if otes > 0 {
                notes.ecrire(fichier);
            }
        });
    }
}

fn lieux<'a>(
    hote: &Hote,
    chemins: impl IntoIterator<Item = &'a CheminDistant>,
) -> Vec<LieuDistant> {
    let lieu = |chemin: &CheminDistant| LieuDistant {
        hote: hote.clone(),
        chemin: chemin.clone(),
    };
    chemins.into_iter().map(lieu).collect()
}

impl Drop for Suivi {
    fn drop(&mut self) {
        if let Some((carnet, _, siens)) = &mut self.0
            && !siens.is_empty()
        {
            // Le fichier les dit déjà.
            carnet.avec(|notes, _| {
                notes.en_cours.retain(|lieu| !siens.contains(lieu));
                notes.laisses.append(siens);
            });
        }
    }
}

#[cfg(test)]
mod tests;
