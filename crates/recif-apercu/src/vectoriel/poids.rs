//! Le poids d'un SVG avant que usvg ne le convertisse (R352) : la mémoire que prendront ses
//! arbres, estimée sur son XML, chaque renvoi déroulé comme usvg le fera. Un `use` recopie ce
//! qu'il désigne, un marqueur se recopie à chaque sommet (`marker-mid`) ou à chaque bout, et
//! chaque caractère d'un texte devient des glyphes mis en forme. Mesuré en release sur des SVG
//! de 16 Mio : 289 000 carrés, 368 Mo au plus haut ; un chemin de 16 Mio, 133 Mo ; 335 000
//! textes de cinq lettres, 2 407 Mo et 38 s.
//!
//! Les feuilles de style se comptent à part : usvg essaie chaque règle sur chaque élément.
//!
//! L'arbre XML reste en mémoire pendant la conversion. Le poids d'un élément, mesuré sur des
//! carrés, couvre ses cinq attributs ; les attributs au-delà se comptent sur l'arbre (R366),
//! comme le texte qu'il a recopié (R372). Le tampon du fichier, que l'arbre emprunte, se compte
//! à part (`chiffrage`).

use std::collections::{HashMap, HashSet};

use resvg::usvg::roxmltree::{Document, Node, NodeId, StringStorage};

/// Ce que coûte un élément, en octets : mesuré sur des carrés de cinq attributs (`x`, `y`,
/// `width`, `height`, `fill`), que l'arbre XML tient avec lui. 1 200 octets et 8 par octet de
/// leurs 14 octets de valeurs, mesurés avec les quelque 57 octets d'un carré dans le tampon du
/// fichier, désormais compté à part (R372) : 1 160, et 7 par octet de valeur.
const PAR_ELEMENT: u64 = 1160;
/// Les attributs par élément que couvre [`PAR_ELEMENT`].
const ATTRIBUTS_PAR_ELEMENT: u64 = 5;
/// Ce que tient dans l'arbre XML un attribut de plus (`AttributeData`). Mesuré en release :
/// 72 octets.
const PAR_ATTRIBUT: u64 = 72;
/// Ce que coûte un octet de ses attributs (un chemin, ses coordonnées) : 8 mesurés sur un
/// chemin de 16 Mio (133 Mo au plus haut), dont l'octet du tampon du fichier, compté à part.
const PAR_OCTET: u64 = 7;
/// Ce que coûte un caractère d'un texte (ses glyphes, leurs contours).
const PAR_CARACTERE: u64 = 1400;
/// Les essais de règles CSS sur des éléments qu'une conversion fait au plus.
const APPARIEMENTS_AU_PLUS: u64 = 50_000_000;
/// La profondeur des renvois et des imbrications au-delà de laquelle le SVG est trop lourd : la
/// pesée est récursive, et un fil n'a qu'une pile.
const PROFONDEUR_AU_PLUS: u32 = 512;

/// Les octets que prendront les arbres de usvg pour `doc`, les attributs que l'arbre XML tient
/// au-delà de cinq par élément et le texte qu'il a recopié ; `u64::MAX` s'il est trop lourd à
/// convertir (renvois trop profonds, feuilles de style trop longues pour ses éléments).
pub(super) fn octets(doc: &Document) -> u64 {
    let elements = doc.descendants().filter(Node::is_element).count() as u64;
    let attributs: u64 = doc.descendants().map(|n| n.attributes().len() as u64).sum();
    let attributs_de_plus = attributs
        .saturating_sub(elements.saturating_mul(ATTRIBUTS_PAR_ELEMENT))
        .saturating_mul(PAR_ATTRIBUT);
    let regles: u64 = doc
        .descendants()
        .filter(|n| n.has_tag_name("style"))
        .flat_map(|style| style.descendants().filter_map(|n| n.text()))
        .map(|texte| texte.matches('{').count() as u64)
        .sum();
    if regles.saturating_mul(elements) > APPARIEMENTS_AU_PLUS {
        return u64::MAX;
    }
    let mut pesee = Pesee {
        ids: doc
            .descendants()
            .filter_map(|n| Some((n.attribute("id")?, n)))
            .collect(),
        pesees: HashMap::new(),
        en_cours: HashSet::new(),
        marqueur: 0,
        par_sommet: false,
    };
    // Les marqueurs d'abord : ce qu'ils recopient sur chaque forme.
    let marqueurs: Vec<Node> = doc
        .descendants()
        .filter(|n| n.has_tag_name("marker"))
        .collect();
    if !marqueurs.is_empty() {
        let mut lourd = 0;
        for marqueur in marqueurs {
            lourd = lourd.max(pesee.element(marqueur, 0));
        }
        pesee.pesees.clear();
        pesee.marqueur = lourd;
        // `marker-mid` (ou le raccourci `marker`, en attribut ou en CSS) : un par sommet.
        pesee.par_sommet = doc.input_text().contains("marker-mid")
            || doc.input_text().contains("marker=")
            || doc.input_text().contains("marker:");
    }
    pesee
        .element(doc.root_element(), 0)
        .saturating_add(attributs_de_plus)
        .saturating_add(texte_recopie(doc))
}

/// Ce que tient le texte que l'arbre XML a recopié, et qu'il garde pendant la conversion (R372,
/// R374) : les textes et les valeurs d'attributs que roxmltree a réécrits (un retour chariot, un
/// renvoi, des morceaux assemblés ; une tabulation ou un saut de ligne dans un attribut), chacun
/// dans sa chaîne. Les autres empruntent le tampon du fichier.
fn texte_recopie(doc: &Document) -> u64 {
    let recopie = |copie: &StringStorage| match copie {
        StringStorage::Owned(copie) => chaine(copie.len() as u64),
        StringStorage::Borrowed(_) => 0,
    };
    doc.descendants()
        .map(|noeud| {
            let texte = noeud
                .text_storage()
                .filter(|_| noeud.is_text())
                .map_or(0, recopie);
            noeud
                .attributes()
                .map(|attribut| recopie(attribut.value_storage()))
                .fold(texte, u64::saturating_add)
        })
        .fold(0, u64::saturating_add)
}

/// Ce que coûte au plus une chaîne que roxmltree a recopiée (un `Arc<str>`), au-delà de ses
/// octets et d'un huitième d'eux (R374) : l'en-tête de l'`Arc` (16 octets), celui du tas (8),
/// l'arrondi du bloc à 16 octets (15 au plus) et ce que le tas tient pour lui (3 à 5 mesurés).
/// Mesuré en release sur le tas de Windows (`cout_des_chaines_recopiees`) : 34,8 octets pour
/// une chaîne de 1 à 8 octets, 52 de 9 à 24, 67,3 de 25 à 40, 84 de 41 à 56.
pub(super) const PAR_CHAINE: u64 = 48;

/// Ce que coûtent sur le tas `nombre` chaînes recopiées de `octets` octets en tout : leurs
/// octets, [`PAR_CHAINE`] chacune, et un huitième de leurs octets pour les blocs plus grands,
/// que le tas arrondit plus gros (1 144 octets mesurés pour 1 024, 4 216 pour 4 000).
pub(super) fn chaines(nombre: u64, octets: u64) -> u64 {
    octets
        .saturating_add(octets / 8)
        .saturating_add(nombre.saturating_mul(PAR_CHAINE))
}

/// Ce que coûte à l'arbre XML une chaîne de `longueur` octets qu'il a recopiée.
pub(super) fn chaine(longueur: u64) -> u64 {
    chaines(1, longueur)
}

/// Une pesée en cours : les éléments par identifiant, ceux déjà pesés, ceux en train de l'être
/// (un renvoi circulaire, que usvg ignore, ne compte pas), et ce qu'un marqueur recopie.
struct Pesee<'a, 'i> {
    ids: HashMap<&'a str, Node<'a, 'i>>,
    pesees: HashMap<NodeId, u64>,
    en_cours: HashSet<NodeId>,
    marqueur: u64,
    par_sommet: bool,
}

impl<'a, 'i> Pesee<'a, 'i> {
    /// Le poids de l'élément `noeud` et de ce qu'il contient ou désigne.
    fn element(&mut self, noeud: Node<'a, 'i>, profondeur: u32) -> u64 {
        if profondeur > PROFONDEUR_AU_PLUS {
            return u64::MAX;
        }
        if let Some(&poids) = self.pesees.get(&noeud.id()) {
            return poids;
        }
        if !self.en_cours.insert(noeud.id()) {
            return 0;
        }
        let attributs: u64 = noeud.attributes().map(|a| a.value().len() as u64).sum();
        let mut poids = PAR_ELEMENT.saturating_add(attributs.saturating_mul(PAR_OCTET));
        let nom = noeud.tag_name().name();
        if nom == "use" {
            let cible = noeud
                .attributes()
                .find(|a| a.name() == "href")
                .and_then(|a| a.value().strip_prefix('#'))
                .and_then(|id| self.ids.get(id).copied());
            if let Some(cible) = cible {
                poids = poids.saturating_add(self.element(cible, profondeur + 1));
            }
        }
        if self.marqueur > 0 && matches!(nom, "path" | "line" | "polyline" | "polygon") {
            let recopies = if self.par_sommet { sommets(noeud) } else { 2 };
            poids = poids.saturating_add(recopies.saturating_mul(self.marqueur));
        }
        for enfant in noeud.children() {
            let enfant = if enfant.is_element() {
                self.element(enfant, profondeur + 1)
            } else if enfant.is_text() && noeud.ancestors().any(|a| a.has_tag_name("text")) {
                let caracteres = enfant.text().map_or(0, |t| t.chars().count() as u64);
                caracteres.saturating_mul(PAR_CARACTERE)
            } else {
                0
            };
            poids = poids.saturating_add(enfant);
        }
        self.en_cours.remove(&noeud.id());
        self.pesees.insert(noeud.id(), poids);
        poids
    }
}

/// Les sommets d'une forme, au plus : la moitié des nombres de son tracé, plus un.
fn sommets(forme: Node) -> u64 {
    let trace = forme
        .attribute("d")
        .or_else(|| forme.attribute("points"))
        .unwrap_or("");
    let mut nombres = 0u64;
    let mut dans_un_nombre = false;
    for c in trace.chars() {
        let chiffre = c.is_ascii_digit() || c == '.';
        if chiffre && !dans_un_nombre {
            nombres += 1;
        }
        dans_un_nombre = chiffre;
    }
    nombres / 2 + 2
}

#[cfg(test)]
mod tests;
