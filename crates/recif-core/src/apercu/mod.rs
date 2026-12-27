//! La logique pure de l'aperçu : le genre d'un fichier, le sujet tiré de la sélection, le jeton
//! d'annulation, les infos mises en mots, la place du panneau, le cadrage d'une image, le temps
//! d'une animation, la forme d'onde d'un son, les pages d'un document, la libération du lecteur de vidéo et le fichier voisin
//! de la vue en grand. Les lecteurs sont dans `recif-apercu`.

pub mod animation;
pub mod cadrage;
pub mod choix_texte;
pub mod exif;
mod genre;
mod infos;
mod jeton;
pub mod lecteur;
pub mod lien;
pub mod onde;
pub mod pages;
pub mod place;
mod sujet;
pub mod texte;
mod voisins;

pub use genre::{Genre, genre_de};
pub use infos::{
    Info, LIGNES_D_UN_DOSSIER, cotes_d_un_modele, date_et_heure, date_exif, debit, dimensions,
    dossiers_et_fichiers, duree_lisible, exposition, familles_lisibles, focale, images_par_seconde,
    infos_de_plusieurs, infos_immediates, lignes_au_plus, ouverture, taille_d_un_dossier,
    taille_totale, temps_de_lecture,
};
pub use jeton::Jeton;
pub use sujet::{Element, Plusieurs, Sujet, plusieurs_a_jour, sujet_de};
pub use voisins::voisin;

#[cfg(test)]
mod tests;
