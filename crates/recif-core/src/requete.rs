//! Du texte tapé aux requêtes d'Everything (R1002 à R1006, R1020 à R1025). Rien ici ne lui parle.

use std::path::{Component, Path, Prefix};
use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;

use crate::chemin::sans_prefixe_etendu;
use crate::entree::Entree;
use crate::famille::{Famille, extensions, famille_de};
use crate::texte::{Mot, Motif, replie};

/// Où porte une recherche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Portee {
    /// Le dossier montré et ses sous-dossiers.
    #[default]
    Ici,
    /// Tous les disques.
    Partout,
}

/// Les familles qu'on peut filtrer, dans l'ordre où elles se montrent.
pub const FAMILLES: [Famille; 5] = [
    Famille::Image,
    Famille::Video,
    Famille::Son,
    Famille::Document,
    Famille::Dossier,
];

/// Les filtres allumés, une case par famille de [`FAMILLES`] : un élément se montre s'il est de l'une
/// d'elles. Aucun d'allumé, rien n'est caché.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Filtres([bool; FAMILLES.len()]);

impl Filtres {
    /// Allume ou éteint le filtre de `famille` ; sans effet pour une famille hors de [`FAMILLES`].
    pub fn basculer(&mut self, famille: Famille) {
        if let Some(rang) = FAMILLES.iter().position(|&f| f == famille) {
            self.0[rang] = !self.0[rang];
        }
    }

    pub fn contient(&self, famille: Famille) -> bool {
        self.allumes().any(|f| f == famille)
    }

    pub fn est_vide(&self) -> bool {
        self.allumes().next().is_none()
    }

    pub fn montre(&self, entree: &Entree) -> bool {
        self.est_vide() || self.contient(famille_de(&entree.nom_affiche(), entree.est_dossier))
    }

    fn allumes(&self) -> impl Iterator<Item = Famille> {
        let allumes = FAMILLES.into_iter().zip(self.0);
        allumes.filter_map(|(famille, allume)| allume.then_some(famille))
    }
}

/// Une recherche, telle qu'elle est demandée.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Recherche {
    pub texte: String,
    pub portee: Portee,
    pub filtres: Filtres,
}

/// Une partie des résultats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Etage {
    /// La requête pour Everything ; vide pour [`Endroit::Dossier`].
    pub requete: String,
    pub endroit: Endroit,
}

/// D'où viennent les résultats d'un étage, dans l'ordre où ils se montrent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Endroit {
    /// Le dossier montré lui-même, que Récif a déjà lu : jamais de requête.
    #[default]
    Dossier,
    /// Ses sous-dossiers.
    SousDossiers,
    /// Partout, sauf [`Endroit::Technique`].
    Courant,
    /// Windows, les programmes et les dossiers techniques (R1005).
    Technique,
}

/// Les étages d'une recherche, dans l'ordre où ils se montrent. `dossier` est le chemin **réel** du
/// dossier montré : Everything ne suit ni jonction ni nom court. Sans texte ni filtre, il n'y a rien à
/// demander ; un dossier dont le chemin ne s'écrit pas dans une requête n'a que lui-même.
pub fn etages(recherche: &Recherche, dossier: &Path, voir_caches: bool) -> Vec<Etage> {
    let ici = recherche.portee == Portee::Ici;
    let mut etages = Vec::new();
    if ici {
        etages.push(Etage {
            requete: String::new(),
            endroit: Endroit::Dossier,
        });
    }
    let motif = Motif::new(&recherche.texte);
    let base = if ici { base(dossier) } else { None };
    if motif.est_vide() && recherche.filtres.est_vide() || ici && base.is_none() {
        return etages;
    }
    let base = base.as_deref();

    // Everything s'arrête au premier terme faux : les plus sélectifs d'abord, les dossiers techniques,
    // les plus longs à comparer, en dernier (R1022).
    let mut termes: Vec<String> = motif.mots().iter().map(|mot| terme(mot, base)).collect();
    termes.extend(terme_des_filtres(&recherche.filtres));
    termes.push(match base {
        // Un « \ » de plus que ses enfants directs (R1021) ; ses accents comptent.
        Some(base) => format!(r#"diacritics:"{base}*\*""#),
        // Une racine de disque s'y nomme « C: », qui n'est pas un chemin.
        None => r#"!wfn:"?:""#.into(),
    });
    termes.push(
        if voir_caches {
            "!attrib:hs"
        } else {
            "!attrib:h"
        }
        .into(),
    );
    termes.extend(JAMAIS.map(|nom| format!(r#"!"\{nom}\""#)));
    let commun = termes.join(" ");

    let technique = LazyLock::force(&TECHNIQUE);
    let mut ajouter = |requete, endroit| etages.push(Etage { requete, endroit });
    if ici && est_technique(dossier) {
        ajouter(commun, Endroit::SousDossiers);
        return etages;
    }
    let premier = if ici {
        Endroit::SousDossiers
    } else {
        Endroit::Courant
    };
    ajouter(format!("{commun} !{technique}"), premier);
    ajouter(format!("{commun} {technique}"), Endroit::Technique);
    etages
}

/// Le contenu de ces dossiers n'est jamais rendu : l'attribut caché n'y est que sur le dossier.
const JAMAIS: [&str; 2] = ["$recycle.bin", "system volume information"];

/// Vrai pour un dossier de ce nom dont le contenu n'est jamais rendu.
pub fn est_a_jamais_exclu(nom: &str) -> bool {
    JAMAIS.contains(&replie(nom).as_str())
}

/// Les dossiers techniques à la racine d'un disque, repliés.
const TECHNIQUES_A_LA_RACINE: [&str; 4] = [
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
];
/// Ceux qui le sont où qu'ils soient.
const TECHNIQUES_PARTOUT: [&str; 4] = ["appdata", "node_modules", "target", ".git"];

/// Vrai pour un dossier technique ou ce qu'il contient (R1005) : la règle dont [`TECHNIQUE`] est la
/// forme écrite pour Everything.
pub fn est_technique(chemin: &Path) -> bool {
    let est = |composant: Component, noms: &[&str]| match composant {
        Component::Normal(nom) => noms.contains(&replie(&nom.to_string_lossy()).as_str()),
        _ => false,
    };
    let mut composants = chemin.components();
    if let Some(Component::Prefix(prefixe)) = composants.clone().next()
        && matches!(prefixe.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        && let Some(premier) = composants.clone().nth(2)
        && est(premier, &TECHNIQUES_A_LA_RACINE)
    {
        return true;
    }
    composants.any(|composant| est(composant, &TECHNIQUES_PARTOUT))
}

/// Ce que ces dossiers contiennent, puis eux-mêmes : la plupart des éléments se décident au début.
static TECHNIQUE: LazyLock<String> = LazyLock::new(|| {
    let racine = TECHNIQUES_A_LA_RACINE.iter();
    let partout = TECHNIQUES_PARTOUT.iter();
    let contenu = racine.clone().map(|nom| format!(r#""?:\{nom}\*""#));
    let contenu = contenu.chain(partout.clone().map(|nom| format!(r#""\{nom}\""#)));
    let eux_memes = racine.map(|nom| format!(r#""?:\{nom}""#));
    let eux_memes = eux_memes.chain(partout.map(|nom| format!(r#"wfn:"{nom}""#)));
    un_des(contenu.chain(eux_memes))
});

/// Le chemin d'un dossier, « \ » à la fin, tel qu'il s'écrit dans une requête ; `None` s'il n'est pas
/// entier, pas de l'Unicode valide, ou s'il contient un joker (`\\?\Volume{…}`).
fn base(dossier: &Path) -> Option<String> {
    let simple = sans_prefixe_etendu(dossier);
    let dossier = simple.as_deref().unwrap_or(dossier);
    let mut base = dossier.to_str()?.to_owned();
    if !dossier.is_absolute() || base.contains(['*', '?', '"']) {
        return None;
    }
    if !base.ends_with('\\') {
        base.push('\\');
    }
    Some(base)
}

/// La requête qui rend les dossiers contenus directement dans `dossier`, son chemin réel ; `None` s'il ne
/// s'écrit pas dans une requête, ou s'il est dans la corbeille. Pas `parent:`, qui retiendrait la recherche
/// (R1086).
pub fn requete_des_tailles(dossier: &Path) -> Option<String> {
    let jamais = |c: Component| est_a_jamais_exclu(&c.as_os_str().to_string_lossy());
    let base = base(dossier).filter(|_| !dossier.components().any(jamais))?;
    Some(format!(
        r#"folder: diacritics:"{base}*" !diacritics:"{base}*\*""#
    ))
}

fn terme_des_filtres(filtres: &Filtres) -> Option<String> {
    let extensions: Vec<_> = filtres.allumes().flat_map(extensions).collect();
    let fichiers = (!extensions.is_empty()).then(|| format!("ext:{}", extensions.join(";")));
    let dossiers = filtres
        .contient(Famille::Dossier)
        .then(|| "folder:".to_owned());
    (!filtres.est_vide()).then(|| un_des(fichiers.into_iter().chain(dossiers)))
}

/// Un mot tapé, entre guillemets : seuls `*` et `?` y gardent un sens. Un mot à comparer au chemin l'est
/// à ce qui suit `base`.
fn terme(mot: &Mot, base: Option<&str>) -> String {
    let (formes, joker) = match formes(mot.texte()) {
        Some(formes) => (formes, mot.a_un_joker()),
        None if mot.a_un_joker() => (vec![forme_large(mot.texte())], true),
        None => (vec![forme_large(&format!("*{}*", mot.texte()))], true),
    };
    un_des(formes.into_iter().map(|forme| {
        // Récif compare décomposé ; les noms des disques s'écrivent composés (« ガ », « 가 »).
        let forme: String = forme.nfc().collect();
        let texte = match base.filter(|_| mot.au_chemin()) {
            Some(base) if joker => format!(r#""{base}*{forme}""#),
            Some(base) => format!(r#""{base}*{forme}*""#),
            None if joker && mot.au_chemin() => format!(r#""*{forme}""#),
            None => format!(r#""{forme}""#),
        };
        // Everything replie « œ » en « o » : sans cette lettre exigée, « cœur » trouverait « cour ».
        let ou = if mot.au_chemin() { "path:" } else { "" };
        let exigees = ['œ', 'æ'].into_iter().filter(|&liee| forme.contains(liee));
        let exigees: String = exigees
            .map(|liee| format!(r#" {ou}diacritics:"{liee}""#))
            .collect();
        if exigees.is_empty() {
            texte
        } else {
            format!("<{texte}{exigees}>")
        }
    }))
}

fn un_des(termes: impl Iterator<Item = String>) -> String {
    let termes: Vec<_> = termes.collect();
    match termes.as_slice() {
        [seul] => seul.clone(),
        _ => format!("<{}>", termes.join("|")),
    }
}

/// Les lettres liées, qu'Everything ne déplie pas comme [`replie`].
const LIEES: [(&str, char); 3] = [("oe", 'œ'), ("ae", 'æ'), ("ss", 'ß')];
/// Au-delà, une requête plus large vaut mieux qu'une requête sans fin.
const FORMES_AU_PLUS: usize = 16;

/// Les écritures d'un mot replié, avec et sans lettres liées ; `None` s'il en a trop.
fn formes(mot: &str) -> Option<Vec<String>> {
    fn suivre(debut: String, reste: &str, formes: &mut Vec<String>) {
        if formes.len() > FORMES_AU_PLUS {
            return;
        }
        let paires = LIEES.iter();
        let paires = paires.filter_map(|&(paire, liee)| Some((reste.find(paire)?, liee)));
        let Some((place, liee)) = paires.min() else {
            return formes.push(debut + reste);
        };
        let avant = format!("{debut}{}", &reste[..place]);
        let depliee = format!("{avant}{}", &reste[place..=place]);
        suivre(depliee, &reste[place + 1..], formes);
        suivre(format!("{avant}{liee}"), &reste[place + 2..], formes);
    }
    let mut formes = Vec::new();
    suivre(String::new(), mot, &mut formes);
    (formes.len() <= FORMES_AU_PLUS).then_some(formes)
}

/// `mot`, un `*` à la place de chaque lettre peut-être liée : il trouve toutes ses formes, et d'autres,
/// que [`Motif`] écarte.
fn forme_large(mot: &str) -> String {
    let mut large = String::new();
    let mut reste = mot;
    while let Some(c) = reste.chars().next() {
        let liee = LIEES.iter().any(|(paire, _)| reste.starts_with(paire));
        reste = &reste[if liee { 2 } else { c.len_utf8() }..];
        if liee && c == 's' {
            // « sss » s'écrit « sß » ou « ßs ».
            reste = reste.trim_start_matches('s');
        }
        let c = if liee { '*' } else { c };
        if c != '*' || !large.ends_with('*') {
            large.push(c);
        }
    }
    large
}

#[cfg(test)]
mod tests;
