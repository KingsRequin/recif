//! Ce qui est écrit là où un changement vise : une autre empreinte dit que la main y a touché.

use std::borrow::Cow;
use std::str;

use toml_edit::{Item, Table, Value};

use crate::reglages::Changement;

use super::{TAILLE_MAX, document, elements, favori, sans_marque};

/// D'un fichier mal écrit, autant de lignes fausses s'écartent au plus pour lire les autres.
const FAUTES_MAX: usize = 16;

impl Changement {
    /// Ce qui est écrit, dans ces octets, là où il vise. D'un fichier mal écrit, ce qui s'en lit sans ses lignes fausses :
    /// vide, comme une clé absente, pour ce qui ne s'y lit pas (R3060).
    pub fn empreinte(&self, octets: Option<&[u8]>) -> String {
        let octets = octets.unwrap_or_default();
        self.empreinte_lisible(&lisibles(octets))
    }

    fn empreinte_lisible(&self, octets: &[u8]) -> String {
        let lu = document(octets).ok();
        let Some((texte, item)) =
            (lu.as_ref()).and_then(|(texte, d)| Some((*texte, d.get(self.cle())?)))
        else {
            return match self {
                Self::Hote(..) => false.to_string(),
                _ => String::new(),
            };
        };
        let entiere = || tel_quel(texte, item);
        match self {
            Self::Favoris(geste) => match (geste.vise(), elements(item)) {
                (_, None) => entiere(),
                // Il ne vise aucun favori en particulier.
                (None, _) => String::new(),
                (Some(vise), Some(tous)) => {
                    let lus = tous.iter().enumerate();
                    let (rangs, lus): (Vec<_>, Vec<_>) = lus
                        .filter_map(|(rang, e)| Some((rang, e.and_then(favori)?)))
                        .unzip();
                    let rang = vise.rang(&lus).map(|rang| rangs[rang]);
                    let ecrit = rang.and_then(|rang| match item {
                        Item::ArrayOfTables(tables) => {
                            tables.get(rang).map(|t| table_telle_quelle(texte, t))
                        }
                        _ => item
                            .as_array()?
                            .get(rang)
                            .map(|v| valeur_telle_quelle(texte, v)),
                    });
                    ecrit.unwrap_or_default()
                }
            },
            Self::Hote(hote, _) => match item.as_array() {
                Some(hotes) => {
                    let y_est = hotes.iter().any(|h| h.as_str() == Some(hote));
                    y_est.to_string()
                }
                None => entiere(),
            },
            _ => match (self.entree(), item.as_table_like()) {
                (Some(entree), Some(table)) => {
                    let disque = matches!(self, Self::Role(..) | Self::CouleurDuDisque(..));
                    let est_elle =
                        |c: &str| c == entree || (disque && c.eq_ignore_ascii_case(&entree));
                    let siennes = table.iter().filter(|(c, _)| est_elle(c));
                    siennes.map(|(_, item)| tel_quel(texte, item)).collect()
                }
                _ => entiere(),
            },
        }
    }
}

/// Ce qui se lit de ces octets : à prendre une fois pour toutes les empreintes d'un même fichier mal écrit.
pub fn lisibles(octets: &[u8]) -> Cow<'_, [u8]> {
    match document(octets) {
        Ok(_) => octets.into(),
        Err(_) => sans_les_fautes(octets).into(),
    }
}

/// Ces octets, chaque ligne fausse vidée ; rien s'il y en a trop.
fn sans_les_fautes(octets: &[u8]) -> Vec<u8> {
    let (_, corps) = sans_marque(octets);
    if corps.len() > TAILLE_MAX {
        return Vec::new();
    }
    let mut lignes: Vec<&[u8]> = corps.split(|&o| o == b'\n').collect();
    for _ in 0..FAUTES_MAX {
        let restent = lignes.join(&b'\n');
        let Err(ligne) = document(&restent) else {
            return restent;
        };
        // Une faute en fin de fichier peut se dire sur une ligne déjà vide : celle d'avant n'est pas finie.
        let fausse = lignes[..ligne.min(lignes.len())]
            .iter()
            .rposition(|ligne| !ligne.trim_ascii().is_empty());
        let Some(fausse) = fausse else {
            break;
        };
        lignes[fausse] = b"";
    }
    Vec::new()
}

/// Ce qui est écrit de `item` dans `texte`, à ses blancs et commentaires autour près.
fn tel_quel(texte: &str, item: &Item) -> String {
    match item {
        Item::None => String::new(),
        Item::Value(valeur) => valeur_telle_quelle(texte, valeur),
        Item::Table(table) => table_telle_quelle(texte, table),
        Item::ArrayOfTables(tables) => {
            let toutes = tables.iter().map(|t| table_telle_quelle(texte, t));
            toutes.collect::<Vec<_>>().join("[]")
        }
    }
}

fn valeur_telle_quelle(texte: &str, valeur: &Value) -> String {
    let ecrite = valeur.span().and_then(|tranche| texte.get(tranche));
    ecrite.unwrap_or_default().to_owned()
}

fn table_telle_quelle(texte: &str, table: &Table) -> String {
    let entrees = table
        .iter()
        .map(|(cle, item)| format!("{cle} = {}\n", tel_quel(texte, item)));
    entrees.collect()
}
