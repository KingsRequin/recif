//! Le JSON d'un glTF 2, pour ce qu'il en faut : les nœuds, leurs maillages, et où sont leurs nombres.

use std::borrow::Cow;

use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::modele3d::matrice::Matrice;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fiche<'a> {
    #[serde(default)]
    pub scene: usize,
    #[serde(default)]
    pub scenes: Vec<Scene>,
    #[serde(default)]
    pub nodes: Vec<Noeud>,
    #[serde(default)]
    pub meshes: Vec<Maille>,
    #[serde(default)]
    pub accessors: Vec<Accesseur>,
    #[serde(default)]
    pub buffer_views: Vec<Tranche>,
    #[serde(default, borrow)]
    pub buffers: Vec<Tampon<'a>>,
}

#[derive(Deserialize)]
pub struct Scene {
    #[serde(default)]
    pub nodes: Vec<u32>,
}

#[derive(Deserialize)]
pub struct Noeud {
    pub mesh: Option<usize>,
    #[serde(default)]
    pub children: Vec<u32>,
    matrix: Option<[f64; 16]>,
    translation: Option<[f64; 3]>,
    rotation: Option<[f64; 4]>,
    scale: Option<[f64; 3]>,
}

impl Noeud {
    /// Sa place dans son parent.
    pub fn place(&self) -> Matrice {
        match &self.matrix {
            Some(colonnes) => Matrice::en_colonnes(colonnes),
            None => Matrice::composee(
                self.translation.unwrap_or_default(),
                self.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                self.scale.unwrap_or([1.0; 3]),
            ),
        }
    }
}

#[derive(Deserialize)]
pub struct Maille {
    pub primitives: Vec<Primitive>,
}

#[derive(Deserialize)]
pub struct Primitive {
    pub attributes: Attributs,
    pub indices: Option<usize>,
    #[serde(default = "triangles")]
    pub mode: u32,
    #[serde(default)]
    pub extensions: Extensions,
}

fn triangles() -> u32 {
    4
}

#[derive(Deserialize)]
pub struct Attributs {
    #[serde(rename = "POSITION")]
    pub position: Option<usize>,
}

/// Les compressions que Récif ne sait pas défaire.
#[derive(Default, Deserialize)]
pub struct Extensions {
    #[serde(rename = "KHR_draco_mesh_compression")]
    pub draco: Option<IgnoredAny>,
    #[serde(rename = "EXT_meshopt_compression", alias = "KHR_meshopt_compression")]
    pub meshopt: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Accesseur {
    /// Absente, ses nombres sont tous nuls.
    pub buffer_view: Option<usize>,
    #[serde(default)]
    pub byte_offset: u64,
    pub component_type: u32,
    #[serde(default)]
    pub normalized: bool,
    pub count: u64,
    #[serde(rename = "type")]
    pub forme: Forme,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Forme {
    #[serde(rename = "SCALAR")]
    Nombre,
    #[serde(rename = "VEC3")]
    Point,
    #[serde(other)]
    Autre,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tranche {
    pub buffer: usize,
    #[serde(default)]
    pub byte_offset: u64,
    pub byte_length: u64,
    pub byte_stride: Option<u64>,
    #[serde(default)]
    pub extensions: Extensions,
}

#[derive(Deserialize)]
pub struct Tampon<'a> {
    #[serde(borrow)]
    pub uri: Option<Texte<'a>>,
}

/// Un texte pris tel quel dans le JSON, recopié seulement s'il porte des « \ ».
#[derive(Deserialize)]
pub struct Texte<'a>(#[serde(borrow)] pub Cow<'a, str>);
