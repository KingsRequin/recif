//! Les glTF : binaires (`.glb`), ou en texte (`.gltf`) quand leurs données y sont écrites. Chaque nœud
//! place son morceau par sa matrice et celles de ses parents. Une adresse vers un autre fichier ne
//! s'ouvre jamais.

mod donnees;
mod fiche;

use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io::{Read, Seek, SeekFrom};

use self::donnees::Donnees;
use self::fiche::{Accesseur, Fiche, Primitive};
use super::Maillage;
use super::maillage::{Chantier, Haut, NULLE_PART};
use super::matrice::Matrice;
use crate::Echec;
use crate::source::Source;

/// Le JSON d'un glTF, et un `.gltf` entier.
const JSON_MAX: u64 = 64 << 20;
/// Les objets de ce JSON : chacun prend au plus quelques centaines d'octets une fois lu.
const OBJETS_MAX: usize = 500_000;
/// Ses virgules : les listes de nœuds n'ont pas d'objet à compter.
const VIRGULES_MAX: usize = 16 << 20;

const JSON: u32 = u32::from_le_bytes(*b"JSON");
const BIN: u32 = u32::from_le_bytes(*b"BIN\0");

pub(super) fn lire(mut source: Source) -> Result<Maillage, Echec> {
    let mut entete = [0; 12];
    source
        .read_exact(&mut entete)
        .map_err(|_| Echec::Illisible)?;
    if !entete.starts_with(b"glTF") {
        return Err(Echec::Illisible);
    }
    // Le glTF 1 range tout autrement.
    if entete[4..8] != 2_u32.to_le_bytes() {
        return Err(Echec::SansLecteur);
    }
    let (_, longueur) = morceau(&mut source)?
        .filter(|&(genre, _)| genre == JSON)
        .ok_or(Echec::Illisible)?;
    if longueur > JSON_MAX {
        return Err(Echec::TropGros);
    }
    let mut json = Vec::new();
    let lu = source.by_ref().take(longueur).read_to_end(&mut json);
    lu.map_err(|_| Echec::Illisible)?;
    let fiche = analyser(&json)?;
    // Les données suivent d'ordinaire ; un morceau inconnu peut s'intercaler.
    let mut binaire = None;
    while let Some((genre, longueur)) = morceau(&mut source)? {
        let debut = source.stream_position().map_err(|_| Echec::Illisible)?;
        if genre == BIN {
            binaire = Some((source, debut, longueur));
            break;
        }
        let suite = SeekFrom::Start(debut + longueur);
        source.seek(suite).map_err(|_| Echec::Illisible)?;
    }
    batir(&fiche, Donnees::du_fichier(binaire), "glTF binaire")
}

/// Un glTF en texte, dont les données sont écrites en base 64.
pub(super) fn lire_un_gltf(mut source: Source) -> Result<Maillage, Echec> {
    if source.longueur() > JSON_MAX {
        return Err(Echec::TropGros);
    }
    let mut json = Vec::new();
    source
        .read_to_end(&mut json)
        .map_err(|_| Echec::Illisible)?;
    drop(source);
    let json = json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&json);
    batir(&analyser(json)?, Donnees::du_fichier(None), "glTF")
}

/// Le genre et la longueur du morceau suivant, qui tient dans le fichier ; `None` à la fin.
fn morceau(source: &mut Source) -> Result<Option<(u32, u64)>, Echec> {
    if source.a_la_fin() {
        return Ok(None);
    }
    let mut entete = [0; 8];
    source
        .read_exact(&mut entete)
        .map_err(|_| Echec::Illisible)?;
    let [a, b, c, d, genre @ ..] = entete;
    let longueur = u64::from(u32::from_le_bytes([a, b, c, d]));
    let ici = source.stream_position().map_err(|_| Echec::Illisible)?;
    if longueur > source.longueur() - ici {
        return Err(Echec::Illisible);
    }
    Ok(Some((u32::from_le_bytes(genre), longueur)))
}

fn analyser(json: &[u8]) -> Result<Fiche<'_>, Echec> {
    let nombre = |voulu: u8| json.iter().filter(|&&o| o == voulu).count();
    if nombre(b'{') > OBJETS_MAX || nombre(b',') > VIRGULES_MAX {
        return Err(Echec::TropGros);
    }
    serde_json::from_slice(json).map_err(|_| Echec::Illisible)
}

/// Le maillage de la scène de `fiche`.
fn batir(fiche: &Fiche, mut donnees: Donnees, format: &'static str) -> Result<Maillage, Echec> {
    let mut chantier = Chantier::default();
    // Un nœud n'a qu'un parent : empilé une fois, il ne revient pas, et une boucle s'arrête là.
    let mut vus = vec![false; fiche.nodes.len()];
    let mut nouveau = |noeud: u32| {
        let vu = vus.get_mut(noeud as usize);
        vu.is_some_and(|vu| !std::mem::replace(vu, true))
    };
    let mut a_placer = Vec::new();
    let mut empiler = |a_placer: &mut Vec<(usize, Matrice)>, noeuds: &[u32], place| {
        let nouveaux = noeuds.iter().filter(|&&noeud| nouveau(noeud));
        a_placer.extend(nouveaux.map(|&noeud| (noeud as usize, place)));
    };
    empiler(&mut a_placer, &racines(fiche), Matrice::IDENTITE);
    while let Some((rang, parent)) = a_placer.pop() {
        debug_assert!(a_placer.len() < fiche.nodes.len());
        let noeud = &fiche.nodes[rang];
        let place = parent.apres(&noeud.place());
        if let Some(maille) = noeud.mesh {
            let maille = fiche.meshes.get(maille).ok_or(Echec::Illisible)?;
            // Ses primitives, une par matériau, partagent souvent leurs sommets.
            let mut sommets = HashMap::new();
            for primitive in &maille.primitives {
                ajouter(
                    fiche,
                    primitive,
                    &place,
                    &mut donnees,
                    &mut chantier,
                    &mut sommets,
                )?;
            }
        }
        empiler(&mut a_placer, &noeud.children, place);
    }
    drop(donnees);
    chantier.finir(format, Haut::Y, None)
}

/// Les nœuds en haut de la scène montrée ; sans scène, ceux dont personne n'est le parent.
fn racines<'a>(fiche: &'a Fiche<'_>) -> Cow<'a, [u32]> {
    if let Some(scene) = fiche.scenes.get(fiche.scene) {
        return Cow::Borrowed(&scene.nodes);
    }
    let mut enfant = vec![false; fiche.nodes.len()];
    for &e in fiche.nodes.iter().flat_map(|n| &n.children) {
        if let Some(case) = enfant.get_mut(e as usize) {
            *case = true;
        }
    }
    let racines = (0..).zip(&enfant).filter(|(_, enfant)| !**enfant);
    racines.map(|(noeud, _)| noeud).collect()
}

/// Ajoute les triangles de `primitive`, placés par `place`. `sommets` : où sont ceux de chaque accesseur
/// déjà ajouté à cette place, le premier et leur nombre.
fn ajouter(
    fiche: &Fiche,
    primitive: &Primitive,
    place: &Matrice,
    donnees: &mut Donnees,
    chantier: &mut Chantier,
    sommets: &mut HashMap<usize, (u32, u32)>,
) -> Result<(), Echec> {
    // Des points ou des lignes n'ont pas de surface.
    let Some(mut suite) = Suite::du_mode(primitive.mode) else {
        return Ok(());
    };
    if primitive.extensions.draco.is_some() {
        return Err(Echec::Compresse);
    }
    let Some(positions) = primitive.attributes.position else {
        return Ok(());
    };
    let accesseur = |rang: usize| fiche.accessors.get(rang).ok_or(Echec::Illisible);
    let points: &Accesseur = accesseur(positions)?;
    let indices = primitive.indices.map(accesseur).transpose()?;
    // Sans tranche, tous nuls sauf ceux que dirait « sparse » : elle seule ne se montre pas.
    if [Some(points), indices]
        .iter()
        .flatten()
        .any(|a| a.buffer_view.is_none())
    {
        return Ok(());
    }
    let (base, nombre) = match sommets.entry(positions) {
        Entry::Occupied(deja) => *deja.get(),
        Entry::Vacant(case) => {
            let base = chantier.sommets();
            donnees.points(fiche, points, |point| chantier.sommet(place.placer(point)))?;
            *case.insert((base, chantier.sommets() - base))
        }
    };
    let mut suivre = |indice: u32| {
        // Au-delà de cette primitive, ce serait un sommet d'une autre.
        let sommet = if indice < nombre {
            base + indice
        } else {
            NULLE_PART
        };
        match suite.avancer(sommet) {
            Some(triangle) => chantier.triangle(triangle),
            None => Ok(()),
        }
    };
    match indices {
        Some(indices) => donnees.indices(fiche, indices, suivre),
        None => (0..nombre).try_for_each(&mut suivre),
    }
}

/// Les triangles d'une suite de sommets.
struct Suite {
    genre: Genre,
    precedents: [u32; 2],
    recus: usize,
}

enum Genre {
    /// Trois sommets chacun.
    Triangles,
    /// Chaque sommet avec les deux d'avant.
    Bande,
    /// Chaque sommet avec celui d'avant et le premier.
    Eventail,
}

impl Suite {
    fn du_mode(mode: u32) -> Option<Self> {
        let genre = match mode {
            4 => Genre::Triangles,
            5 => Genre::Bande,
            6 => Genre::Eventail,
            _ => return None,
        };
        Some(Self {
            genre,
            precedents: [NULLE_PART; 2],
            recus: 0,
        })
    }

    fn avancer(&mut self, sommet: u32) -> Option<[u32; 3]> {
        let [a, b] = self.precedents;
        self.recus += 1;
        let entier = self.recus >= 3;
        match self.genre {
            Genre::Triangles if entier => self.recus = 0,
            // Le premier reste.
            Genre::Eventail if entier => self.precedents[1] = sommet,
            _ => self.precedents = [b, sommet],
        }
        entier.then_some([a, b, sommet])
    }
}
