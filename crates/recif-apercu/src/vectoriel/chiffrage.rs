//! Ce que l'analyse XML d'un SVG prendra au plus, chiffré sur son texte avant que roxmltree ne
//! le lise (R355, R360 à R365, R371) : sa mémoire, les noms qu'elle compare, et ce que la
//! conversion gardera hors de ce que pèse l'arbre XML. Les comptes viennent des entités
//! (`entites`) et du balisage (`balisage`) ; ce que coûte chacun, mesuré en release sur
//! roxmltree 0.21.3, est ici.
//!
//! La mémoire compte le tampon du fichier, le texte que roxmltree en recopie et celui que
//! développent les entités, les morceaux en lesquels il le découpe, les chaînes où il range les
//! textes et valeurs qu'il réécrit (R374), ce qu'il réserve d'avance pour ses nœuds et ses
//! attributs, et les liaisons d'espaces de noms qu'il recopie.

use super::poids::{self, PAR_CHAINE};
use super::{NOEUDS_AU_PLUS, balisage, entites};

/// Les noms que l'analyse compare au plus, une à une : roxmltree cherche chaque renvoi parmi
/// toutes les déclarations d'entités, doublons compris, l'espace de noms de chaque élément et
/// attribut parmi ses liaisons, et compare chaque attribut d'un élément à ceux qui le précèdent.
const COMPARAISONS_AU_PLUS: u64 = 50_000_000;

/// La mémoire que prend un octet de texte développé (la valeur d'une entité, à chaque renvoi),
/// au plus : roxmltree le recopie en morceaux dont la capacité double (une valeur qui a un
/// retour chariot), les assemble, puis recopie l'assemblage dans l'arbre. Mesuré en release :
/// quatre fois, au ras, pour une valeur de 8 193 octets qui finit par un retour chariot (le
/// morceau double jusqu'à 16 384 octets) appelée 4 063 fois : 127,1 Mo alloués pour 128,0 Mo
/// chiffrés.
const PAR_OCTET_DEVELOPPE: u64 = 4;

/// La mémoire que prend un octet du texte du fichier, au plus, en plus de son tampon (R371) :
/// une fois de plus que le texte développé. Le premier morceau d'un texte (avant son premier
/// renvoi ou sa première section CDATA) est aussi recopié dans le nœud (`append_text`), et cette
/// copie vit encore quand la fusion assemble le texte et le recopie (`merge_text`). Relevé par
/// la relecture : une section CDATA de près de 16 Mio finie par un retour chariot, puis 2 031
/// renvois, prenait 143,5 Mo pour roxmltree seul, chiffrés 128,0 Mo à quatre fois ; au ras à
/// cinq fois, 1 016 renvois, 113 Mo au plus haut pour tout le dessin.
const PAR_OCTET_DU_FICHIER: u64 = 5;

/// Ce que coûte un morceau de texte (un renvoi, une section CDATA) ou une déclaration d'entité,
/// au plus : le morceau qu'il ajoute et celui qui le précède (deux `Cow<str>` dans un vecteur
/// qui double et se recopie) et leurs petites allocations, ou l'entité dans le vecteur des
/// déclarations. Mesuré en release : 214 octets par renvoi, juste après que le vecteur a doublé.
const PAR_MORCEAU: u64 = 256;

/// Ce que prend un nœud de l'arbre XML (`NodeData`), que roxmltree réserve d'avance. Mesuré en
/// release : 72 octets (7,2 Mo pour 100 000 éléments).
const PAR_NOEUD: u64 = 72;

/// Ce que prend un attribut de l'arbre XML (`AttributeData`), réservé de même. Mesuré en
/// release : 72 octets (14,4 Mo pour 200 000 attributs).
const PAR_ATTRIBUT: u64 = 72;

/// Ce que coûte une liaison d'espace de noms recopiée pendant l'analyse, au plus : un index de
/// 2 octets dans un vecteur qui double, et que son doublement recopie. Mesuré en release :
/// 6,2 octets.
const PAR_COPIE: u64 = 8;

/// Ce que coûte une liaison recopiée dans l'arbre XML, que la conversion garde.
const GARDE_PAR_COPIE: u64 = 2;

/// Ce que l'analyse d'un SVG prendra au plus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Chiffrage {
    /// La mémoire de l'analyse, en octets.
    pub memoire: u64,
    /// Les noms qu'elle compare.
    pub comparaisons: u64,
    /// Les octets que la conversion gardera hors de ce que pèse l'arbre XML (`poids`, qui compte
    /// le texte qu'il a recopié) : le tampon du fichier, que l'arbre emprunte (R370), les
    /// liaisons recopiées et les adresses d'espaces de noms réécrites.
    pub gardes: u64,
}

impl Chiffrage {
    /// Vrai si l'analyse tient en `memoire_au_plus` octets (la garde, ou ce qu'il en reste pour
    /// un SVG lié, R375) et sous le plafond des comparaisons.
    pub fn tient(&self, memoire_au_plus: u64) -> bool {
        self.memoire <= memoire_au_plus && self.comparaisons <= COMPARAISONS_AU_PLUS
    }
}

/// Ce que l'analyse du SVG `texte` prendra au plus ; `None` s'il se refuse d'office (une entité
/// balisée ou qui renvoie, R360 ; un nom ou une adresse trop longs à comparer, R364).
pub(super) fn chiffrer(texte: &str) -> Option<Chiffrage> {
    let entites = entites::developpement(texte)?;
    let balisage = balisage::balisage(texte, |valeur| entites.longueur_developpee(valeur))?;
    // Au plus B éléments déclarent un espace de noms, et chacun hérite d'au plus P liaisons, une
    // par préfixe.
    let copies = balisage.declarations.saturating_mul(balisage.prefixes);
    // roxmltree réserve un nœud par `<` (au plus un pour 4 octets, et sa limite) et un attribut
    // par `=` (au plus un pour 5 octets) : un attribut en prend au moins 5 (` a=""`), mais un
    // texte ajoute un nœud sans `<`, et le vecteur des nœuds peut alors doubler.
    let longueur = texte.len() as u64;
    let noeuds_reserves = balisage
        .chevrons
        .min(longueur / 4)
        .min(u64::from(NOEUDS_AU_PLUS));
    let noeuds = balisage.noeuds.min(u64::from(NOEUDS_AU_PLUS));
    let attributs = balisage.egalites.min(longueur / 5);
    let morceaux = entites
        .renvois
        .saturating_add(entites.declarees)
        .saturating_add(balisage.sections);
    // Le tampon du fichier, lu à sa taille (R370), puis ce que roxmltree recopie de son texte et
    // du texte développé (R371).
    let memoire = longueur
        .saturating_add(longueur.saturating_mul(PAR_OCTET_DU_FICHIER))
        .saturating_add(entites.octets.saturating_mul(PAR_OCTET_DEVELOPPE))
        .saturating_add(morceaux.saturating_mul(PAR_MORCEAU))
        .saturating_add(pointe(noeuds_reserves, noeuds).saturating_mul(PAR_NOEUD))
        .saturating_add(attributs.saturating_mul(PAR_ATTRIBUT))
        .saturating_add(copies.saturating_mul(PAR_COPIE))
        .saturating_add(balisage.chaines.saturating_mul(PAR_CHAINE));
    // Chaque renvoi parcourt les déclarations ; chaque copie de liaison se compare aux
    // déclarations de son élément (deux fois les copies, au plus) ; chaque recherche d'espace de
    // noms parcourt au plus une liaison par préfixe ; chaque paire d'attributs se compare.
    let comparaisons = entites
        .renvois
        .saturating_mul(entites.declarees)
        .saturating_add(copies.saturating_mul(2))
        .saturating_add(balisage.prefixes.saturating_mul(balisage.recherches))
        .saturating_add(balisage.paires);
    Some(Chiffrage {
        memoire,
        comparaisons,
        gardes: longueur
            .saturating_add(copies.saturating_mul(GARDE_PAR_COPIE))
            .saturating_add(poids::chaines(
                balisage.adresses_reecrites,
                balisage.octets_des_adresses,
            )),
    })
}

/// Les places que tient au plus, à son plus haut, un vecteur réservé à `reserve` places qui en
/// reçoit `longueur` : sa réserve s'il y suffit, sinon sa capacité doublée jusqu'à les tenir, et
/// l'ancienne pendant qu'il s'y recopie.
fn pointe(reserve: u64, longueur: u64) -> u64 {
    if longueur <= reserve {
        return reserve;
    }
    let mut capacite = reserve;
    while capacite < longueur {
        capacite = capacite.saturating_mul(2).max(4);
    }
    capacite.saturating_add(capacite / 2)
}

#[cfg(test)]
mod tests;
