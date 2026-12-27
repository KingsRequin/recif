//! La note de la recherche quand Everything ne répond pas, et son bouton : le lancer, ou aller le chercher.

use recif_core::disposition::Cote;
use recif_ui::{FenetrePrincipale, NoteUi, Panneaux};
use slint::ComponentHandle;

use super::Liaison;
use super::avis::avis_d_un_lancement;
use crate::exterieur::Programme;
use crate::ouvriers::recherche::Sans;
use crate::panneau::{Panneau, Resultats};

/// Où se trouve Everything, pour qui ne l'a pas.
const SITE_D_EVERYTHING: &str = "https://www.voidtools.com/fr-fr/";

/// Ce que la recherche du panneau dit d'Everything ; rien quand il répond.
pub(super) fn note_de(panneau: &Panneau) -> NoteUi {
    let Some((resultats, sans)) = (panneau.resultats()).and_then(|r| Some((r, r.sans()?))) else {
        return NoteUi::default();
    };
    NoteUi {
        texte: texte(sans, resultats.partout()).into(),
        bouton: bouton(sans).into(),
        lance: Resultats::lancement(resultats),
    }
}

/// Ce que l'utilisateur y peut ; rien s'il n'y peut rien.
fn bouton(sans: Sans) -> &'static str {
    match sans {
        Sans::Arrete { installe: true } => "Lancer Everything",
        Sans::Arrete { installe: false } => "Site d'Everything",
        _ => "",
    }
}

fn texte(sans: Sans, partout: bool) -> String {
    let pourquoi = match sans {
        // Il arrive : rien à ajouter.
        Sans::EnChargement => return "Everything prépare son index…".to_owned(),
        Sans::Arrete { installe: true } => "Everything est arrêté",
        Sans::Arrete { installe: false } => "Everything n'est pas installé",
        Sans::HorsIndex => "Ce disque n'est pas dans Everything",
        Sans::Muet => "Everything ne répond pas",
        Sans::DossierInconnu => "Everything ne connaît pas ce dossier",
    };
    // « Partout » ne parcourt rien.
    let suite = if partout { "impossible" } else { "plus lente" };
    format!("{pourquoi} : recherche {suite}")
}

pub(super) fn montrer_la_note(ui: &FenetrePrincipale, cote: Cote, note: NoteUi) {
    let panneaux = ui.global::<Panneaux>();
    match cote {
        Cote::Premier => panneaux.set_note_1(note),
        Cote::Second => panneaux.set_note_2(note),
    }
}

impl Liaison {
    /// Le bouton de la note : lance Everything, ou montre son site s'il n'est pas installé. Un échec se dit dans la
    /// barre d'état.
    pub(super) fn lancer_everything(&mut self) {
        let sans = self.nav.panneau().resultats().and_then(Resultats::sans);
        if sans == Some(Sans::Arrete { installe: false }) {
            return self.lancer_programme(Programme::Adresse(SITE_D_EVERYTHING.into()));
        }
        let numero = self.numero;
        self.affiner_la_recherche(|panneau| {
            panneau.lancer_everything(avis_d_un_lancement(numero));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_note_dit_pourquoi_et_ce_que_ca_change() {
        let arrete = Sans::Arrete { installe: true };
        let absent = Sans::Arrete { installe: false };
        let notes = [
            (arrete, "Everything est arrêté : recherche plus lente"),
            (
                absent,
                "Everything n'est pas installé : recherche plus lente",
            ),
            (
                Sans::HorsIndex,
                "Ce disque n'est pas dans Everything : recherche plus lente",
            ),
            (Sans::EnChargement, "Everything prépare son index…"),
            (
                Sans::Muet,
                "Everything ne répond pas : recherche plus lente",
            ),
        ];
        for (sans, attendue) in notes {
            assert_eq!(texte(sans, false), attendue);
        }
        assert_eq!(
            [arrete, absent, Sans::Muet].map(bouton),
            ["Lancer Everything", "Site d'Everything", ""]
        );
        let partout = "Everything est arrêté : recherche impossible";
        assert_eq!(texte(arrete, true), partout);
        assert_eq!(
            texte(Sans::EnChargement, true),
            "Everything prépare son index…"
        );
    }
}
