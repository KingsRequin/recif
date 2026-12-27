//! Ce que Slint montre de la liste de chaque panneau (`Panneaux.liste-1`, `Panneaux.liste-2`).

use recif_core::disposition::Cote;
use recif_core::vues::GenreVue;
use recif_ui::{FenetrePrincipale, ListeUi, Panneaux, SurvolUi, VueListe};
use slint::ComponentHandle;

/// Une vue, telle que Slint la nomme.
pub fn vue_ui(genre: GenreVue) -> VueListe {
    match genre {
        GenreVue::Details => VueListe::Details,
        GenreVue::Miniatures => VueListe::Miniatures,
        GenreVue::Compacte => VueListe::Compacte,
        GenreVue::Fiches => VueListe::Fiches,
        GenreVue::Jeux => VueListe::Jeux,
    }
}

/// La vue que Slint nomme.
pub fn genre_de(vue: VueListe) -> GenreVue {
    match vue {
        VueListe::Details | VueListe::Corbeille | VueListe::Recents | VueListe::Docker => {
            GenreVue::Details
        }
        VueListe::Miniatures => GenreVue::Miniatures,
        VueListe::Compacte => GenreVue::Compacte,
        VueListe::Fiches => GenreVue::Fiches,
        VueListe::Jeux => GenreVue::Jeux,
    }
}

/// Ce que Slint montre de la liste du panneau `cote`.
pub fn vue_de(ui: &FenetrePrincipale, cote: Cote) -> ListeUi {
    let panneaux = ui.global::<Panneaux>();
    match cote {
        Cote::Premier => panneaux.get_liste_1(),
        Cote::Second => panneaux.get_liste_2(),
    }
}

/// Dit à Slint l'élément survolé de la liste du panneau `cote` : son rang et son nom.
pub fn poser_le_survol(ui: &FenetrePrincipale, cote: Cote, survole: Option<&(usize, String)>) {
    let (rang, nom) = survole.map_or((-1, ""), |(rang, nom)| {
        (i32::try_from(*rang).unwrap_or(-1), nom.as_str())
    });
    let survol = SurvolUi {
        rang,
        nom: nom.into(),
    };
    let panneaux = ui.global::<Panneaux>();
    match cote {
        Cote::Premier => panneaux.set_survol_1(survol),
        Cote::Second => panneaux.set_survol_2(survol),
    }
}

/// Change ce que Slint montre de la liste du panneau `cote`.
pub fn modifier_la_vue(ui: &FenetrePrincipale, cote: Cote, changer: impl FnOnce(&mut ListeUi)) {
    let mut vue = vue_de(ui, cote);
    changer(&mut vue);
    let panneaux = ui.global::<Panneaux>();
    match cote {
        Cote::Premier => panneaux.set_liste_1(vue),
        Cote::Second => panneaux.set_liste_2(vue),
    }
}
