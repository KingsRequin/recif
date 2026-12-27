//! De quoi écrire les lignes de la page, et ce que le clavier trouve dans chacune.

use recif_core::citation::abreges_d_un_chemin;
use recif_ui::{GesteDeReglage, LigneDeReglage, SorteDeLigne, ValeurDeReglage};
use slint::{Model, ModelRc, SharedString};

/// Au-delà, les valeurs d'un choix sont dans une liste.
const COTE_A_COTE_AU_PLUS: usize = 4;

pub(super) fn ligne(
    sorte: SorteDeLigne,
    cle: &str,
    picto: &str,
    libelle: impl Into<SharedString>,
) -> LigneDeReglage {
    LigneDeReglage {
        sorte,
        cle: cle.into(),
        picto: picto.into(),
        libelle: libelle.into(),
        ..LigneDeReglage::default()
    }
}

/// Ce qui réunit les lignes suivantes.
pub(super) fn titre(cle: &str, libelle: &str) -> LigneDeReglage {
    ligne(SorteDeLigne::Titre, cle, "", libelle)
}

pub(super) fn propos(cle: &str, texte: &str) -> LigneDeReglage {
    ligne(SorteDeLigne::Propos, cle, "", texte)
}

pub(super) fn bascule(cle: &str, picto: &str, libelle: &str, allume: bool) -> LigneDeReglage {
    LigneDeReglage {
        etat: if allume { "Allumé" } else { "Éteint" }.into(),
        allume,
        ..ligne(SorteDeLigne::Bascule, cle, picto, libelle)
    }
}

/// Une valeur parmi `valeurs`, celle du rang `choisie`.
pub(super) fn choix(
    cle: &str,
    picto: &str,
    libelle: &str,
    valeurs: &[&str],
    choisie: usize,
) -> LigneDeReglage {
    let valeurs = valeurs.iter().map(|valeur| ValeurDeReglage {
        libelle: (*valeur).into(),
        ..ValeurDeReglage::default()
    });
    LigneDeReglage {
        valeurs: valeurs.collect::<Vec<_>>().as_slice().into(),
        choisie: choisie as i32,
        ..ligne(SorteDeLigne::Choix, cle, picto, libelle)
    }
}

/// Des gestes, leur libellé puis leur pictogramme (dans un élément).
pub(super) fn gestes(gestes: &[(&str, &str)]) -> ModelRc<GesteDeReglage> {
    let gestes = gestes.iter().map(|(libelle, picto)| GesteDeReglage {
        libelle: (*libelle).into(),
        picto: (*picto).into(),
        ..GesteDeReglage::default()
    });
    gestes.collect::<Vec<_>>().as_slice().into()
}

/// Les formes d'un chemin, coupé au milieu faute de place.
pub(super) fn chemin(chemin: &str) -> ModelRc<SharedString> {
    let formes = abreges_d_un_chemin(chemin).into_iter();
    let formes: Vec<SharedString> = formes.map(Into::into).collect();
    formes.as_slice().into()
}

/// Ses valeurs sont dans une liste : trop nombreuses, ou à côté des gestes d'un élément.
pub(super) fn est_en_liste(ligne: &LigneDeReglage) -> bool {
    let valeurs = ligne.valeurs.row_count();
    match ligne.sorte {
        SorteDeLigne::Choix => valeurs > COTE_A_COTE_AU_PLUS,
        SorteDeLigne::Element => valeurs > 0,
        _ => false,
    }
}

/// Ce que ← et → trouvent dans une ligne, dans l'ordre où elle le montre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Endroit {
    /// La ligne entière est son bouton.
    Entiere,
    /// Des valeurs côte à côte.
    Valeurs,
    Geste(usize),
    Liste,
    /// Le retour à l'origine.
    Remise,
}

/// Vide : rien ne s'y joint (un titre sans bouton).
pub(super) fn endroits(ligne: &LigneDeReglage) -> Vec<Endroit> {
    let mut endroits = Vec::new();
    if matches!(ligne.sorte, SorteDeLigne::Bascule | SorteDeLigne::Touche) {
        endroits.push(Endroit::Entiere);
    }
    endroits.extend((0..ligne.gestes.row_count()).map(Endroit::Geste));
    match ligne.sorte {
        SorteDeLigne::Choix if !ligne.en_liste => endroits.push(Endroit::Valeurs),
        _ if ligne.en_liste => endroits.push(Endroit::Liste),
        _ => {}
    }
    // ← et → y changent la valeur : c'est Suppr qui la remet.
    if ligne.change && ligne.sorte != SorteDeLigne::Choix {
        endroits.push(Endroit::Remise);
    }
    endroits
}
