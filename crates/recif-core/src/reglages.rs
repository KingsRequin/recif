//! Les réglages de l'utilisateur, dans `%APPDATA%\Recif\reglages.toml` : lisible, et modifiable à la main. [`fichier`]
//! les lit et les réécrit ; un [`Changement`] est un geste de la page des réglages, de la barre ou d'un menu.

use std::collections::{BTreeMap, BTreeSet};

use crate::pages::Couleur;
use crate::vues::Affichage;

mod changement;
pub mod fichier;
pub mod origine;

pub use changement::{ChampDeVue, Changement, FavoriRetire, FavoriVise, GesteDeFavori};
use origine::Dossiers;

/// Un raccourci de la barre latérale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Favori {
    pub nom: String,
    /// Tel qu'écrit : il peut commencer par une variable (`%USERPROFILE%`).
    pub chemin: String,
    /// Nom Lucide du pictogramme.
    pub picto: String,
}

impl Favori {
    fn new(nom: &str, chemin: &str, picto: &str) -> Self {
        Self {
            nom: nom.into(),
            chemin: chemin.into(),
            picto: picto.into(),
        }
    }
}

/// Le thème choisi (R2824).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ChoixDuTheme {
    #[default]
    CommeWindows,
    Sombre,
    Clair,
}

/// Les réglages de l'appli. Ce que le fichier ne dit pas vaut son origine ([`Reglages::default`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reglages {
    pub theme: ChoixDuTheme,
    pub dossier_demarrage: String,
    /// Celle d'un dossier jamais réglé (R2810). Sans jour, ni ce qui n'appartient qu'à un lieu.
    pub vue_par_defaut: Affichage,
    pub voir_caches: bool,
    pub favoris: Vec<Favori>,
    /// Le rôle donné à un disque, par lettre en majuscule (« Projets »…) : il lui donne son nom et sa couleur
    /// (`famille_du_disque`). Sans rôle, il a le nom que Windows lui donne.
    pub roles_disques: BTreeMap<char, String>,
    /// La couleur choisie d'un disque, par lettre en majuscule ; sans choix, elle vient de son rôle (R2812).
    pub couleurs_disques: BTreeMap<char, Couleur>,
    /// Les serveurs que la barre ne montre pas (R2814).
    pub hotes_caches: BTreeSet<String>,
    /// Les raccourcis changés, par commande, tels qu'écrits ; vide : aucun (R2818).
    pub raccourcis: BTreeMap<String, String>,
}

impl Reglages {
    /// Le rôle du disque de lettre `lettre` (sans casse), s'il en a un.
    pub fn role_du_disque(&self, lettre: char) -> Option<&str> {
        self.roles_disques
            .get(&lettre.to_ascii_uppercase())
            .map(String::as_str)
    }

    /// La couleur choisie pour le disque de lettre `lettre` ; `None` : celle de son rôle.
    pub fn couleur_du_disque(&self, lettre: char) -> Option<Couleur> {
        (self.couleurs_disques)
            .get(&lettre.to_ascii_uppercase())
            .copied()
    }
}

impl Default for Reglages {
    fn default() -> Self {
        let Dossiers { depart, favoris } = Dossiers::actuels();
        Self {
            theme: ChoixDuTheme::default(),
            dossier_demarrage: depart,
            vue_par_defaut: Affichage::default(),
            voir_caches: false,
            favoris,
            roles_disques: BTreeMap::new(),
            couleurs_disques: BTreeMap::new(),
            hotes_caches: BTreeSet::new(),
            raccourcis: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests;
