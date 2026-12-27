//! Où sont les rangées d'une liste dont Slint seul connaît les hauteurs.

use std::collections::HashMap;

/// Une rangée : sa hauteur, et où y commence sa première ligne de texte.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rangee {
    pub hauteur: f32,
    pub lignes: f32,
}

/// Les rangées que la liste a montrées, telles qu'elles s'annoncent. Une `ListView` estime la place
/// des premières d'après la hauteur moyenne de celles qui se voient : leur haut change en défilant,
/// toutes ensemble. Seul compte donc le dernier annoncé ; les autres se déduisent des hauteurs.
#[derive(Debug, Default)]
pub struct Rangees {
    vues: HashMap<usize, Rangee>,
    derniere: Option<(usize, f32)>,
}

impl Rangees {
    /// La rangée `rang` est à `haut`, en pixels du contenu.
    pub fn poser(&mut self, rang: usize, haut: f32, rangee: Rangee) {
        self.vues.insert(rang, rangee);
        self.derniere = Some((rang, haut));
    }

    /// La rangée à la hauteur `y` du contenu, et `y` depuis son haut : négatif avant la première
    /// connue, plus que sa hauteur après la dernière. `None` si aucune ne s'est annoncée.
    pub fn viser(&self, y: f32) -> Option<(usize, f32, Rangee)> {
        let (mut rang, mut haut) = self.derniere?;
        let mut rangee = *self.vues.get(&rang)?;
        while y < haut {
            let Some(avant) = rang.checked_sub(1).and_then(|r| self.vues.get(&r)) else {
                break;
            };
            (rang, haut, rangee) = (rang - 1, haut - avant.hauteur, *avant);
        }
        while y >= haut + rangee.hauteur {
            let Some(apres) = self.vues.get(&(rang + 1)) else {
                break;
            };
            (rang, haut, rangee) = (rang + 1, haut + rangee.hauteur, *apres);
        }
        Some((rang, y - haut, rangee))
    }
}
