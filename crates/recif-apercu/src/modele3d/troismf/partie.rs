//! Une partie d'un 3MF : ses objets, et les poses qu'elle dit.

use std::collections::BTreeMap;
use std::io::Read;

use super::nom_de_partie;
use crate::Echec;
use crate::archives::flux::Borne;
use crate::modele3d::lignes::{mots, reel};
use crate::modele3d::maillage::NULLE_PART;
use crate::modele3d::matrice::Matrice;
use crate::modele3d::xml::{Balise, Balises};
use crate::modele3d::{SOMMETS_MAX, TRIANGLES_MAX};

#[derive(Default)]
pub struct Partie {
    pub unite: Option<&'static str>,
    pub objets: BTreeMap<u32, Objet>,
    items: Vec<Pose>,
}

/// Un maillage, ou d'autres objets placés.
#[derive(Default)]
pub struct Objet {
    pub sommets: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub composants: Vec<Pose>,
    /// Un support, ou un objet qui n'est pas à fabriquer.
    accessoire: bool,
}

/// Un objet, posé à sa place.
#[derive(Clone)]
pub struct Pose {
    pub reference: Reference,
    pub place: Matrice,
}

/// L'objet de ce numéro, dans cette partie ou dans une autre.
#[derive(Clone)]
pub struct Reference {
    pub partie: Option<String>,
    pub objet: u32,
}

impl Partie {
    /// Lit la partie, qui a au plus `place` objets et poses ; rend ce qui reste à décompresser.
    pub fn lire<R: Read>(flux: Borne<R>, place: usize) -> Result<(Self, u64), Echec> {
        let mut balises = Balises::de(flux);
        let mut partie = Self::default();
        let lue = partie.remplir(&mut balises, place);
        let reste = balises.flux().reste();
        // La borne atteinte ressemble à une lecture ratée.
        match lue {
            Err(_) if reste == 0 => Err(Echec::TropGros),
            lue => lue.map(|()| (partie, reste)),
        }
    }

    fn remplir<R: Read>(&mut self, balises: &mut Balises<R>, place: usize) -> Result<(), Echec> {
        let mut objet: Option<(u32, Objet)> = None;
        let mut dans_un_maillage = false;
        let (mut sommets, mut triangles, mut elements) = (0, 0, 0);
        while let Some(balise) = balises.suivante()? {
            match (balise.nom(), balise.ferme()) {
                // Rien après elle ne compte ; sans elle, le fichier est tronqué.
                (b"model", true) => return Ok(()),
                (b"model", false) => self.unite = balise.attribut(b"unit").and_then(unite),
                (b"object", false) => {
                    elements += 1;
                    let nouveau = Objet {
                        accessoire: matches!(
                            balise.attribut(b"type"),
                            Some(b"support" | b"solidsupport" | b"other")
                        ),
                        ..Objet::default()
                    };
                    objet = entier(balise.attribut(b"id")).map(|id| (id, nouveau));
                    if balise.est_seule() {
                        self.objets.extend(objet.take());
                    }
                }
                (b"object", true) => self.objets.extend(objet.take()),
                (b"mesh", ferme) => dans_un_maillage = !ferme && !balise.est_seule(),
                (b"vertex", false) if dans_un_maillage => {
                    sommets += 1;
                    if let Some((_, objet)) = &mut objet {
                        objet.sommets.push(sommet(&balise));
                    }
                }
                (b"triangle", false) if dans_un_maillage => {
                    triangles += 1;
                    if let Some((_, objet)) = &mut objet {
                        objet.triangles.push(triangle(&balise));
                    }
                }
                (b"component", false) => {
                    elements += 1;
                    if let Some((_, objet)) = &mut objet {
                        objet.composants.push(pose(&balise)?);
                    }
                }
                (b"item", false) => {
                    elements += 1;
                    self.items.push(pose(&balise)?);
                }
                _ => {}
            }
            if sommets > SOMMETS_MAX || triangles > TRIANGLES_MAX || elements > place {
                return Err(Echec::TropGros);
            }
        }
        Err(Echec::Illisible)
    }

    pub fn elements(&self) -> usize {
        let composants = self.objets.values().map(|o| o.composants.len());
        self.items.len() + self.objets.len() + composants.sum::<usize>()
    }

    /// Ce que le fichier demande de fabriquer ; s'il n'en dit rien, chacune de ses pièces.
    pub fn a_montrer(&self) -> Vec<Pose> {
        if !self.items.is_empty() {
            return self.items.clone();
        }
        let pieces = self.objets.iter();
        pieces
            .filter(|(_, objet)| objet.composants.is_empty() && !objet.accessoire)
            .map(|(&objet, _)| Pose {
                reference: Reference {
                    partie: None,
                    objet,
                },
                place: Matrice::IDENTITE,
            })
            .collect()
    }
}

fn entier(valeur: Option<&[u8]>) -> Option<u32> {
    std::str::from_utf8(valeur?).ok()?.trim().parse().ok()
}

/// Une coordonnée qui manque perd le sommet.
fn sommet(balise: &Balise) -> [f64; 3] {
    let mut point = [f64::NAN; 3];
    for (nom, valeur) in balise.attributs() {
        if let [axe @ b'x'..=b'z'] = nom {
            point[usize::from(axe - b'x')] = reel(valeur).unwrap_or(f64::NAN);
        }
    }
    point
}

fn triangle(balise: &Balise) -> [u32; 3] {
    let mut triangle = [NULLE_PART; 3];
    for (nom, valeur) in balise.attributs() {
        if let [b'v', rang @ b'1'..=b'3'] = nom {
            triangle[usize::from(rang - b'1')] = entier(Some(valeur)).unwrap_or(NULLE_PART);
        }
    }
    triangle
}

/// La pose que dit un `item` ou un `component`.
fn pose(balise: &Balise) -> Result<Pose, Echec> {
    let objet = entier(balise.attribut(b"objectid")).ok_or(Echec::Illisible)?;
    let partie = balise.attribut(b"path").map(|chemin| {
        let chemin = String::from_utf8_lossy(chemin);
        nom_de_partie(&chemin.replace("&amp;", "&"))
    });
    let place = match balise.attribut(b"transform") {
        Some(nombres) => transformation(nombres).ok_or(Echec::Illisible)?,
        None => Matrice::IDENTITE,
    };
    Ok(Pose {
        reference: Reference { partie, objet },
        place,
    })
}

/// Douze nombres : où vont les axes x, y et z, puis l'origine.
fn transformation(nombres: &[u8]) -> Option<Matrice> {
    let mut lus = [0.0; 12];
    let mut mots = mots(nombres);
    for lu in &mut lus {
        *lu = reel(mots.next()?)?;
    }
    if mots.next().is_some() {
        return None;
    }
    Some(Matrice(
        [0, 1, 2].map(|l| [lus[l], lus[3 + l], lus[6 + l], lus[9 + l]]),
    ))
}

fn unite(nom: &[u8]) -> Option<&'static str> {
    Some(match nom {
        b"micron" => "µm",
        b"millimeter" => "mm",
        b"centimeter" => "cm",
        b"inch" => "pouces",
        b"foot" => "pieds",
        b"meter" => "m",
        _ => return None,
    })
}
