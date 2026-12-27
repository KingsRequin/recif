//! Formats d'affichage : tailles, dates, contenu des dossiers, états.

use crate::citation::citer;
use crate::comparaison::Precision;
use crate::entree::DateLocale;
use crate::groupes::Jour;

const UNITES: [&str; 4] = ["Ko", "Mo", "Go", "To"];

/// Taille en base 1024 : « 512 o », « 85,9 Ko », « 442 Ko », « 1,47 To ».
///
/// En Ko, Mo et Go : une décimale sous 100, un entier à partir de 100 ; en To : deux
/// décimales. Les arrondis se font en entiers, la moitié vers le haut (1 280 o donnent
/// « 1,3 Ko »), et c'est la valeur arrondie qui décide : 99,95 Ko s'écrit « 100 Ko », et ce qui
/// s'arrondirait à 1024 passe dans l'unité supérieure.
pub fn taille_lisible(octets: u64) -> String {
    if octets < 1024 {
        return format!("{octets} o");
    }
    // Plus grande unité où la valeur vaut au moins 1.
    let mut rang = 0;
    while rang + 1 < UNITES.len() && octets >= 1u64 << (10 * (rang + 2)) {
        rang += 1;
    }
    let octets = u128::from(octets);
    loop {
        let unite = 1u128 << (10 * (rang + 1));
        // `n` divisé par l'unité, arrondi à l'entier le plus proche, la moitié vers le haut.
        let arrondi = |n: u128| (n + unite / 2) / unite;
        if rang == UNITES.len() - 1 {
            let centiemes = arrondi(octets * 100);
            return format!("{},{:02} To", centiemes / 100, centiemes % 100);
        }
        let dixiemes = arrondi(octets * 10);
        if dixiemes < 1000 {
            return format!("{},{} {}", dixiemes / 10, dixiemes % 10, UNITES[rang]);
        }
        let entier = arrondi(octets);
        if entier < 1024 {
            return format!("{entier} {}", UNITES[rang]);
        }
        rang += 1;
    }
}

/// Date courte : « 13/10/2024 ».
pub fn date_courte(d: &DateLocale) -> String {
    format!("{:02}/{:02}/{:04}", d.jour, d.mois, d.annee)
}

/// Quand un élément a servi, vu d'`aujourd_hui` : l'heure seule d'aujourd'hui et d'hier, que leur groupe nomme
/// déjà, « 09:42 » ; sinon la date.
pub fn date_d_ouverture(d: &DateLocale, aujourd_hui: Jour) -> String {
    match aujourd_hui.numero() - Jour::de(d).numero() {
        0 | 1 => heure_courte(d),
        _ => date_courte(d),
    }
}

/// « 09:42 ».
pub fn heure_courte(d: &DateLocale) -> String {
    format!("{:02}:{:02}", d.heure, d.minute)
}

/// La date d'un fichier comparé, assez précise pour la distinguer de celle d'en face, sans être plus
/// large que [`date_courte`] : « 13/10/2024 », « 13/10 09:05 » le même jour, « 09:05:32 » la même
/// minute. `ms` : la même date, d'où viennent les secondes.
pub fn date_a_comparer(d: &DateLocale, ms: i64, precision: Precision) -> String {
    match precision {
        Precision::Jour => date_courte(d),
        Precision::Minute => format!("{:02}/{:02} {:02}:{:02}", d.jour, d.mois, d.heure, d.minute),
        Precision::Seconde => {
            let secondes = ms.div_euclid(1000).rem_euclid(60);
            format!("{:02}:{:02}:{secondes:02}", d.heure, d.minute)
        }
    }
}

/// L'accord au nombre `n` : `singulier` pour zéro et un (en français, « 0 élément »),
/// `pluriel` au-delà. La seule règle des textes comptés de Récif (« 1 élément », « 3 éléments
/// copiés », « pour les coller »).
pub fn accorder<'a>(n: u64, singulier: &'a str, pluriel: &'a str) -> &'a str {
    if n <= 1 { singulier } else { pluriel }
}

/// Un nombre par groupes de trois chiffres : « 512 », « 14 532 ».
pub fn nombre(n: u64) -> String {
    let chiffres = n.to_string();
    let mut texte = String::with_capacity(chiffres.len() * 4 / 3);
    for (i, c) in chiffres.chars().enumerate() {
        if i > 0 && (chiffres.len() - i).is_multiple_of(3) {
            texte.push(' ');
        }
        texte.push(c);
    }
    texte
}

/// « 1 élément », « 20 000 éléments ».
pub fn elements(n: usize) -> String {
    let n = n as u64;
    format!("{} {}", nombre(n), accorder(n, "élément", "éléments"))
}

/// Contenu d'un dossier : « Vide », « 1 élément », « 13 éléments ».
pub fn contenu_lisible(n: u64) -> String {
    match n {
        0 => "Vide".to_string(),
        _ => format!("{} {}", nombre(n), accorder(n, "élément", "éléments")),
    }
}

/// Barre d'état : « Rien de sélectionné », « 3 sélectionnés (12,4 Mo) ».
///
/// `taille` vaut `None` quand la sélection ne contient que des dossiers.
pub fn etat_selection(n: usize, taille: Option<u64>) -> String {
    if n == 0 {
        return "Rien de sélectionné".to_string();
    }
    let n = n as u64;
    let base = format!(
        "{} {}",
        nombre(n),
        accorder(n, "sélectionné", "sélectionnés")
    );
    match taille {
        Some(octets) => format!("{base} ({})", taille_lisible(octets)),
        None => base,
    }
}

/// Espace libre d'un disque : « 313 Go libres ».
pub fn libre_lisible(octets: u64) -> String {
    format!("{} libres", taille_lisible(octets))
}

/// Ce que la recherche montre du dossier : « Aucun résultat sur 54 », « 3 résultats sur 54 ».
pub fn resultats_lisibles(n: usize, total: usize) -> String {
    let (n, total) = (n as u64, nombre(total as u64));
    match n {
        0 => format!("Aucun résultat sur {total}"),
        _ => format!(
            "{} {} sur {total}",
            nombre(n),
            accorder(n, "résultat", "résultats")
        ),
    }
}

/// Ce que la recherche a trouvé : « 12 résultats » ; ou, quand `restants` autres ne se montrent pas,
/// « 10 000 premiers résultats sur 19 240 ».
pub fn trouves_lisibles(n: usize, restants: u64) -> String {
    let n = n as u64;
    let resultats = accorder(n, "résultat", "résultats");
    match (n, restants) {
        (0, _) => "Aucun résultat".to_owned(),
        (_, 0) => format!("{} {resultats}", nombre(n)),
        _ => format!(
            "{} {} {resultats} sur {}",
            nombre(n),
            accorder(n, "premier", "premiers"),
            nombre(n + restants)
        ),
    }
}

/// Ce qu'une recherche a trouvé sur les `regardes` premiers éléments d'un dossier, où elle s'est arrêtée :
/// « 12 résultats sur 100 000 éléments regardés ». `court` : la même en peu de place.
pub fn trouves_parmi(n: usize, regardes: usize, court: bool) -> String {
    let regardes = regardes as u64;
    let quoi = match court {
        true => accorder(regardes, "regardé", "regardés"),
        false => accorder(regardes, "élément regardé", "éléments regardés"),
    };
    format!("{} sur {} {quoi}", trouves_lisibles(n, 0), nombre(regardes))
}

/// Ce qu'une recherche arrêtée à son plus grand nombre de résultats a trouvé : « 10 000 premiers
/// résultats ».
pub fn premiers_trouves(n: usize) -> String {
    let n = n as u64;
    let quoi = accorder(n, "premier résultat", "premiers résultats");
    format!("{} {quoi}", nombre(n))
}

/// Ce qui n'a pas pu se lire, à la suite d'un compte : « (3 dossiers illisibles) » ; vide si tout se lit.
pub fn illisibles_a_la_suite(n: usize) -> String {
    let n = n as u64;
    match n {
        0 => String::new(),
        _ => format!(
            " ({} {})",
            nombre(n),
            accorder(n, "dossier illisible", "dossiers illisibles")
        ),
    }
}

/// Ce qu'une vue à plat a laissé de côté : les dossiers illisibles, et la suite si la limite est
/// atteinte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HorsDeLaVueAPlat {
    pub illisibles: usize,
    /// Combien de fichiers elle lit au plus, si elle s'est arrêtée là.
    pub limite: Option<usize>,
}

/// Ce que montre une vue à plat : « 1 234 fichiers, sous-dossiers compris (3 dossiers illisibles) »,
/// ou ce que la recherche en garde (`total` : tous ses fichiers), « 3 résultats sur 1 234, … ».
/// `court` : la même en peu de place, « 1 234 fichiers, à plat ».
pub fn a_plat_lisible(
    montres: usize,
    total: Option<usize>,
    dehors: HorsDeLaVueAPlat,
    court: bool,
) -> String {
    // Des fichiers sont arrivés depuis, dans une liste déjà pleine : ce ne sont plus « les premiers ».
    let au_dela = |n: usize| {
        let limite = dehors.limite.filter(|&limite| n > limite)?;
        Some(format!("plus de {} fichiers", nombre(limite as u64)))
    };
    let fichiers = |n: usize| {
        if let Some(texte) = au_dela(n) {
            return texte.replacen('p', "P", 1);
        }
        let n = n as u64;
        match (n, dehors.limite.is_some()) {
            (0, _) => "Aucun fichier".to_owned(),
            (2.., true) => format!("{} premiers fichiers", nombre(n)),
            _ => format!("{} {}", nombre(n), accorder(n, "fichier", "fichiers")),
        }
    };
    let mut texte = match total {
        Some(total) if dehors.limite.is_some() => {
            let resultats = resultats_lisibles(montres, total);
            let sur = nombre(total as u64);
            let debut = resultats.strip_suffix(&sur).unwrap_or(&resultats);
            let tous = au_dela(total).unwrap_or_else(|| format!("les {}", fichiers(total)));
            format!("{debut}{tous}")
        }
        Some(total) => resultats_lisibles(montres, total),
        None => fichiers(montres),
    };
    texte.push_str(if court {
        ", à plat"
    } else {
        ", sous-dossiers compris"
    });
    texte.push_str(&illisibles_a_la_suite(dehors.illisibles));
    texte
}

/// Titre et message de la confirmation d'une suppression définitive (Maj+Suppr).
///
/// `premier` est le nom du premier élément, montré quand il est seul ; plusieurs disent combien d'entre
/// eux sont cachés (R830). `jetes` : ils sont déjà à la corbeille. `nombre` vaut au moins 1 : on ne confirme
/// jamais la suppression de rien (`debug_assert!`).
pub fn confirmation_suppression(
    nombre: usize,
    caches: usize,
    premier: &str,
    est_dossier: bool,
    jetes: bool,
) -> (String, String) {
    debug_assert!(nombre > 0, "une confirmation porte sur au moins un élément");
    if nombre > 1 {
        // D'un bloc : la boîte coupe le titre avant « dont ».
        let dont = match caches {
            0 => String::new(),
            1 => ", dont\u{a0}1\u{a0}caché".to_owned(),
            n => format!(", dont\u{a0}{n}\u{a0}cachés"),
        };
        return (
            format!("Supprimer définitivement {}{dont} ?", elements(nombre)),
            match jetes {
                true => "Ils seront effacés pour de bon : Ctrl+Z ne pourra pas les rendre.",
                false => "Ils ne passeront pas par la corbeille : Ctrl+Z ne pourra pas les rendre.",
            }
            .to_owned(),
        );
    }
    let titre = if est_dossier {
        format!("Supprimer définitivement « {premier} » et tout son contenu ?")
    } else {
        format!("Supprimer définitivement « {premier} » ?")
    };
    (
        titre,
        match jetes {
            true => "Il sera effacé pour de bon : Ctrl+Z ne pourra pas le rendre.",
            false => "Il ne passera pas par la corbeille : Ctrl+Z ne pourra pas le rendre.",
        }
        .to_owned(),
    )
}

/// L'avis d'un renommage fermé parce que l'élément est parti ou a changé de nom sur le disque
/// pendant qu'on tapait (R166).
pub fn renommage_perdu(nom: &str) -> String {
    format!(
        "{} a changé pendant le renommage : rien n'a été renommé.",
        citer(nom)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resultats_trouves_et_ceux_qui_ne_se_montrent_pas() {
        assert_eq!(trouves_lisibles(0, 0), "Aucun résultat");
        assert_eq!(trouves_lisibles(1, 0), "1 résultat");
        assert_eq!(trouves_lisibles(12, 0), "12 résultats");
        assert_eq!(
            trouves_lisibles(10_000, 9_240),
            "10 000 premiers résultats sur 19 240"
        );
        assert_eq!(trouves_lisibles(1, 4), "1 premier résultat sur 5");
    }

    #[test]
    fn tailles() {
        assert_eq!(taille_lisible(512), "512 o");
        assert_eq!(taille_lisible(87_962), "85,9 Ko");
        assert_eq!(taille_lisible(452_608), "442 Ko");
        assert_eq!(taille_lisible(1_153_434), "1,1 Mo");
        assert_eq!(taille_lisible(13_631_488), "13,0 Mo");
        assert_eq!(taille_lisible(413_390_000_000), "385 Go");
        assert_eq!(taille_lisible(1_616_272_000_000), "1,47 To");
        assert_eq!(taille_lisible(0), "0 o");
        assert_eq!(taille_lisible(1023 * 1024), "1023 Ko");
    }

    #[test]
    fn tailles_aux_limites() {
        assert_eq!(taille_lisible(1023), "1023 o");
        assert_eq!(taille_lisible(1024), "1,0 Ko");
        assert_eq!(taille_lisible(1_048_575), "1,0 Mo");
        assert_eq!(taille_lisible(1_048_576), "1,0 Mo");
        // 99,96 Ko s'arrondit à 100 : plus de décimale.
        assert_eq!(taille_lisible(102_359), "100 Ko");
        assert_eq!(taille_lisible(u64::MAX), "16777216,00 To");
    }

    #[test]
    fn la_moitie_s_arrondit_vers_le_haut() {
        // 1,25 Ko : une moitié exacte, qui monte (et non vers le chiffre pair).
        assert_eq!(taille_lisible(1280), "1,3 Ko");
        assert_eq!(taille_lisible(1_310_720), "1,3 Mo");
        // 1,005 To est entre ces deux tailles.
        assert_eq!(taille_lisible(1_105_009_185_914), "1,00 To");
        assert_eq!(taille_lisible(1_105_009_185_915), "1,01 To");
        // Sous 99,95 Ko, une décimale ; à partir de là, l'entier.
        assert_eq!(taille_lisible(102_348), "99,9 Ko");
        assert_eq!(taille_lisible(102_349), "100 Ko");
        // Sous 1 023,5 Ko, l'entier ; à partir de là, l'unité supérieure.
        assert_eq!(taille_lisible(1_048_063), "1023 Ko");
        assert_eq!(taille_lisible(1_048_064), "1,0 Mo");
        // Le même passage de Go en To.
        assert_eq!(taille_lisible(1_099_000_000_000), "1,00 To");
    }

    #[test]
    fn dates() {
        let d = DateLocale {
            annee: 2024,
            mois: 10,
            jour: 13,
            heure: 9,
            minute: 5,
        };
        assert_eq!(date_courte(&d), "13/10/2024");
        let precise = |precision| date_a_comparer(&d, 1_728_810_332_900, precision);
        assert_eq!(precise(Precision::Jour), "13/10/2024");
        assert_eq!(precise(Precision::Minute), "13/10 09:05");
        assert_eq!(precise(Precision::Seconde), "09:05:32");
        let d = DateLocale {
            annee: 2024,
            mois: 3,
            jour: 2,
            heure: 0,
            minute: 0,
        };
        assert_eq!(date_courte(&d), "02/03/2024");
    }

    #[test]
    fn accord_au_nombre() {
        assert_eq!(accorder(1, "le", "les"), "le");
        assert_eq!(accorder(2, "le", "les"), "les");
        assert_eq!(accorder(0, "le", "les"), "le");
        assert_eq!(elements(0), "0 élément");
        assert_eq!(elements(1), "1 élément");
        assert_eq!(elements(3), "3 éléments");
        assert_eq!(elements(20_000), "20 000 éléments");
    }

    #[test]
    fn contenus() {
        assert_eq!(contenu_lisible(0), "Vide");
        assert_eq!(contenu_lisible(1), "1 élément");
        assert_eq!(contenu_lisible(13), "13 éléments");
        assert_eq!(contenu_lisible(20_000), "20 000 éléments");
    }

    #[test]
    fn etats() {
        assert_eq!(etat_selection(0, None), "Rien de sélectionné");
        assert_eq!(etat_selection(1, Some(1_153_434)), "1 sélectionné (1,1 Mo)");
        assert_eq!(
            etat_selection(3, Some(13_002_342)),
            "3 sélectionnés (12,4 Mo)"
        );
        assert_eq!(etat_selection(2, None), "2 sélectionnés");
        assert_eq!(etat_selection(1, None), "1 sélectionné");
        assert_eq!(etat_selection(20_000, None), "20 000 sélectionnés");
        assert_eq!(libre_lisible(336_000_000_000), "313 Go libres");
    }

    #[test]
    fn resultats_d_une_recherche() {
        assert_eq!(resultats_lisibles(0, 54), "Aucun résultat sur 54");
        assert_eq!(resultats_lisibles(1, 54), "1 résultat sur 54");
        assert_eq!(resultats_lisibles(3, 54), "3 résultats sur 54");
        assert_eq!(resultats_lisibles(0, 20_000), "Aucun résultat sur 20 000");
        assert_eq!(
            resultats_lisibles(1_500, 20_000),
            "1 500 résultats sur 20 000"
        );
    }

    #[test]
    fn nombres_par_groupes_de_trois() {
        for (n, attendu) in [
            (0, "0"),
            (999, "999"),
            (2000, "2 000"),
            (14_532, "14 532"),
            (1_234_567, "1 234 567"),
        ] {
            assert_eq!(nombre(n), attendu);
        }
    }

    #[test]
    fn la_suppression_definitive_compte_les_caches() {
        let titre = |nombre, caches| confirmation_suppression(nombre, caches, "a", false, false).0;
        assert_eq!(
            titre(3, 1),
            "Supprimer définitivement 3 éléments, dont\u{a0}1\u{a0}caché ?"
        );
        assert_eq!(
            titre(3, 2),
            "Supprimer définitivement 3 éléments, dont\u{a0}2\u{a0}cachés ?"
        );
        // Seul, son nom se lit.
        assert_eq!(titre(1, 1), "Supprimer définitivement « a » ?");
    }

    #[test]
    fn textes_de_confirmation() {
        let (titre, message) = confirmation_suppression(1, 0, "photo.jpg", false, false);
        assert_eq!(titre, "Supprimer définitivement « photo.jpg » ?");
        assert_eq!(
            message,
            "Il ne passera pas par la corbeille : Ctrl+Z ne pourra pas le rendre."
        );
        let (titre, message) = confirmation_suppression(1, 0, "Photos", true, false);
        assert_eq!(
            titre,
            "Supprimer définitivement « Photos » et tout son contenu ?"
        );
        assert_eq!(
            message,
            "Il ne passera pas par la corbeille : Ctrl+Z ne pourra pas le rendre."
        );
        assert_eq!(
            renommage_perdu("notes.txt"),
            "« \u{2068}notes.txt\u{2069} » a changé pendant le renommage : rien n'a été renommé."
        );
        let (titre, message) = confirmation_suppression(3, 0, "a", true, false);
        assert_eq!(titre, "Supprimer définitivement 3 éléments ?");
        assert_eq!(
            message,
            "Ils ne passeront pas par la corbeille : Ctrl+Z ne pourra pas les rendre."
        );
    }
}
