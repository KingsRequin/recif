//! L'état que Récif retient d'une session à l'autre, sans que l'utilisateur le règle : écrit
//! par l'appli dans `%APPDATA%\Recif\etat.json` (conception, 6.8). Ce qu'il
//! règle est dans `reglages.toml` ([`crate::reglages`]), que sa main modifie aussi : l'appli n'y
//! change que la clé d'un geste, et garde le reste tel quel.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::place::PlaceRetenue;
use crate::session::{self, Session};
use crate::vues::VuesRetenues;

/// Chaque champ absent du fichier garde sa valeur par défaut.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "EtatDuFichier")]
pub struct Etat {
    /// La place des fenêtres, une par écran.
    pub places: Vec<PlaceRetenue>,
    /// L'aperçu fermé par la bascule ou Alt+P : les fenêtres qui s'ouvrent ensuite le prennent
    /// fermé. Ouvert par défaut (R264).
    pub apercu_ferme: bool,
    /// Les fenêtres à rouvrir. Illisible, elle vaut `None` et le reste tient (R631) ; le Récif
    /// du plan 3 ignore ce champ.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<Session>,
    /// La session vient d'être rouverte, et l'on ne sait pas encore si Récif y survit. Lu au
    /// lancement, il s'est arrêté net à ce moment-là.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reouverture: bool,
    /// L'affichage de chaque dossier réglé (R809) ; un élément illisible se perd seul.
    #[serde(skip_serializing_if = "VuesRetenues::est_vide")]
    pub vues: VuesRetenues,
    /// Le fichier avait une session, illisible : à dire au journal.
    #[serde(skip)]
    pub session_illisible: bool,
    /// Le nombre d'affichages illisibles du fichier : à dire au journal.
    #[serde(skip)]
    pub vues_illisibles: usize,
}

/// Le fichier, sa session et ses vues pas encore lues.
#[derive(Default, Deserialize)]
#[serde(default)]
struct EtatDuFichier {
    places: Vec<PlaceRetenue>,
    apercu_ferme: bool,
    session: Option<Value>,
    reouverture: bool,
    vues: Option<Value>,
}

impl From<EtatDuFichier> for Etat {
    fn from(fichier: EtatDuFichier) -> Self {
        let session = fichier.session.map(session::lire);
        let (vues, vues_illisibles) = fichier.vues.map(VuesRetenues::lire).unwrap_or_default();
        Self {
            places: fichier.places,
            apercu_ferme: fichier.apercu_ferme,
            reouverture: fichier.reouverture,
            vues,
            vues_illisibles,
            session_illisible: matches!(session, Some(Err(_))),
            session: session.and_then(Result::ok).flatten(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_json() {
        let etat = Etat {
            places: vec![PlaceRetenue {
                ecran: r"\\.\DISPLAY2".into(),
                largeur_ecran: 3840,
                hauteur_ecran: 2160,
                x: 436,
                y: 160,
                largeur: 2000,
                hauteur: 1500,
                agrandie: true,
                dpi: 144,
            }],
            apercu_ferme: true,
            reouverture: true,
            ..Etat::default()
        };
        let texte = serde_json::to_string(&etat).unwrap();
        assert_eq!(serde_json::from_str::<Etat>(&texte).unwrap(), etat);
        // Le repère ne s'écrit que posé.
        let texte = serde_json::to_string(&Etat::default()).unwrap();
        assert!(!texte.contains("reouverture"), "{texte}");
        assert_eq!(serde_json::from_str::<Etat>("{}").unwrap(), Etat::default());
    }
}
