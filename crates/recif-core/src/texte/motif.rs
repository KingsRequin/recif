//! Ce qui se tape dans une recherche, comparé aux noms (R1003, R1020).

use std::cell::LazyCell;

use super::replie;

/// Un motif de recherche, replié une fois pour toutes les comparaisons d'un filtrage : ses mots se
/// trouvent tous, dans n'importe quel ordre, sans casse ni accents.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Motif(Vec<Mot>);

/// Un mot tapé, replié. `*` et `?` y sont des jokers, tout autre signe est littéral.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mot(String);

impl Motif {
    /// Les guillemets et les signes invisibles, qu'aucun nom ne contient, sont retirés.
    pub fn new(texte: &str) -> Self {
        let texte: String = texte
            .chars()
            .filter(|&c| c != '"' && (c.is_whitespace() || !c.is_control()))
            .collect();
        let mots = texte.split_whitespace().map(replie);
        Self(mots.filter(|mot| !mot.is_empty()).map(Mot).collect())
    }

    /// Un motif vide ne cache rien.
    pub fn est_vide(&self) -> bool {
        self.0.is_empty()
    }

    /// Vrai si l'élément `nom`, de chemin `chemin`, a tous les mots. `chemin` part du dossier montré, ou
    /// du disque quand la recherche porte partout ; seuls les mots avec un « \ » le regardent.
    pub fn trouve_dans(&self, nom: &str, chemin: &str) -> bool {
        // Chaque sujet ne se replie que si un mot le regarde.
        let nom = LazyCell::new(|| replie(nom));
        let chemin = LazyCell::new(|| replie(chemin));
        self.0
            .iter()
            .all(|mot| mot.est_dans(if mot.au_chemin() { &chemin } else { &nom }))
    }

    pub(crate) fn mots(&self) -> &[Mot] {
        &self.0
    }
}

impl Mot {
    pub(crate) fn texte(&self) -> &str {
        &self.0
    }

    /// Un mot avec un « \ » se compare au chemin, les autres au nom.
    pub(crate) fn au_chemin(&self) -> bool {
        self.0.contains('\\')
    }

    /// Un mot à joker vaut pour le nom entier (`*.png` n'est pas dans « a.png.bak ») ; pour un chemin,
    /// jusqu'à sa fin seulement : son début reste libre.
    pub(crate) fn a_un_joker(&self) -> bool {
        self.0.contains(['*', '?'])
    }

    fn est_dans(&self, sujet: &str) -> bool {
        if self.a_un_joker() {
            correspond(&self.0, sujet, self.au_chemin())
        } else {
            sujet.contains(&self.0)
        }
    }
}

/// `texte` entier s'écrit-il comme `motif` ? Avec `debut_libre`, une fin de `texte` suffit.
fn correspond(motif: &str, texte: &str, debut_libre: bool) -> bool {
    let (mut m, mut t) = (motif.chars(), texte.chars());
    // Le dernier `*` lu : ce qui le suit dans le motif, et d'où il reprend dans le texte. Un `*` plus
    // ancien n'a jamais à s'allonger : le temps reste au plus celui du produit des longueurs.
    let mut reprise = debut_libre.then(|| (m.clone(), t.clone()));
    loop {
        match (m.next(), t.clone().next()) {
            (Some('*'), _) => reprise = Some((m.clone(), t.clone())),
            (None, None) => return true,
            (Some(voulu), Some(c)) if voulu == '?' || voulu == c => {
                t.next();
            }
            _ => {
                let Some((suite, depuis)) = &mut reprise else {
                    return false;
                };
                if depuis.next().is_none() {
                    return false;
                }
                (m, t) = (suite.clone(), depuis.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests;
