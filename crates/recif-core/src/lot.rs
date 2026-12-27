//! Renommer en lot : prévoir les noms, et ranger les renommages en étages (R1713). Logique pure.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use crate::chemin::CleDeChemin;
use crate::noms::{ErreurNom, verifier_nom};

/// Un élément à renommer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AVoir {
    pub nom: OsString,
    pub est_dossier: bool,
}

/// Comment les noms changent : la base d'abord, puis le remplacement, puis la casse. L'extension reste telle
/// quelle ; un dossier n'en a pas, ni un nom dont le seul point est en tête.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Regle {
    pub base: Base,
    pub remplacer: Option<Remplacement>,
    pub casse: Casse,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Base {
    /// Le nom d'aujourd'hui.
    #[default]
    Garder,
    /// `texte`, où chaque `#` est le numéro de l'élément : `depart` pour le premier, complété par des zéros
    /// jusqu'à `chiffres` chiffres.
    Modele {
        texte: String,
        depart: u64,
        chiffres: u8,
    },
}

/// Chaque `cherche`, sans tenir compte de la casse, devient `par`. Chercher un texte vide ne change rien.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remplacement {
    pub cherche: String,
    pub par: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Casse {
    #[default]
    Garder,
    Minuscules,
    Majuscules,
    /// La première lettre en majuscule, le reste en minuscules.
    Phrase,
}

/// Le nom qu'un élément prendrait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prevu {
    pub avant: OsString,
    pub apres: OsString,
    pub etat: Etat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Etat {
    /// Le nom ne change pas : l'élément n'est pas à renommer.
    Pareil,
    Bon,
    /// Windows ne veut pas de ce nom.
    Refuse(ErreurNom),
    /// Un élément hors du lot porte ce nom.
    DejaPris,
    /// Un autre élément du lot aurait ce nom, ou le garde.
    Double,
}

/// Un renommage : `(avant, après)`, en chemins complets.
pub type Paire = (PathBuf, PathBuf);

/// Ce que `regle` fait de chaque élément, dans l'ordre, qui est celui des numéros. `pris` : les noms du dossier ;
/// ceux du lot peuvent y être, ils se libèrent.
pub fn prevoir(elements: &[AVoir], regle: &Regle, pris: &[OsString]) -> Vec<Prevu> {
    let nouveaux = (elements.iter().enumerate()).map(|(rang, e)| regle.appliquer(e, rang));
    let nouveaux: Vec<(OsString, bool)> = nouveaux.collect();
    let cles = |nom: &OsString| CleDeChemin::de(nom);
    let voulus: Vec<CleDeChemin> = nouveaux.iter().map(|(nom, _)| cles(nom)).collect();
    let mut combien: HashMap<&CleDeChemin, usize> = HashMap::with_capacity(voulus.len());
    for voulu in &voulus {
        *combien.entry(voulu).or_default() += 1;
    }
    // Le plus souvent, chaque nom du dossier est du lot à la lettre près : sa clé, plus longue à faire, ne sert pas.
    let du_lot: HashSet<&OsString> = elements.iter().map(|e| &e.nom).collect();
    let dehors = pris.iter().filter(|nom| !du_lot.contains(nom));
    // Seuls comptent ceux que quelqu'un veut : presque jamais aucun.
    let tenus = dehors.map(cles).filter(|cle| combien.contains_key(cle));
    let mut tenus: HashSet<CleDeChemin> = tenus.collect();
    if !tenus.is_empty() {
        for element in elements {
            tenus.remove(&cles(&element.nom));
        }
    }

    let etat = |avant: &OsString, apres: &OsString, vide: bool, voulu: &CleDeChemin| {
        if avant == apres {
            return Etat::Pareil;
        }
        let refus = match vide {
            true => Err(ErreurNom::Vide),
            false => verifier_nom(&apres.to_string_lossy()),
        };
        match refus {
            Err(raison) => Etat::Refuse(raison),
            Ok(()) if combien[voulu] > 1 => Etat::Double,
            Ok(()) if tenus.contains(voulu) => Etat::DejaPris,
            Ok(()) => Etat::Bon,
        }
    };
    let etats = (elements.iter().zip(&nouveaux).zip(&voulus))
        .map(|((element, (apres, vide)), voulu)| etat(&element.nom, apres, *vide, voulu));
    let etats: Vec<Etat> = etats.collect();
    (elements.iter().zip(nouveaux).zip(etats))
        .map(|((element, (apres, _)), etat)| Prevu {
            avant: element.nom.clone(),
            apres,
            etat,
        })
        .collect()
}

impl Regle {
    /// Le nom que prend `element`, le `rang`-ième du lot, et vrai s'il n'en reste que l'extension. Un nom changé perd
    /// les espaces de ses bords, comme celui qu'on tape dans la liste.
    fn appliquer(&self, element: &AVoir, rang: usize) -> (OsString, bool) {
        let unites: Vec<u16> = element.nom.encode_wide().collect();
        let point = unites.iter().rposition(|&u| u == u16::from(b'.'));
        let point = point.filter(|&point| point > 0 && !element.est_dossier);
        let (ancien, extension) = unites.split_at(point.unwrap_or(unites.len()));
        let mut nom = match &self.base {
            Base::Garder => ancien.to_vec(),
            Base::Modele {
                texte,
                depart,
                chiffres,
            } => {
                let numero = depart.saturating_add(rang as u64);
                let numero = format!("{numero:0>largeur$}", largeur = usize::from(*chiffres));
                texte.replace('#', &numero).encode_utf16().collect()
            }
        };
        if let Some(remplacement) = &self.remplacer {
            nom = remplacement.appliquer(&nom);
        }
        nom = self.casse.appliquer(nom);
        if nom != ancien {
            nom = sans_espaces_au_bord(&nom).to_vec();
        }
        let vide = nom.is_empty();
        nom.extend_from_slice(extension);
        (OsString::from_wide(&nom), vide)
    }
}

impl Remplacement {
    /// Une lettre et ses accents, un émoji composé vont ensemble : on les trouve, ou on les laisse, en entier.
    fn appliquer(&self, nom: &[u16]) -> Vec<u16> {
        let cherche: Vec<&str> = self.cherche.graphemes(true).collect();
        if cherche.is_empty() {
            return nom.to_vec();
        }
        // Une moitié de caractère isolée devient un signe d'une unité aussi : le texte et le nom vont du même pas.
        let texte = String::from_utf16_lossy(nom);
        let mut reste_du_nom = nom;
        let mut signes = Vec::with_capacity(texte.len());
        for signe in texte.graphemes(true) {
            let (unites, suite) = reste_du_nom.split_at(signe.encode_utf16().count());
            signes.push((signe, unites));
            reste_du_nom = suite;
        }
        // Celui qui tient une moitié isolée ne ressemble à rien de ce qu'on cherche.
        let pareil = |(&(signe, unites), voulu): (&(&str, &[u16]), &&str)| {
            meme_signe(signe, voulu) && signe.encode_utf16().eq(unites.iter().copied())
        };
        let mut change = Vec::with_capacity(nom.len());
        let mut reste = signes.as_slice();
        while let Some(((_, unites), suite)) = reste.split_first() {
            let debut = reste.get(..cherche.len());
            if debut.is_some_and(|debut| debut.iter().zip(&cherche).all(pareil)) {
                change.extend(self.par.encode_utf16());
                reste = &reste[cherche.len()..];
            } else {
                change.extend_from_slice(unites);
                reste = suite;
            }
        }
        change
    }
}

/// Les mêmes, à la casse près et de quelque façon que l'accent s'écrive : « É » et « é », mais pas « é » et « e ».
fn meme_signe(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    let replie = |signe: &str| signe.nfc().flat_map(char::to_lowercase).collect::<String>();
    replie(a) == replie(b)
}

fn sans_espaces_au_bord(nom: &[u16]) -> &[u16] {
    let garde = |&u: &u16| u != u16::from(b' ');
    let debut = nom.iter().position(garde).unwrap_or(nom.len());
    let fin = nom.iter().rposition(garde).map_or(debut, |fin| fin + 1);
    &nom[debut..fin]
}

impl Casse {
    /// Une moitié de caractère isolée reste telle quelle.
    fn appliquer(self, nom: Vec<u16>) -> Vec<u16> {
        if self == Self::Garder {
            return nom;
        }
        let mut change = Vec::with_capacity(nom.len());
        let mut en_tete = true;
        for c in char::decode_utf16(nom) {
            let c = match c {
                Ok(c) => c,
                Err(moitie) => {
                    change.push(moitie.unpaired_surrogate());
                    continue;
                }
            };
            let en_haut = self == Self::Majuscules || (self == Self::Phrase && en_tete);
            en_tete = en_tete && !c.is_alphabetic();
            let ecrire = |c: char| change.extend_from_slice(c.encode_utf16(&mut [0; 2]));
            match en_haut {
                true => c.to_uppercase().for_each(ecrire),
                false => c.to_lowercase().for_each(ecrire),
            }
        }
        change
    }
}

/// Les renommages en deux étages, le second après le premier. Un nom voulu que tient un autre du lot se prend au
/// second ; d'ici là, l'élément porte le nom que `provisoire` donne pour lui et son rang. L'ordre dans un étage ne
/// compte pas. Chaque élément change de nom, et chaque nom n'est qu'une fois d'un côté.
pub fn etages(
    paires: &[Paire],
    mut provisoire: impl FnMut(&Path, usize) -> PathBuf,
) -> [Vec<Paire>; 2] {
    let tenus: HashSet<CleDeChemin> = paires.iter().map(|(avant, _)| cle(avant)).collect();
    let mut premier = Vec::with_capacity(paires.len());
    let mut second = Vec::new();
    for (rang, (avant, apres)) in paires.iter().enumerate() {
        let voulu = cle(apres);
        if voulu != cle(avant) && tenus.contains(&voulu) {
            let entre = provisoire(avant, rang);
            premier.push((avant.clone(), entre.clone()));
            second.push((entre, apres.clone()));
        } else {
            premier.push((avant.clone(), apres.clone()));
        }
    }
    [premier, second]
}

fn cle(chemin: &Path) -> CleDeChemin {
    CleDeChemin::des_composants(chemin)
}

/// Où va un élément resté entre ses deux noms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Au nom voulu.
    Voulu,
    /// Il reprend l'ancien.
    Ancien,
    /// Les deux sont pris : il reste où il est.
    Ici,
}

/// Où vont ces éléments, chacun entre ses deux noms, sans que deux aient le même : au nom voulu si on peut `finir`,
/// sinon à l'ancien. Un nom voulu qui est `pris` rend à l'élément l'ancien, et par lui à celui du lot qui comptait
/// dessus ; un ancien déjà pris mène au nom voulu.
pub fn places(en_route: &[Paire], finir: bool, pris: impl Fn(&Path) -> bool) -> Vec<Place> {
    let rangs = |noms: &mut dyn Iterator<Item = &PathBuf>| -> HashMap<CleDeChemin, usize> {
        noms.enumerate().map(|(i, nom)| (cle(nom), i)).collect()
    };
    let anciens = rangs(&mut en_route.iter().map(|(ancien, _)| ancien));
    let voulus = rangs(&mut en_route.iter().map(|(_, voulu)| voulu));
    let mut places: Vec<Option<Place>> = vec![None; en_route.len()];

    let mut bloques: Vec<usize> = (0..en_route.len())
        .filter(|&i| pris(&en_route[i].1))
        .collect();
    while let Some(i) = bloques.pop() {
        if places[i].is_some() {
            continue;
        }
        let ancien = &en_route[i].0;
        places[i] = Some(match pris(ancien) {
            true => Place::Ici,
            false => {
                // Celui qui voulait ce nom ne l'aura pas.
                bloques.extend(voulus.get(&cle(ancien)));
                Place::Ancien
            }
        });
    }
    if finir {
        return places
            .into_iter()
            .map(|p| p.unwrap_or(Place::Voulu))
            .collect();
    }
    let mut sans_retour: Vec<usize> = (0..en_route.len())
        .filter(|&i| places[i].is_none() && pris(&en_route[i].0))
        .collect();
    while let Some(i) = sans_retour.pop() {
        if places[i].is_none() {
            places[i] = Some(Place::Voulu);
            // Celui dont c'était l'ancien nom ne le reprendra pas.
            sans_retour.extend(anciens.get(&cle(&en_route[i].1)));
        }
    }
    places
        .into_iter()
        .map(|p| p.unwrap_or(Place::Ancien))
        .collect()
}

/// Le nom d'un élément entre les deux étages : court, car le chemin entier doit tenir dans la limite de Windows.
pub fn nom_provisoire(processus: u32, rang: usize) -> String {
    format!("~r{}-{}", en_base_36(processus as usize), en_base_36(rang))
}

fn en_base_36(mut nombre: usize) -> String {
    const CHIFFRES: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut chiffres = Vec::new();
    loop {
        chiffres.push(char::from(CHIFFRES[nombre % 36]));
        nombre /= 36;
        if nombre == 0 {
            return chiffres.into_iter().rev().collect();
        }
    }
}

/// Ceux du plus grand nombre de 64 bits, en base 36.
const CHIFFRES_MAX: usize = 13;

/// Vrai si `nom` a la forme d'un [`nom_provisoire`].
pub fn est_provisoire(nom: &OsStr) -> bool {
    let nombre = |texte: &str| {
        (1..=CHIFFRES_MAX).contains(&texte.len())
            && (texte.bytes()).all(|o| o.is_ascii_digit() || o.is_ascii_lowercase())
    };
    let nombres = nom.to_str().and_then(|nom| nom.strip_prefix("~r"));
    let nombres = nombres.and_then(|nombres| nombres.split_once('-'));
    nombres.is_some_and(|(processus, rang)| nombre(processus) && nombre(rang))
}

#[cfg(test)]
mod regles;
#[cfg(test)]
mod tests;
