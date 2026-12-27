//! Une même fenêtre passée par beaucoup de largeurs en un seul rendu : une photo à chacune. Un
//! processus par largeur dessine les mêmes pixels, bien plus lentement.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::*;

/// Dès cette largeur, la barre latérale se montre dépliée d'elle-même ([`taille`]) : on n'y arrive
/// pas depuis une fenêtre plus étroite, où un geste l'a dépliée.
const DEPLIEE_SEULE: u32 = 1400;

/// Une fenêtre à montrer à toute largeur.
pub(super) struct Fenetre {
    pub hauteur: u32,
    pub echelle: &'static str,
    /// Les fichiers du dossier (TOML).
    pub fichiers: String,
    /// Les lieux distants (TOML) ; vide : aucun.
    pub hotes: &'static str,
    /// Ce qui se fait avant la première photo (TOML), la fenêtre à sa taille.
    pub gestes: String,
}

/// Les photos d'une fenêtre, lues une à une : à elles toutes, elles tiendraient trop de mémoire.
#[derive(Default)]
pub(super) struct Photos {
    /// Chaque rendu, et sa première largeur.
    rendus: Vec<(u32, Essai)>,
}

impl Photos {
    pub(super) fn a(&self, largeur: u32) -> Image {
        let suivant = (self.rendus).partition_point(|&(premiere, _)| premiere <= largeur);
        let (_, essai) = &self.rendus[suivant - 1];
        Image::lire(&essai.dossier.path().join(format!("{largeur}.png")))
    }
}

/// Les photos de chaque fenêtre à chacune de `largeurs`, rangées par ordre croissant.
pub(super) fn photographier(fenetres: &[Fenetre], largeurs: &[u32]) -> Vec<Photos> {
    assert!(largeurs.is_sorted(), "{largeurs:?}");
    let depliees = largeurs.partition_point(|&largeur| largeur < DEPLIEE_SEULE);
    let (etroites, larges) = largeurs.split_at(depliees);
    let tranches: Vec<&[u32]> = (etroites.chunks(TRANCHE))
        .chain(larges.chunks(TRANCHE))
        .collect();
    let rendus: Vec<(usize, &[u32])> = (0..fenetres.len())
        .flat_map(|fenetre| tranches.iter().map(move |&tranche| (fenetre, tranche)))
        .collect();
    let faits = mesurer(&rendus, |&(fenetre, tranche)| {
        fenetres[fenetre].photographier(tranche)
    });
    let mut photos: Vec<Photos> = fenetres.iter().map(|_| Photos::default()).collect();
    for ((fenetre, tranche), essai) in rendus.into_iter().zip(faits) {
        photos[fenetre].rendus.push((tranche[0], essai));
    }
    photos
}

/// Les largeurs d'un même rendu, au plus : il n'occupe qu'un cœur, et plusieurs se partagent les autres.
const TRANCHE: usize = 20;

impl Fenetre {
    fn photographier(&self, largeurs: &[u32]) -> Essai {
        let essai = Essai::nouveau();
        let premiere = largeurs[0];
        let mut gestes = format!("{}, {}", taille(premiere, self.hauteur), self.gestes);
        for &largeur in largeurs {
            if largeur != premiere {
                gestes += &format!(", {{ taille = [{largeur}.0, {}.0] }}", self.hauteur);
            }
            gestes += &format!(r#", {{ photo = "{largeur}.png" }}"#);
        }
        let nom = format!("depuis-{premiere}");
        let contenu = format!(
            "hotes = [{}]\nfichiers = [{}]\ngestes = [{gestes}]",
            self.hotes, self.fichiers
        );
        let scenario = essai.scenario(&nom, &contenu);
        let options = ["--echelle", self.echelle];
        let rendu = essai.rendre(&scenario, &format!("{nom}-fin.png"), &options);
        rendu.reussi();
        essai
    }
}

/// Ce que `mesure` dit de chacun des `sujets`, dans leur ordre ; plusieurs à la fois.
pub(super) fn mesurer<S: Sync, M: Send>(sujets: &[S], mesure: impl Fn(&S) -> M + Sync) -> Vec<M> {
    let suivant = AtomicUsize::new(0);
    let mesures = Mutex::new(Vec::with_capacity(sujets.len()));
    std::thread::scope(|fils| {
        for _ in 0..6 {
            fils.spawn(|| {
                loop {
                    let i = suivant.fetch_add(1, Ordering::Relaxed);
                    let Some(sujet) = sujets.get(i) else { break };
                    let faite = mesure(sujet);
                    let mut mesures = mesures.lock().unwrap_or_else(PoisonError::into_inner);
                    mesures.push((i, faite));
                }
            });
        }
    });
    let mut mesures = mesures.into_inner().unwrap_or_else(PoisonError::into_inner);
    mesures.sort_by_key(|&(i, _)| i);
    mesures.into_iter().map(|(_, mesure)| mesure).collect()
}
