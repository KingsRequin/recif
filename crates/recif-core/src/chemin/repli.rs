//! Le chemin de la barre d'adresse, replié quand la place manque.

/// Ce que la barre d'adresse montre d'un chemin trop long pour sa place.
#[derive(Debug, Clone, PartialEq)]
pub struct Repli {
    /// Pour chaque segment, vrai s'il est replié derrière « … ».
    pub replies: Vec<bool>,
    /// La largeur laissée au dernier segment quand il ne tient pas entier.
    pub dernier: Option<f32>,
}

impl Repli {
    /// Vrai quand au moins un segment est replié : le bouton « … » se montre.
    pub fn plis(&self) -> bool {
        self.replies.contains(&true)
    }
}

/// Replie un chemin comme Windows : d'abord les dossiers du milieu, du plus haut au plus proche,
/// puis la racine ; le dossier courant (le dernier segment) reste toujours, et se raccourcit en
/// dernier recours. `largeurs` : la largeur de chaque segment ; `place` : la largeur disponible ;
/// `plis` : celle du bouton « … », comptée dès qu'un segment est replié.
pub fn replier(largeurs: &[f32], place: f32, plis: f32) -> Repli {
    let n = largeurs.len();
    let mut replies = vec![false; n];
    let Some(&courant) = largeurs.last() else {
        return Repli {
            replies,
            dernier: None,
        };
    };
    let mut total: f32 = largeurs.iter().sum();
    let occupe =
        |total: f32, replies: &[bool]| total + if replies.contains(&true) { plis } else { 0.0 };
    // Le milieu, du plus haut au plus proche, puis la racine ; jamais le dossier courant.
    let ordre = (1..n.saturating_sub(1)).chain((n > 1).then_some(0));
    for i in ordre {
        if occupe(total, &replies) <= place {
            break;
        }
        replies[i] = true;
        total -= largeurs[i];
    }
    let reste = occupe(total, &replies);
    let dernier = (reste > place).then(|| (place - (reste - courant)).max(0.0));
    Repli { replies, dernier }
}
