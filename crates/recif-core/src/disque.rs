//! Rôle des disques (nom, couleur, jauge, infobulle) et famille d'un favori.

use crate::famille::{Famille, famille_du_picto};
use crate::format::{libre_lisible, taille_lisible};
use crate::pages::Couleur;
use crate::texte::egaux_sans_casse_ni_accents;

/// Le genre d'un disque, que `recif-sys` lit par `GetDriveTypeW` ; [`GenreDisque::Autre`]
/// quand il n'est pas connu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenreDisque {
    Fixe,
    Amovible,
    Reseau,
    Optique,
    Autre,
}

/// Famille qui donne sa couleur à un disque : celle qu'on lui a choisie, sinon d'après son nom (casse et
/// accents ignorés). Tout autre nom donne [`Famille::Autre`].
pub fn famille_du_disque(nom: &str, choisie: Option<Couleur>) -> Famille {
    if let Some(couleur) = choisie {
        return famille_de_la_couleur(couleur);
    }
    const ROLES: &[(&str, Famille)] = &[
        ("Système", Famille::Autre),
        ("Projets", Famille::Code),
        ("Données", Famille::Document),
        ("Sauvegardes", Famille::Archive),
        ("Jeux", Famille::Jeu),
        ("Logiciels", Famille::Executable),
    ];
    ROLES
        .iter()
        .find(|(role, _)| egaux_sans_casse_ni_accents(role, nom))
        .map_or(Famille::Autre, |&(_, famille)| famille)
}

/// La famille qui se montre de cette couleur : chaque couleur de la charte en a une.
fn famille_de_la_couleur(couleur: Couleur) -> Famille {
    match couleur {
        Couleur::Voix => Famille::Document,
        Couleur::Musique => Famille::Video,
        Couleur::Sons => Famille::Son,
        Couleur::Applis => Famille::Executable,
        Couleur::Mixage => Famille::Code,
        Couleur::Systeme => Famille::Autre,
        Couleur::Jeux => Famille::Jeu,
        Couleur::Lumiere => Famille::Image,
        Couleur::Ciel => Famille::Archive,
        Couleur::Anis => Famille::Modele3d,
    }
}

/// La couleur que montre cette famille ; `None` pour un dossier, qui n'en a pas.
pub fn couleur_de_la_famille(famille: Famille) -> Option<Couleur> {
    let mut toutes = Couleur::TOUS.iter().copied();
    toutes.find(|&couleur| famille_de_la_couleur(couleur) == famille)
}

/// Vrai quand le disque est rempli à 90 % ou plus. Un disque sans taille (`total == 0`) ou aux
/// chiffres incohérents (`libre > total`) n'est pas en danger, ni un volume optique : plein
/// par nature (un disque gravé, une image ISO), il n'a rien à libérer.
pub fn jauge_en_danger(genre: GenreDisque, total: u64, libre: u64) -> bool {
    if genre == GenreDisque::Optique || total == 0 || libre > total {
        return false;
    }
    let utilise = u128::from(total - libre);
    utilise * 10 >= u128::from(total) * 9
}

/// Vrai pour un volume optique sans aucune place libre : on ne peut que le lire.
fn en_lecture_seule(genre: GenreDisque, total: u64, libre: u64) -> bool {
    genre == GenreDisque::Optique && total > 0 && libre == 0
}

/// Le nom affiché d'un disque : son rôle dans les réglages, sinon le nom de son volume, sinon
/// son genre (« Disque local », « Lecteur réseau »…). Les noms de volume de la machine
/// (« Volume 2 ») ne disent pas les rôles du rangement : le rôle passe donc avant.
pub fn nom_du_disque(role: Option<&str>, volume: &str, genre: GenreDisque) -> String {
    let repli = match genre {
        GenreDisque::Reseau => "Lecteur réseau",
        GenreDisque::Amovible => "Disque amovible",
        GenreDisque::Optique => "Lecteur de DVD",
        GenreDisque::Fixe | GenreDisque::Autre => "Disque local",
    };
    [role.unwrap_or_default(), volume]
        .into_iter()
        .map(str::trim)
        .find(|nom| !nom.is_empty())
        .unwrap_or(repli)
        .to_owned()
}

/// Ce que la barre latérale et la barre d'état disent de l'espace d'un disque : « 313 Go
/// libres », « Lecture seule » pour un volume optique plein, rien sans support (`total` nul).
pub fn espace_lisible(genre: GenreDisque, total: u64, libre: u64) -> Option<String> {
    if total == 0 {
        return None;
    }
    if en_lecture_seule(genre, total, libre) {
        return Some("Lecture seule".to_owned());
    }
    Some(libre_lisible(libre))
}

/// L'infobulle d'un disque : « E: Données : 313 Go libres sur 932 Go ». `espace` vaut
/// `(total, libre)`, ou `None` pour un disque qui n'a pas répondu ; sans support (lecteur vide,
/// `total` nul), la lettre et le nom suffisent ; un volume optique plein dit « lecture seule »
/// et sa taille.
pub fn infobulle_disque(
    lettre: char,
    nom: &str,
    genre: GenreDisque,
    espace: Option<(u64, u64)>,
) -> String {
    match espace {
        None => format!("{lettre}: {nom} : injoignable"),
        Some((0, _)) => format!("{lettre}: {nom}"),
        Some((total, libre)) if en_lecture_seule(genre, total, libre) => {
            format!("{lettre}: {nom} : lecture seule, {}", taille_lisible(total))
        }
        Some((total, libre)) => format!(
            "{lettre}: {nom} : {} sur {}",
            libre_lisible(libre),
            taille_lisible(total)
        ),
    }
}

/// La part remplie de la jauge d'un disque, de 0 à 1 ; 0 pour un disque sans taille ou aux
/// chiffres incohérents.
pub fn remplissage(total: u64, libre: u64) -> f32 {
    if total == 0 || libre > total {
        return 0.0;
    }
    ((total - libre) as f64 / total as f64) as f32
}

/// Famille qui colore un favori (`nom`, `picto`), ou `None` (neutre). D'abord le pictogramme
/// s'il est celui d'une famille (`image` donne Image, `audio-lines` Son…). Sinon, si le favori
/// porte le nom du disque qui contient son chemin (`disque` : son nom et la couleur qu'on lui a choisie,
/// que l'appelant tire du chemin développé ; PROJETS sur « Projets »), la famille de ce disque. Un
/// dossier ordinaire d'un disque, comme Téléchargements sur « Données », reste neutre.
pub fn famille_du_favori(
    nom: &str,
    picto: &str,
    disque: Option<(&str, Option<Couleur>)>,
) -> Option<Famille> {
    if let Some(famille) = famille_du_picto(picto) {
        return Some(famille);
    }
    disque
        .filter(|(disque, _)| egaux_sans_casse_ni_accents(nom, disque))
        .map(|(disque, couleur)| famille_du_disque(disque, couleur))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_couleur_choisie_passe_avant_le_role() {
        for (rang, &couleur) in Couleur::TOUS.iter().enumerate() {
            let famille = famille_du_disque("Projets", Some(couleur));
            assert_eq!(couleur_de_la_famille(famille), Some(couleur));
            // Une par couleur : deux disques de couleurs différentes ne se confondent pas.
            let autres = &Couleur::TOUS[..rang];
            assert!(autres.iter().all(|&a| famille_de_la_couleur(a) != famille));
            let favori = famille_du_favori("PROJETS", "folder", Some(("Projets", Some(couleur))));
            assert_eq!(favori, Some(famille), "le favori du disque suit");
        }
        assert_eq!(famille_du_disque("Projets", None), Famille::Code);
        assert_eq!(couleur_de_la_famille(Famille::Dossier), None);
    }

    #[test]
    fn roles_des_disques() {
        assert_eq!(famille_du_disque("Système", None), Famille::Autre);
        assert_eq!(famille_du_disque("Projets", None), Famille::Code);
        assert_eq!(famille_du_disque("Données", None), Famille::Document);
        assert_eq!(famille_du_disque("Sauvegardes", None), Famille::Archive);
        assert_eq!(famille_du_disque("Jeux", None), Famille::Jeu);
        assert_eq!(famille_du_disque("Logiciels", None), Famille::Executable);
    }

    #[test]
    fn roles_sans_casse_ni_accents() {
        assert_eq!(famille_du_disque("PROJETS", None), Famille::Code);
        assert_eq!(famille_du_disque("donnees", None), Famille::Document);
        assert_eq!(famille_du_disque("SYSTEME", None), Famille::Autre);
        assert_eq!(famille_du_disque("Autre disque", None), Famille::Autre);
        assert_eq!(famille_du_disque("", None), Famille::Autre);
    }

    #[test]
    fn jauge() {
        let fixe = GenreDisque::Fixe;
        assert!(jauge_en_danger(fixe, 100, 10));
        assert!(!jauge_en_danger(fixe, 100, 11));
        assert!(!jauge_en_danger(fixe, 0, 0));
        assert!(!jauge_en_danger(fixe, 100, 101));
        assert!(jauge_en_danger(fixe, 100, 0));
        assert!(jauge_en_danger(fixe, u64::MAX, 0));
        assert!(!jauge_en_danger(fixe, u64::MAX, u64::MAX / 2));
        assert!(jauge_en_danger(GenreDisque::Amovible, 100, 0));
    }

    #[test]
    fn volume_optique_jamais_en_danger() {
        assert!(!jauge_en_danger(GenreDisque::Optique, 100, 0));
        assert!(!jauge_en_danger(GenreDisque::Optique, 100, 5));
    }

    #[test]
    fn familles_des_favoris_par_defaut() {
        let favoris = crate::reglages::Reglages::default().favoris;
        let familles = favoris.iter().map(|f| {
            let famille = famille_du_favori(&f.nom, &f.picto, Some(("Système", None)));
            (f.nom.as_str(), famille)
        });
        let attendues = [
            ("Bureau", None),
            ("Téléchargements", None),
            ("Documents", Some(Famille::Document)),
            ("Images", Some(Famille::Image)),
            ("Musique", Some(Famille::Son)),
        ];
        assert!(familles.eq(attendues));
        // Un dossier du nom du rôle de son disque en a la couleur.
        let projets = |disque| famille_du_favori("PROJETS", "folder", disque);
        assert_eq!(projets(Some(("Projets", None))), Some(Famille::Code));
        assert_eq!(projets(None), None);
    }

    #[test]
    fn nom_affiche_role_sinon_volume() {
        let fixe = GenreDisque::Fixe;
        assert_eq!(nom_du_disque(Some("Données"), "Volume 1", fixe), "Données");
        assert_eq!(nom_du_disque(None, "Volume 2", fixe), "Volume 2");
        assert_eq!(
            nom_du_disque(None, "RECIF_ESSAI", GenreDisque::Optique),
            "RECIF_ESSAI"
        );
    }

    #[test]
    fn sans_role_ni_volume_le_genre_nomme_le_disque() {
        let nom = |genre| nom_du_disque(None, "", genre);
        assert_eq!(nom(GenreDisque::Fixe), "Disque local");
        assert_eq!(nom(GenreDisque::Reseau), "Lecteur réseau");
        assert_eq!(nom(GenreDisque::Amovible), "Disque amovible");
        assert_eq!(nom(GenreDisque::Optique), "Lecteur de DVD");
        assert_eq!(nom(GenreDisque::Autre), "Disque local", "genre inconnu");
        assert_eq!(
            nom_du_disque(Some("  "), "  ", GenreDisque::Reseau),
            "Lecteur réseau"
        );
    }

    #[test]
    fn infobulle_espace_injoignable_ou_sans_support() {
        let go = 1u64 << 30;
        let fixe = GenreDisque::Fixe;
        assert_eq!(
            infobulle_disque('E', "Données", fixe, Some((932 * go, 313 * go))),
            "E: Données : 313 Go libres sur 932 Go"
        );
        assert_eq!(
            infobulle_disque('Z', "Réseau", GenreDisque::Reseau, None),
            "Z: Réseau : injoignable"
        );
        assert_eq!(
            infobulle_disque('I', "Lecteur", GenreDisque::Optique, Some((0, 0))),
            "I: Lecteur"
        );
    }

    #[test]
    fn volume_optique_plein_en_lecture_seule() {
        let mo = 1u64 << 20;
        let optique = GenreDisque::Optique;
        assert_eq!(
            infobulle_disque('I', "RECIF_ESSAI", optique, Some((700 * mo, 0))),
            "I: RECIF_ESSAI : lecture seule, 700 Mo"
        );
        assert_eq!(
            espace_lisible(optique, 700 * mo, 0).as_deref(),
            Some("Lecture seule")
        );
        // Un disque gravable qui a encore de la place dit son espace libre.
        assert_eq!(
            espace_lisible(optique, 700 * mo, 120 * mo).as_deref(),
            Some("120 Mo libres")
        );
        // Un disque fixe plein reste « 0 o libres » : c'est un avertissement.
        assert_eq!(
            espace_lisible(GenreDisque::Fixe, 700 * mo, 0).as_deref(),
            Some("0 o libres")
        );
        assert_eq!(espace_lisible(optique, 0, 0), None, "lecteur vide");
    }

    #[test]
    fn remplissage_de_la_jauge() {
        assert_eq!(remplissage(100, 25), 0.75);
        assert_eq!(remplissage(100, 100), 0.0);
        assert_eq!(remplissage(100, 0), 1.0);
        assert_eq!(remplissage(0, 0), 0.0, "sans support");
        assert_eq!(remplissage(100, 101), 0.0, "chiffres incohérents");
    }

    #[test]
    fn nom_different_du_disque_reste_neutre() {
        assert_eq!(
            famille_du_favori("Autre", "folder", Some(("Projets", None))),
            None
        );
    }
}
