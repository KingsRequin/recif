//! Le dépôt dans une fenêtre (glisser-déposer entrant) : l'hôte de sa cible OLE
//! ([`recif_sys::depot::Hote`], `hote.rs`, branché sur la vraie fenêtre dans `reelle.rs`),
//! l'aspect de ce qu'il vise (dessin E, `zones.rs`), sa décision sans Slint (`decision.rs`) et
//! le menu d'un dépôt au bouton droit (`menu.rs`). Des fiches lâchées sur leur page changent son ordre
//! (`ordre.rs`) ; ce qui arrive sur une page s'y ajoute (`page.rs`).
//!
//! Chaque cible (les lignes de la liste, un segment du chemin, un onglet, un favori, une page, un disque)
//! annonce sa zone quand elle change ; au survol, l'hôte en fait la carte des cibles, trouve ce
//! qui est sous le pointeur et son dossier, puis l'effet ([`decision::decider`]). Des fichiers
//! (`CF_HDROP`) sont copiés ou déplacés par le chantier, après le retour du dépôt (derrière le
//! renommage que son geste a validé) ; le reste (une image d'un navigateur, une pièce jointe)
//! est confié à la cible du shell du dossier visé (R55).
//!
//! Rien n'y attend (R78) : la liste des fichiers se lit une fois, à l'entrée du glissé, et la
//! cible du shell se prépare une fois par dossier visé. La fenêtre se lit sans l'attendre :
//! occupée, le dépôt est refusé à ce point. L'aspect de la cible se pose par la boucle
//! d'événements.

use recif_core::depot::EffetsDepot;

mod ailleurs;
pub(crate) mod decision;
mod hote;
pub(super) mod menu;
pub(super) mod ordre;
mod page;
mod reelle;
mod zones;

pub(super) use ordre::Rangement;
pub(crate) use reelle::{Lache, essayer_un_glisse, finir_les_depots, hote, lacher};
#[cfg(test)]
pub(crate) use zones::refus_du_glisse;
pub(super) use zones::{Zone, ZonesDepot};

/// L'effet qu'une cible a annoncé à la fin d'un glisser, pour le journal.
pub(super) fn nom_de_l_effet(effet: EffetsDepot) -> String {
    match effet {
        EffetsDepot::AUCUN => "rien de déposé".into(),
        EffetsDepot::COPIE => "copie par la cible".into(),
        EffetsDepot::DEPLACEMENT => "déplacement par la cible".into(),
        EffetsDepot::LIEN => "lien par la cible".into(),
        EffetsDepot(autre) => format!("effet {autre:#x} annoncé par la cible"),
    }
}
