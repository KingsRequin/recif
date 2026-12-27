//! Le travail du processus de la vidéo (R437) : tient mpv, une instance pour la vidéo et une pour le
//! son, et fait les ordres dans leur ordre. Il n'a personne à ménager : si mpv se coince, il se
//! coince avec lui, et Récif le tue.

use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use super::echange::{Nouvelle, Ordre, lire_ordre};
use super::{EvenementLecteur, Lecteur};
use crate::Echec;

/// Cinq fichiers en font 30 Ko : au-delà, ce sont des restes.
const NUANCEURS_MAX: u64 = 8 << 20;

/// Fait les ordres d'`entree` jusqu'à ce qu'elle se ferme, avec la DLL `dll` ; mpv garde ses
/// nuanceurs compilés dans le dossier `cache`. `muet`, rien ne s'entend jamais, même son rétabli.
pub fn servir(
    dll: &Path,
    cache: Option<&Path>,
    muet: bool,
    entree: impl Read,
    sortie: impl Write + Send + 'static,
) {
    // Un essai n'écrit rien chez l'utilisateur.
    let cache = cache.filter(|_| !cfg!(feature = "garde-essais"));
    let cache = cache.map(preparer);
    let sortie = Mutex::new(sortie);
    let mut service = Service {
        dll,
        cache: cache.clone().and_then(Result::ok),
        muet,
        fond: String::new(),
        dire: Arc::new(move |nouvelle| {
            // Une nouvelle par écriture : elles viennent de plusieurs fils. Sans lecteur au bout,
            // l'entrée se ferme aussi.
            let mut sortie = sortie.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = sortie.write_all(&nouvelle.en_octets());
        }),
        video: None,
        son: None,
        au_son: false,
    };
    if let Some(Err(cause)) = cache {
        (service.dire)(Nouvelle::Note(cause));
    }
    let mut entree = BufReader::new(entree);
    while let Ok(ordre) = lire_ordre(&mut entree) {
        service.faire(ordre);
    }
}

struct Service<'a> {
    dll: &'a Path,
    cache: Option<&'a Path>,
    muet: bool,
    fond: String,
    dire: Arc<dyn Fn(Nouvelle) + Send + Sync>,
    video: Option<Lecteur>,
    son: Option<Lecteur>,
    /// Le dernier fichier chargé est un son : les réglages vont à lui.
    au_son: bool,
}

impl Service<'_> {
    fn faire(&mut self, ordre: Ordre) {
        match ordre {
            Ordre::Fond(fond) => self.fond = fond,
            Ordre::Charger {
                chargement,
                chemin,
                wid,
            } => {
                self.arreter();
                self.au_son = wid.is_none();
                if self.courant().is_none() {
                    self.demarrer(chargement, wid);
                }
                if let Some(lecteur) = self.courant() {
                    lecteur.charger(&chemin, chargement);
                }
            }
            Ordre::Arreter => self.arreter(),
            Ordre::Pause(oui) => self.regler(|lecteur| lecteur.pause(oui)),
            Ordre::Chercher(secondes) => self.regler(|lecteur| lecteur.chercher(secondes)),
            Ordre::Son(oui) => self.regler(|lecteur| lecteur.son(oui)),
        }
    }

    fn courant(&mut self) -> &mut Option<Lecteur> {
        if self.au_son {
            &mut self.son
        } else {
            &mut self.video
        }
    }

    fn regler(&mut self, regler: impl FnOnce(&Lecteur)) {
        if let Some(lecteur) = self.courant() {
            regler(lecteur);
        }
    }

    fn arreter(&mut self) {
        self.regler(Lecteur::arreter);
    }

    /// Démarre l'instance du genre courant pour ce chargement, ou dit pourquoi elle n'est pas là.
    fn demarrer(&mut self, chargement: u64, wid: Option<isize>) {
        let dire = Arc::clone(&self.dire);
        let ecouter = Box::new(move |nouvelle| dire(nouvelle));
        match Lecteur::demarrer(self.dll, wid, &self.fond, self.cache, self.muet, ecouter) {
            Ok(lecteur) => *self.courant() = Some(lecteur),
            Err(refus) => {
                (self.dire)(Nouvelle::Note(refus.cause));
                let evenement = match refus.echec {
                    Echec::Absent => EvenementLecteur::Absent,
                    _ => EvenementLecteur::Erreur,
                };
                (self.dire)(Nouvelle::Dit {
                    chargement,
                    evenement,
                });
            }
        }
    }
}

/// Le dossier `cache`, prêt : mpv n'y écrirait rien s'il n'existait pas. Sinon, pourquoi.
pub(super) fn preparer(cache: &Path) -> Result<&Path, String> {
    match std::fs::create_dir_all(cache) {
        Ok(()) => {
            vider_au_dela(cache, NUANCEURS_MAX);
            Ok(cache)
        }
        Err(erreur) => Err(format!("nuanceurs non gardés ({erreur})")),
    }
}

/// Supprime les fichiers de `dossier` s'ils pèsent plus de `limite` octets en tout. mpv n'en retire
/// jamais aucun, et chaque pilote graphique y ajoute les siens. Ce qui ne s'efface pas reste : la
/// vidéo s'en passe.
fn vider_au_dela(dossier: &Path, limite: u64) {
    // Un lien mènerait à des fichiers qui ne sont pas à Récif.
    if !std::fs::symlink_metadata(dossier).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(contenu) = std::fs::read_dir(dossier) else {
        return;
    };
    let fichiers: Vec<_> = contenu
        .flatten()
        .filter_map(|e| Some((e.path(), e.metadata().ok().filter(|m| m.is_file())?.len())))
        .collect();
    if fichiers.iter().map(|(_, taille)| taille).sum::<u64>() > limite {
        for (chemin, _) in fichiers {
            let _ = std::fs::remove_file(chemin);
        }
    }
}
