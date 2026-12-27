use super::*;

#[test]
fn messages_des_echecs() {
    assert_eq!(
        Echec::Illisible.message(),
        Some("Aperçu impossible : le fichier est illisible.")
    );
    assert_eq!(Echec::Vide.message(), Some("Fichier vide."));
    assert_eq!(
        Echec::Protege.message(),
        Some("Ce fichier est protégé par un mot de passe.")
    );
    assert_eq!(Echec::TropGros.message(), Some("Trop lourd pour l'aperçu."));
    assert_eq!(
        Echec::Absent.message(),
        Some("Le lecteur de Récif est absent.")
    );
    assert_eq!(
        Echec::SansSurface.message(),
        Some("Ce modèle n'a aucune surface à montrer.")
    );
    assert_eq!(
        Echec::Compresse.message(),
        Some("Ce modèle est compressé : l'aperçu ne sait pas le lire.")
    );
    assert_eq!(Echec::SansLecteur.message(), None);
    assert_eq!(Echec::Annule.message(), None);
}
