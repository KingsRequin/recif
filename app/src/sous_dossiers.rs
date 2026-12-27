//! Où mènent le chemin de la barre d'adresse et le menu de sa petite flèche : les sous-dossiers d'un segment, lus par un
//! ouvrier.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use recif_core::chemin;
use recif_core::historique::Lieu;
use recif_core::tri::comparer_naturel;
use recif_sys::liste::{ErreurListe, lister};

use crate::exterieur;
use crate::ouvriers::{Retour, erreur_de_lancement, lancer};

/// Un segment du chemin, ou un sous-dossier que propose le menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// Le texte montré ; jamais pour agir.
    pub nom: String,
    /// Le dossier lui-même, sur ce PC (ses unités UTF-16 sont gardées) ou ailleurs.
    pub lieu: Lieu,
}

/// Les segments d'un chemin de ce PC, du disque au dossier.
pub fn segments(chemin: &Path) -> Vec<Destination> {
    let segments = exterieur::avec(|e| {
        let mut segments = chemin::segments(&e.chemin_montre(chemin));
        if let Some(fictif) = e.fictif()
            && let Some((racine, invente)) = fictif.montre.borrow().as_ref()
            && chemin.starts_with(racine)
        {
            // Le préfixe inventé mène au dossier d'essai, y compris ses parents fictifs.
            for segment in &mut segments {
                segment.chemin = match segment.chemin.strip_prefix(invente) {
                    Ok(suite) if !suite.as_os_str().is_empty() => racine.join(suite),
                    _ => racine.clone(),
                };
            }
        }
        segments
    });
    segments
        .into_iter()
        .map(|segment| Destination {
            nom: segment.nom,
            lieu: Lieu::sur(segment.chemin),
        })
        .collect()
}

/// La réponse de l'ouvrier : les sous-dossiers, en ordre naturel, ou pourquoi ils ne se lisent pas.
#[derive(Debug)]
pub struct SousDossiers {
    pub generation: u64,
    pub resultat: Result<Vec<Destination>, String>,
}

/// Lit sur un ouvrier les sous-dossiers de `dossier`. `courante` est le menu ouvert : dès
/// qu'il n'est plus celui de `generation` (menu refermé ou remplacé), la lecture s'arrête et
/// rien n'est envoyé.
pub fn lire_sous_dossiers(
    dossier: PathBuf,
    voir_caches: bool,
    generation: u64,
    courante: Arc<AtomicU64>,
    retour: Retour<SousDossiers>,
) {
    let ouvrier = {
        let retour = retour.clone();
        move || {
            let a_jour = || courante.load(Ordering::Relaxed) == generation;
            let resultat = lire(&dossier, voir_caches, &a_jour);
            if a_jour() {
                retour(SousDossiers {
                    generation,
                    resultat: resultat.map_err(|e| e.to_string()),
                });
            }
        }
    };
    if let Err(e) = lancer("recif-sous-dossiers", ouvrier) {
        retour(SousDossiers {
            generation,
            resultat: Err(erreur_de_lancement(&e).to_string()),
        });
    }
}

fn lire(
    racine: &Path,
    voir_caches: bool,
    a_jour: &dyn Fn() -> bool,
) -> Result<Vec<Destination>, ErreurListe> {
    let mut destinations = Vec::new();
    lister(racine, voir_caches, 256, &mut |lot| {
        if !a_jour() {
            return ControlFlow::Break(());
        }
        let dossiers = lot.into_iter().filter(|e| e.est_dossier);
        destinations.extend(dossiers.map(|e| Destination {
            lieu: Lieu::sur(racine.join(&e.nom)),
            nom: e.nom_affiche().into_owned(),
        }));
        ControlFlow::Continue(())
    })?;
    ranger(&mut destinations);
    Ok(destinations)
}

/// L'ordre du menu.
pub fn ranger(destinations: &mut [Destination]) {
    destinations.sort_by(|a, b| comparer_naturel(&a.nom, &b.nom));
}

/// Ce qui a ouvert le menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ancre {
    /// La flèche du segment de ce rang : ses sous-dossiers.
    Fleche(usize),
    /// « … » : les segments repliés du chemin.
    Plis,
}

/// Le menu ouvert, s'il y en a un.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub ancre: Ancre,
    /// La génération de sa lecture : une réponse d'un menu refermé est jetée.
    pub generation: u64,
    /// Le sous-dossier qui suit dans le chemin montré, marqué « ici ».
    pub ici: Option<Lieu>,
    /// `None` tant que la lecture n'est pas revenue.
    pub destinations: Option<Result<Vec<Destination>, String>>,
}

impl Menu {
    /// Applique la réponse de l'ouvrier ; faux si elle n'est pas pour ce menu.
    pub fn recevoir(&mut self, reponse: SousDossiers) -> bool {
        if reponse.generation != self.generation {
            return false;
        }
        self.destinations = Some(reponse.resultat);
        true
    }

    /// Vrai pour le sous-dossier qui suit dans le chemin, quelle que soit la casse tapée.
    pub fn est_ici(&self, lieu: &Lieu) -> bool {
        self.ici.as_ref().is_some_and(|ici| ici.meme_endroit(lieu))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn sous_dossiers_seuls_en_ordre_naturel() {
        let tmp = tempfile::tempdir().unwrap();
        for d in ["b", "a 10", "a 2"] {
            fs::create_dir(tmp.path().join(d)).unwrap();
        }
        fs::write(tmp.path().join("fichier.txt"), b"x").unwrap();
        let (envoi, reception) = mpsc::channel();
        lire_sous_dossiers(
            tmp.path().to_path_buf(),
            false,
            7,
            Arc::new(AtomicU64::new(7)),
            Arc::new(move |r| {
                let _ = envoi.send(r);
            }),
        );
        let reponse = reception.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(reponse.generation, 7);
        let destinations = reponse.resultat.unwrap();
        let noms: Vec<_> = destinations.iter().map(|d| d.nom.as_str()).collect();
        assert_eq!(noms, ["a 2", "a 10", "b"]);
        assert_eq!(destinations[2].lieu, Lieu::sur(tmp.path().join("b")));
    }

    #[test]
    fn ici_quelle_que_soit_la_casse() {
        let menu = Menu {
            ancre: Ancre::Fleche(0),
            generation: 1,
            ici: Some(Lieu::sur(r"E:\visuels".into())),
            destinations: None,
        };
        let images = Lieu::sur(r"E:\Visuels".into());
        assert!(menu.est_ici(&images));
        assert!(!menu.est_ici(&Lieu::sur(r"E:\Visuel".into())));
        assert!(!Menu { ici: None, ..menu }.est_ici(&images));
    }

    #[test]
    fn menu_referme_rien_n_est_envoye() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("a")).unwrap();
        let (envoi, reception) = mpsc::channel();
        lire_sous_dossiers(
            tmp.path().to_path_buf(),
            false,
            7,
            // Le menu 7 est déjà refermé : le menu en cours vaut 0.
            Arc::new(AtomicU64::new(0)),
            Arc::new(move |r| {
                let _ = envoi.send(r);
            }),
        );
        assert!(reception.recv_timeout(Duration::from_secs(2)).is_err());
    }

    #[test]
    fn sous_dossiers_d_une_racine_sans_double_barre() {
        let destinations = lire(Path::new(r"C:\"), false, &|| true).unwrap();
        assert!(
            destinations
                .iter()
                .any(|d| d.lieu.chemin == Path::new(r"C:\Windows"))
        );
    }

    #[test]
    fn menu_jette_la_reponse_d_un_autre_menu() {
        let mut menu = Menu {
            ancre: Ancre::Fleche(1),
            generation: 4,
            ici: Some(Lieu::sur("y".into())),
            destinations: None,
        };
        assert!(!menu.recevoir(SousDossiers {
            generation: 3,
            resultat: Ok(Vec::new()),
        }));
        assert_eq!(menu.destinations, None);
        assert!(menu.recevoir(SousDossiers {
            generation: 4,
            resultat: Err(ErreurListe::AccesRefuse.to_string()),
        }));
        assert_eq!(
            menu.destinations,
            Some(Err("Accès refusé à ce dossier".to_owned()))
        );
    }
}
