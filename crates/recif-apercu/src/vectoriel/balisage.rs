//! Le balisage XML d'un SVG, compté avant son analyse (R361 à R365, R368). roxmltree recopie, à
//! chaque élément qui déclare un espace de noms (`xmlns`, `xmlns:p`, et `z:xmlns`, qu'il prend
//! pour `xmlns`), toutes les liaisons qu'il hérite de son parent : une racine à 65 000 préfixes
//! et 2 000 enfants qui en déclarent un prennent 531 Mo pour un fichier de 1,1 Mo. Les liaisons
//! qu'un élément voit ont des préfixes distincts : B déclarations de P préfixes distincts font au
//! plus B × P copies. draw.io, qui déclare l'espace de noms XHTML à chaque étiquette, n'a que
//! deux préfixes.
//!
//! Ce que l'analyse compare se compte aussi : roxmltree cherche l'espace de noms de chaque
//! élément et de chaque attribut préfixé parmi les liaisons qu'il voit, une à une, et compare
//! chaque attribut d'un élément à ceux qui le précèdent (65 000 attributs : 2 milliards de
//! comparaisons, 3,5 s pour 640 Ko).
//!
//! Ce que roxmltree réserve d'avance se compte enfin : des nœuds d'après les `<` du texte, des
//! attributs d'après ses `=`, et ce qu'il crée de nœuds en plus (des textes) s'y ajoute. Et les
//! chaînes où il range ce qu'il réécrit (R374) : les valeurs qui ont un renvoi, une tabulation,
//! un saut de ligne ou un retour chariot, les textes qui ont un renvoi ou un retour chariot, les
//! sections CDATA qui ont un retour chariot.
//!
//! Les comptes sont des majorants : chaque balise ouvrante, même dans un commentaire, cherche
//! son espace de noms et celui de chacun de ses attributs, et ses déclarations comptent.

use std::collections::HashSet;

use super::NOM_AU_PLUS;
use super::entites::espace;

/// Les attributs d'un élément que roxmltree compare au plus : au-delà, il refuse le SVG avant.
const ATTRIBUTS_AU_PLUS: u64 = u16::MAX as u64;

/// Le balisage d'un SVG.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Balisage {
    /// Les déclarations d'espaces de noms.
    pub declarations: u64,
    /// Les préfixes qu'elles déclarent, distincts (l'espace de noms par défaut en est un).
    pub prefixes: u64,
    /// Les adresses que roxmltree réécrit dans une copie (une adresse qui a un renvoi, une
    /// tabulation, un saut de ligne ou un retour chariot) : il garde ces copies hors des
    /// attributs de l'arbre, où la pesée ne les voit pas (R372).
    pub adresses_reecrites: u64,
    /// Leurs octets, entités développées.
    pub octets_des_adresses: u64,
    /// Les textes et valeurs d'attributs que roxmltree recopie chacun dans une chaîne à lui
    /// (R374) : une valeur qui a un renvoi, une tabulation, un saut de ligne ou un retour
    /// chariot, un texte qui a un renvoi ou un retour chariot, une section CDATA qui a un
    /// retour chariot.
    pub chaines: u64,
    /// Les espaces de noms cherchés : un par balise ouvrante, un par attribut.
    pub recherches: u64,
    /// Les paires d'attributs d'un même élément, comparées pour y trouver un doublon.
    pub paires: u64,
    /// Les `<` du texte, d'après lesquels roxmltree réserve ses nœuds.
    pub chevrons: u64,
    /// Les `=` du texte, d'après lesquels il réserve ses attributs.
    pub egalites: u64,
    /// Les nœuds qu'il crée au plus : la racine du document, un par élément, commentaire,
    /// instruction et section CDATA, et un par texte, ce qui suit la fin (`>`) d'un segment
    /// avant le `<` suivant, sauf dans le prologue (R369).
    pub noeuds: u64,
    /// Les sections CDATA, dont chacune ajoute un morceau au texte qui l'entoure.
    pub sections: u64,
}

/// Ce qui suit un `<` dans le texte d'un SVG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sorte {
    /// Une balise ouvrante : un élément.
    Ouvrante,
    /// Une balise fermante.
    Fermante,
    /// Un commentaire ou une instruction (`<?xml-stylesheet …?>`) : un nœud.
    Commentaire,
    /// Une section CDATA : du texte.
    Section,
    /// La déclaration XML (`<?xml …?>`) ou une déclaration du DTD, ou ce qui leur ressemble
    /// dans un commentaire, une instruction ou une section CDATA (`<!--<!y-->`) : rien dans
    /// l'arbre. Hors du prologue, roxmltree ne lit `<!` ou `<?xml` qu'enfermé là.
    Declaration,
}

/// La sorte du segment `segment`, le texte qui suit un `<`.
fn sorte(segment: &str) -> Sorte {
    if segment.starts_with('/') {
        Sorte::Fermante
    } else if segment.starts_with("!--") {
        Sorte::Commentaire
    } else if segment.starts_with("![CDATA[") {
        Sorte::Section
    } else if segment.starts_with('!') {
        Sorte::Declaration
    } else if let Some(instruction) = segment.strip_prefix('?') {
        let declaration = instruction
            .strip_prefix("xml")
            .is_some_and(|reste| reste.starts_with(|c| espace(c) || c == '?'));
        if declaration {
            Sorte::Declaration
        } else {
            Sorte::Commentaire
        }
    } else {
        Sorte::Ouvrante
    }
}

/// Le balisage du SVG `texte`, dont `longueur_developpee` majore la longueur d'une valeur
/// d'attribut une fois ses renvois développés ; `None` si le préfixe ou le nom local d'un
/// attribut, ou l'adresse développée d'un espace de noms, a plus de [`NOM_AU_PLUS`] octets :
/// roxmltree compare les noms des attributs d'un élément deux à deux, les adresses de ceux de
/// même nom local, et les préfixes de chaque élément et attribut à ceux des liaisons.
pub(super) fn balisage(texte: &str, longueur_developpee: impl Fn(&str) -> u64) -> Option<Balisage> {
    let mut balisage = Balisage {
        egalites: texte.bytes().filter(|&c| c == b'=').count() as u64,
        noeuds: 1,
        ..Balisage::default()
    };
    let mut prefixes = HashSet::new();
    // Le prologue va jusqu'à la première balise ouvrante, qui ne vient jamais après la racine :
    // roxmltree n'y accepte aucun texte. Ailleurs, ce qui suit la fin d'un segment peut en être
    // un, même après une déclaration (dans un commentaire, `<!--<!y-->x`).
    let mut prologue = true;
    for segment in texte.split('<').skip(1) {
        balisage.chevrons += 1;
        let sorte = sorte(segment);
        prologue &= sorte != Sorte::Ouvrante;
        if matches!(sorte, Sorte::Ouvrante | Sorte::Commentaire | Sorte::Section) {
            balisage.noeuds += 1;
        }
        let fin = segment.find('>');
        let suite = fin.map_or("", |fin| &segment[fin + 1..]);
        if !suite.is_empty() && !prologue {
            balisage.noeuds += 1;
            if suite.contains(['&', '\r']) {
                balisage.chaines += 1;
            }
        }
        if sorte == Sorte::Section {
            balisage.sections += 1;
            if fin.is_some_and(|fin| segment[..fin].contains('\r')) {
                balisage.chaines += 1;
            }
        }
        if sorte != Sorte::Ouvrante {
            continue;
        }
        let mut n = 0;
        for (nom, valeur) in attributs(segment) {
            n += 1;
            if nom.split(':').any(|partie| partie.len() > NOM_AU_PLUS) {
                return None;
            }
            let reecrite = valeur.contains(['&', '\t', '\n', '\r']);
            if reecrite {
                balisage.chaines += 1;
            }
            if let Some(prefixe) = declaration(nom) {
                let longueur = longueur_developpee(valeur);
                if longueur > NOM_AU_PLUS as u64 {
                    return None;
                }
                balisage.declarations += 1;
                prefixes.insert(prefixe);
                if reecrite {
                    balisage.adresses_reecrites += 1;
                    balisage.octets_des_adresses += longueur;
                }
            }
        }
        balisage.recherches = balisage.recherches.saturating_add(n + 1);
        let n = n.min(ATTRIBUTS_AU_PLUS);
        balisage.paires = balisage.paires.saturating_add(n * n.saturating_sub(1) / 2);
    }
    balisage.prefixes = prefixes.len() as u64;
    Some(balisage)
}

/// Le préfixe que déclare l'attribut `nom`, s'il déclare un espace de noms, comme roxmltree le
/// lit (R368) : `xmlns:p` déclare `p` ; `xmlns`, et tout nom dont la partie locale est `xmlns`
/// quel que soit son préfixe (`z:xmlns`), l'espace de noms par défaut (`None`).
fn declaration(nom: &str) -> Option<Option<&str>> {
    match nom.split_once(':') {
        Some(("xmlns", prefixe)) => Some(Some(prefixe)),
        Some((_, "xmlns")) => Some(None),
        None if nom == "xmlns" => Some(None),
        _ => None,
    }
}

/// Les attributs de la balise ouvrante `balise` (son texte après `<`), nom et valeur, jusqu'à sa
/// fin (`>`) ou jusqu'au `<` suivant, qu'aucune valeur ne contient : chaque `=` hors des valeurs
/// en est un, et son nom est le mot qui le précède.
fn attributs(balise: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut reste = balise;
    std::iter::from_fn(move || {
        loop {
            let i = reste.find(['=', '>', '"', '\''])?;
            let (avant, apres) = (&reste[..i], &reste[i + 1..]);
            match reste.as_bytes()[i] {
                b'=' => {
                    let avant = avant.trim_end_matches(espace);
                    let nom = &avant[avant.rfind(espace).map_or(0, |j| j + 1)..];
                    let valeur = apres.trim_start_matches(espace);
                    let (valeur, suite) = match valeur.chars().next() {
                        Some(guillemet @ ('"' | '\'')) => {
                            let valeur = &valeur[1..];
                            let fin = valeur.find(guillemet).unwrap_or(valeur.len());
                            (&valeur[..fin], valeur.get(fin + 1..).unwrap_or(""))
                        }
                        _ => ("", apres),
                    };
                    reste = suite;
                    return Some((nom, valeur));
                }
                b'>' => {
                    reste = "";
                    return None;
                }
                // Un guillemet hors d'une valeur : sauté jusqu'à son pareil.
                guillemet => {
                    let fin = apres
                        .find(char::from(guillemet))
                        .map_or(apres.len(), |f| f + 1);
                    reste = &apres[fin..];
                }
            }
        }
    })
}

#[cfg(test)]
mod tests;
