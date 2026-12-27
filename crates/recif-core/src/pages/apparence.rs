//! Les pictogrammes et les couleurs qu'une page peut prendre : des listes fermées (R1215).

/// Une liste fermée, dans l'ordre où elle se propose. Chaque nom s'enregistre (`pages.json`, `etiquettes.json`) : il ne
/// change jamais. Le libellé, lui, se montre.
macro_rules! liste_fermee {
    ($(#[$doc:meta])* $liste:ident { $($valeur:ident = $nom:literal, $libelle:literal;)+ }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $liste {
            $($valeur,)+
        }

        impl $liste {
            pub const TOUS: &[Self] = &[$(Self::$valeur,)+];

            pub fn nom(self) -> &'static str {
                match self {
                    $(Self::$valeur => $nom,)+
                }
            }

            /// Ce qu'en dit son infobulle.
            pub fn libelle(self) -> &'static str {
                match self {
                    $(Self::$valeur => $libelle,)+
                }
            }

            pub fn de(nom: &str) -> Option<Self> {
                Self::TOUS.iter().copied().find(|valeur| valeur.nom() == nom)
            }
        }
    };
}
pub(crate) use liste_fermee;

liste_fermee! {
    /// Le pictogramme d'une page ; son nom est celui de Lucide (0.460).
    Picto {
        Projets = "folder-kanban", "Projets";
        Jeux = "gamepad-2", "Jeux";
        Signet = "bookmark", "Signet";
        Etoile = "star", "Étoile";
        Coeur = "heart", "Cœur";
        Maison = "house", "Maison";
        Travail = "briefcase", "Travail";
        Etudes = "graduation-cap", "Études";
        Livre = "book-open", "Livre";
        Photo = "camera", "Photo";
        Image = "image", "Image";
        Film = "clapperboard", "Film";
        Musique = "music", "Musique";
        Dessin = "palette", "Dessin";
        Code = "code", "Code";
        Outils = "wrench", "Outils";
        Modele3d = "box", "Modèle 3D";
        Archives = "archive", "Archives";
        Voyage = "plane", "Voyage";
        Cuisine = "utensils", "Cuisine";
        Voiture = "car", "Voiture";
        Jardin = "sprout", "Jardin";
        Animaux = "paw-print", "Animaux";
        Argent = "wallet", "Argent";
    }
}

liste_fermee! {
    /// La couleur d'une page : une famille de la charte Balise (`Balise.c-…`, `app/ui/theme.slint`). Ni le
    /// rouge, qui dit un danger, ni le neutre, qui n'en est pas une.
    Couleur {
        Voix = "voix", "Bleu lavande";
        Musique = "musique", "Rose";
        Sons = "sons", "Orange";
        Applis = "applis", "Turquoise";
        Mixage = "mixage", "Vert";
        Systeme = "systeme", "Gris";
        Jeux = "jeux", "Violet";
        Lumiere = "lumiere", "Jaune";
        Ciel = "ciel", "Bleu ciel";
        Anis = "anis", "Anis";
    }
}

/// Celui d'une page dont le pictogramme n'est pas connu.
impl Default for Picto {
    fn default() -> Self {
        Self::Signet
    }
}

/// Celle d'une page dont la couleur n'est pas connue.
impl Default for Couleur {
    fn default() -> Self {
        Self::Ciel
    }
}
