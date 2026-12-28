//! Les avis gardés : celui d'une copie où il manque quelque chose reste, dans chaque fenêtre, jusqu'à ce que l'utilisateur le ferme.
//! Il s'apprête peut-être à effacer les originaux ; ceux d'un F8, son bouton le propose tant qu'il en reste (R2212).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use recif_core::distant::LieuDistant;
use recif_core::format::nombre;
use recif_core::historique::Lieu;
use recif_ui::{AvisGardeUi, Panneaux};
use slint::ComponentHandle;

use super::{destinataire, fenetres_montrees};
use crate::actions::chantier::{AvisDeManque, Originaux};
use crate::ailleurs::ouverts;
use crate::barre_bas;
use crate::liaison::{Liaison, a_chaque_fenetre, agir};

const RESTES: &str = "Des fichiers ouverts d'ailleurs sont restés sur ce PC, et Récif ne sait pas s'ils sont renvoyés.";

#[derive(Default)]
struct Gardes {
    /// Le rang du dernier venu ; le premier a le rang 1.
    dernier: i32,
    /// Du plus ancien au plus récent, qui se montre.
    avis: Vec<(i32, Rc<AvisDeManque>)>,
}

thread_local! {
    static GARDES: RefCell<Gardes> = RefCell::default();
}

/// Celui qui se montre.
pub(in crate::liaison) fn montre() -> Option<Rc<AvisDeManque>> {
    GARDES.with_borrow(|gardes| gardes.avis.last().map(|(_, avis)| Rc::clone(avis)))
}

/// Les originaux que propose d'effacer celui de ce `rang`.
pub(in crate::liaison) fn originaux(rang: i32) -> Option<Originaux> {
    GARDES.with_borrow(|gardes| {
        let sien = gardes.avis.iter().find(|(le_sien, _)| *le_sien == rang);
        sien.and_then(|(_, avis)| avis.originaux().cloned())
    })
}

/// Le dossier que propose de montrer celui de ce `rang`.
fn dossier(rang: i32) -> Option<PathBuf> {
    GARDES.with_borrow(|gardes| {
        let sien = gardes.avis.iter().find(|(le_sien, _)| *le_sien == rang);
        sien.and_then(|(_, avis)| avis.dossier.clone())
    })
}

/// La copie que propose de renvoyer celui de ce `rang`.
fn copie(rang: i32) -> Option<u64> {
    GARDES.with_borrow(|gardes| {
        let sien = gardes.avis.iter().find(|(le_sien, _)| *le_sien == rang);
        sien.and_then(|(_, avis)| avis.copie)
    })
}

/// Garde `manque`, et le montre partout ; l'avis passager de la fenêtre qui a fait le geste s'en va.
pub fn garder(fenetre: u64, manque: AvisDeManque) {
    let texte = manque.dit();
    GARDES.with_borrow_mut(|gardes| {
        gardes.dernier += 1;
        gardes.avis.push((gardes.dernier, Rc::new(manque)));
    });
    let sienne = destinataire(fenetre, &fenetres_montrees());
    a_chaque_fenetre(move |liaison| {
        liaison.montrer_l_avis_garde();
        if sienne != Some(liaison.numero) {
            return;
        }
        if liaison.apercu.en_grand() {
            // Elle couvre sa ligne : il se dit aussi en tête.
            liaison.dire(texte.clone());
        } else {
            liaison.laisser_partir_l_avis();
        }
    });
}

/// Propose de renvoyer la copie ouverte `numero`, par un seul avis, à sa place s'il y est déjà. Aucun geste ne vient de le demander :
/// l'avis passager de la fenêtre reste.
pub fn proposer_le_renvoi(numero: u64, texte: String) {
    let avis = Rc::new(AvisDeManque {
        copie: Some(numero),
        ..AvisDeManque::simple(texte)
    });
    GARDES.with_borrow_mut(|gardes| {
        let sien = |(_, avis): &&mut (i32, Rc<AvisDeManque>)| avis.copie == Some(numero);
        if let Some((_, place)) = gardes.avis.iter_mut().find(sien) {
            *place = avis;
            return;
        }
        gardes.dernier += 1;
        gardes.avis.push((gardes.dernier, avis));
    });
    a_chaque_fenetre(|liaison| liaison.montrer_l_avis_garde());
}

/// Il reste dans `dossier` des fichiers ouverts d'ailleurs que Récif ne suit plus.
pub fn dire_les_restes(dossier: PathBuf) {
    let avis = AvisDeManque {
        dossier: Some(dossier),
        ..AvisDeManque::simple(RESTES.to_owned())
    };
    GARDES.with_borrow_mut(|gardes| {
        gardes.dernier += 1;
        gardes.avis.push((gardes.dernier, Rc::new(avis)));
    });
    a_chaque_fenetre(|liaison| liaison.montrer_l_avis_garde());
}

/// Il n'y a plus rien à renvoyer de la copie `numero`, ou c'est en route.
pub fn retirer_le_renvoi(numero: u64) {
    let avant = GARDES.with_borrow(|gardes| gardes.avis.len());
    GARDES.with_borrow_mut(|gardes| gardes.avis.retain(|(_, avis)| avis.copie != Some(numero)));
    if GARDES.with_borrow(|gardes| gardes.avis.len()) != avant {
        a_chaque_fenetre(|liaison| liaison.montrer_l_avis_garde());
    }
}

/// Renvoie la copie `numero` depuis une fenêtre montrée ; faux s'il n'y en a pas.
pub fn renvoyer_sans_clic(numero: u64) -> bool {
    let fenetre = fenetres_montrees().first().copied();
    if let Some(fenetre) = fenetre {
        agir(fenetre, move |liaison| liaison.renvoyer_la_copie(numero));
    }
    fenetre.is_some()
}

/// L'utilisateur a fermé celui de ce `rang` : il s'en va de chaque fenêtre. Un autre a pu prendre sa place à l'écran entre-temps :
/// il reste.
pub(in crate::liaison) fn fermer(rang: i32) {
    if let Some(numero) = copie(rang) {
        ouverts::ecarter(numero);
    }
    GARDES.with_borrow_mut(|gardes| gardes.avis.retain(|(le_sien, _)| *le_sien != rang));
    a_chaque_fenetre(|liaison| liaison.montrer_l_avis_garde());
}

/// `partis` ont quitté leur hôte : ils ne se proposent plus, et l'avis dont c'était le seul objet s'en va.
pub(in crate::liaison) fn suivre_les_partis(partis: &[LieuDistant]) {
    if partis.is_empty() {
        return;
    }
    GARDES.with_borrow_mut(|gardes| {
        (gardes.avis).retain_mut(|(_, avis)| Rc::make_mut(avis).suivre_les_partis(partis));
    });
    a_chaque_fenetre(|liaison| liaison.montrer_l_avis_garde());
}

impl Liaison {
    /// Le premier bouton de l'avis gardé de ce `rang`.
    pub(in crate::liaison) fn agir_sur_l_avis_garde(&mut self, rang: i32) {
        if let Some(numero) = copie(rang) {
            if ouverts::locale_seulement(numero) {
                self.montrer_la_copie(numero);
            } else {
                self.renvoyer_la_copie(numero);
            }
        } else if let Some(dossier) = dossier(rang) {
            self.ouvrir_le_lieu(Lieu::sur(dossier), true);
        } else {
            self.proposer_les_originaux(rang);
        }
    }

    /// Met à jour la ligne de l'avis gardé.
    pub(crate) fn montrer_l_avis_garde(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let montre = GARDES.with_borrow(|gardes| {
            let (rang, avis) = gardes.avis.last()?;
            let locale = avis.copie.is_some_and(ouverts::locale_seulement);
            Some(AvisGardeUi {
                rang: *rang,
                avis: barre_bas::citation(&avis.dit()),
                second: match avis.copie {
                    Some(_) if locale => "",
                    Some(_) => "Montrer la copie",
                    None if avis.manquants.is_empty() => "",
                    None => "Détails",
                }
                .into(),
                geste: match (avis.copie, avis.originaux()) {
                    (Some(_), _) if locale => "Montrer la copie".to_owned(),
                    (Some(_), _) => "Renvoyer".to_owned(),
                    (None, None) if avis.dossier.is_some() => "Montrer".to_owned(),
                    (None, None) => String::new(),
                    (None, Some(originaux)) => match originaux.noms.len() {
                        1 => "Supprimer l'original…".to_owned(),
                        n => format!("Supprimer les {} originaux…", nombre(n as u64)),
                    },
                }
                .into(),
            })
        });
        ui.global::<Panneaux>()
            .set_avis_garde(montre.unwrap_or_default());
    }
}
