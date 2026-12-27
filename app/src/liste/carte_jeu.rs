//! Ce que la carte d'un jeu dit de plus qu'une fiche (`carte-jeu.slint`).

use recif_core::pages::JeuMontre;
use recif_ui::JeuUi;

use crate::contenu::{EtatDeFiche, Fiche};

/// `None` hors de la page Jeux.
pub fn carte_du_jeu(fiche: &Fiche) -> Option<JeuUi> {
    let jeu = fiche.jeu.as_deref()?;
    let magasin = jeu.releve.as_ref().map(|releve| releve.jeu.source.nom());
    Some(JeuUi {
        magasin: magasin.unwrap_or("Ajouté à la main").into(),
        note: note(fiche.etat, jeu).into(),
        muet: fiche.etat == EtatDeFiche::EnAttente,
        masque: jeu.reglages.masque,
        present: fiche.etat == EtatDeFiche::Presente,
        a_lancer: jeu.a_lancer().is_some(),
        sauvegardes: jeu.reglages.sauvegardes.is_some(),
    })
}

/// Une seule chose à la fois, la plus grave d'abord.
fn note(etat: EtatDeFiche, jeu: &JeuMontre) -> &'static str {
    let a_mettre_a_jour = (jeu.releve.as_ref()).is_some_and(|releve| releve.jeu.a_mettre_a_jour);
    if jeu.reglages.masque {
        "Masqué"
    } else if !etat.dit().is_empty() {
        etat.dit()
    } else if a_mettre_a_jour {
        "Mise à jour en attente"
    } else {
        ""
    }
}
