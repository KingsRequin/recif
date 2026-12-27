//! La fiche d'un programme et ce que dit un raccourci (R285), lus sur l'ouvrier par
//! `recif_apercu` ; leur grande icône vient à part (`illustrations.rs`).

use std::path::Path;

use recif_apercu::Echec;
use recif_apercu::programme::{fiche_programme, lire_raccourci, propre};
use recif_core::apercu::Info;

use super::Lu;

/// La fiche du programme `chemin` ; sans `VERSIONINFO`, aucune info de plus.
pub(super) fn lire(chemin: &Path) -> (Result<Lu, Echec>, Vec<Info>) {
    let fiche = fiche_programme(chemin);
    let infos = fiche.iter().flat_map(|f| {
        [
            ("Produit", &f.produit),
            ("Éditeur", &f.editeur),
            ("Version", &f.version),
            ("Description", &f.description),
            ("Copyright", &f.copyright),
        ]
    });
    let infos = infos
        .filter_map(|(libelle, valeur)| Some(Info::new(libelle, valeur.clone()?)))
        .collect();
    (Ok(Lu::Programme(fiche)), infos)
}

/// Où mène le raccourci `chemin`, sans chercher ni toucher sa cible. L'adresse et les arguments
/// montrés tiennent sur une ligne bornée ; l'adresse suivie est l'entière.
pub(super) fn lire_un_raccourci(chemin: &Path) -> (Result<Lu, Echec>, Vec<Info>) {
    let raccourci = match lire_raccourci(chemin) {
        Ok(raccourci) => raccourci,
        Err(echec) => return (Err(echec), Vec::new()),
    };
    let chemin = |libelle, chemin: &Path| Info::chemin(libelle, chemin.display().to_string());
    let arguments = raccourci.arguments.to_string_lossy();
    let infos = [
        raccourci
            .adresse
            .as_deref()
            .and_then(propre)
            .map(|a| Info::new("Adresse", a)),
        raccourci.cible.as_deref().map(|c| chemin("Cible", c)),
        propre(&arguments).map(|a| Info::new("Arguments", a)),
        raccourci
            .dossier
            .as_deref()
            .map(|d| chemin("Démarrer dans", d)),
    ];
    let infos = infos.into_iter().flatten().collect();
    (Ok(Lu::Raccourci(raccourci)), infos)
}
