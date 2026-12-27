//! Les 3MF : un zip dont `3D/3dmodel.model` dit, en XML, les objets et où les poser. Un objet est un
//! maillage, ou d'autres objets placés, parfois écrits dans une autre partie du même zip. Rien ne
//! s'extrait sur le disque, et la décompression s'arrête où s'arrête celle des archives (R405).

mod partie;

use std::collections::HashMap;

use recif_core::apercu::Jeton;
use zip::read::{Config, ZipFileEntry};
use zip::unstable::read::ZipIterable;

use self::partie::{Partie, Pose, Reference};
use super::Maillage;
use super::maillage::{Chantier, Haut, NULLE_PART};
use crate::Echec;
use crate::archives::OCTETS_MAX;
use crate::archives::flux::Borne;
use crate::source::Source;

/// Les parties du zip, les poses et les objets qu'elles disent, et les poses à suivre pour les
/// dessiner : au plus.
const PARTIES_MAX: usize = 10_000;
const POSES_MAX: usize = 100_000;
/// Un objet fait d'objets, faits d'objets… : au-delà, ils se contiennent eux-mêmes.
const PROFONDEUR_MAX: u32 = 32;

pub(super) fn lire(source: Source, jeton: &Jeton) -> Result<Maillage, Echec> {
    lire_borne(source, jeton, OCTETS_MAX)
}

/// [`lire`], en décompressant `octets_max` octets au plus.
pub(super) fn lire_borne(
    source: Source,
    jeton: &Jeton,
    octets_max: u64,
) -> Result<Maillage, Echec> {
    let mut paquet = Paquet::ouvrir(source, jeton, octets_max)?;
    let racine = paquet.racine()?;
    paquet.charger(&racine)?;
    let unite = paquet.lues[&racine].unite;
    let mut chantier = Chantier::default();
    // Dans l'ordre du fichier : la dernière empilée sort la première.
    let mut a_poser: Vec<(String, Pose, u32)> = Vec::new();
    for pose in paquet.lues[&racine].a_montrer().into_iter().rev() {
        a_poser.push((racine.clone(), pose, 0));
    }
    let mut suivies = a_poser.len();
    while let Some((partie, pose, profondeur)) = a_poser.pop() {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        let Reference {
            partie: autre,
            objet,
        } = &pose.reference;
        let partie = autre.clone().unwrap_or(partie);
        paquet.charger(&partie)?;
        let objet = paquet.lues[&partie].objets.get(objet);
        let objet = objet.ok_or(Echec::Illisible)?;
        let base = chantier.sommets();
        for &sommet in &objet.sommets {
            chantier.sommet(pose.place.placer(sommet))?;
        }
        let nombre = objet.sommets.len() as u32;
        for triangle in &objet.triangles {
            chantier.triangle(triangle.map(|i| if i < nombre { base + i } else { NULLE_PART }))?;
        }
        suivies += objet.composants.len();
        if suivies > POSES_MAX {
            return Err(Echec::TropGros);
        }
        if !objet.composants.is_empty() && profondeur == PROFONDEUR_MAX {
            return Err(Echec::Illisible);
        }
        for composant in objet.composants.iter().rev() {
            let place = pose.place.apres(&composant.place);
            let reference = composant.reference.clone();
            a_poser.push((partie.clone(), Pose { reference, place }, profondeur + 1));
        }
    }
    drop(paquet);
    chantier.finir("3MF", Haut::Z, unite)
}

/// Les parties d'un 3MF, chacune lue une fois, quand un objet la demande.
struct Paquet<'a> {
    source: Source,
    jeton: &'a Jeton,
    /// Ce qui peut encore se décompresser.
    reste: u64,
    /// Où sont les `.model`, par leur nom sans casse.
    entrees: HashMap<String, ZipFileEntry<'static>>,
    lues: HashMap<String, Partie>,
    /// Les poses et les objets lus.
    elements: usize,
}

impl<'a> Paquet<'a> {
    fn ouvrir(mut source: Source, jeton: &'a Jeton, reste: u64) -> Result<Self, Echec> {
        let mut entrees = HashMap::new();
        let mut zip =
            ZipIterable::try_new(&mut source, Config::default()).map_err(|_| Echec::Illisible)?;
        for entree in zip.files().map_err(|_| Echec::Illisible)? {
            let entree = entree.map_err(|_| Echec::Illisible)?;
            let nom = nom_de_partie(&String::from_utf8_lossy(entree.name_raw()));
            if nom.ends_with(".model") {
                if entrees.len() == PARTIES_MAX {
                    return Err(Echec::TropGros);
                }
                entrees.insert(nom, entree);
            }
        }
        Ok(Self {
            source,
            jeton,
            reste,
            entrees,
            lues: HashMap::new(),
            elements: 0,
        })
    }

    /// La partie par où commencer : celle que tous les logiciels écrivent, sinon la seule qui soit.
    fn racine(&self) -> Result<String, Echec> {
        const USUELLE: &str = "3d/3dmodel.model";
        if self.entrees.contains_key(USUELLE) {
            return Ok(USUELLE.to_owned());
        }
        let mut noms = self.entrees.keys();
        match (noms.next(), noms.next()) {
            (Some(nom), None) => Ok(nom.clone()),
            _ => Err(Echec::Illisible),
        }
    }

    fn charger(&mut self, nom: &str) -> Result<(), Echec> {
        if self.lues.contains_key(nom) {
            return Ok(());
        }
        let entree = self.entrees.remove(nom).ok_or(Echec::Illisible)?;
        if entree.encrypted() {
            return Err(Echec::Protege);
        }
        let flux = entree
            .with_reader(&mut self.source, Default::default())
            .map_err(|_| Echec::Illisible)?;
        let borne = Borne::new(flux, self.reste, self.jeton.clone());
        let place = POSES_MAX - self.elements;
        let (partie, reste) = Partie::lire(borne, place)?;
        self.reste = reste;
        self.elements += partie.elements();
        self.lues.insert(nom.to_owned(), partie);
        Ok(())
    }
}

/// Le nom d'une partie, sans casse ni « / » en tête : une référence en a un, pas le zip.
fn nom_de_partie(nom: &str) -> String {
    nom.trim_start_matches('/').to_lowercase()
}
