//! La boîte d'un avis gardé : tout ce qui manque à une copie, et pourquoi (`app/ui/boite-details.slint`).

use std::any::Any;
use std::rc::Rc;

use recif_core::citation::{couper_le_nom, sans_delimiteurs};
use recif_core::format::{accorder, elements};
use recif_ui::{Details, FenetrePrincipale, GenreBoite, LigneDeDetail};
use slint::{ComponentHandle, Model, ModelRc, ModelTracker};

use super::outil::BoiteDOutil;
use crate::actions::chantier::AvisDeManque;
use crate::exterieur;
use crate::liaison::avis::gardes;
use crate::liaison::{Liaison, agir};

const COPIEE: &str = "Liste copiée.";

/// Elle garde ce qu'elle montre, même si l'avis se ferme dans une autre fenêtre.
struct BoiteDetails(Rc<AvisDeManque>);

impl BoiteDOutil for BoiteDetails {
    fn fermer(self: Box<Self>, _: &mut Liaison) {}

    fn suivre(&mut self, _: &mut Liaison) -> bool {
        true
    }
}

/// Ses lignes, faites quand elles se voient : il peut y en avoir des dizaines de milliers.
struct Lignes(Rc<AvisDeManque>);

impl Model for Lignes {
    type Data = LigneDeDetail;

    fn row_count(&self) -> usize {
        self.0.manquants.len()
    }

    fn row_data(&self, rang: usize) -> Option<LigneDeDetail> {
        let manquant = self.0.manquants.get(rang)?;
        let (debut, fin) = couper_le_nom(&manquant.chemin);
        Some(LigneDeDetail {
            debut: debut.into(),
            fin: fin.into(),
            raison: manquant.raison_entiere().as_ref().into(),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        // Elles ne changent jamais.
        static JAMAIS: () = ();
        &JAMAIS
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Ce que la liste ne nomme pas ; vide si elle nomme tout.
fn autres(manque: &AvisDeManque) -> String {
    match manque.tus {
        0 => String::new(),
        n => format!(
            "Et {} de plus, que Récif n'a pas {}.",
            elements(n),
            accorder(n as u64, "retenu", "retenus")
        ),
    }
}

/// La même chose, à coller ailleurs.
fn en_texte(manque: &AvisDeManque) -> String {
    let mut lignes = vec![sans_delimiteurs(&manque.dit()), String::new()];
    let manquants = manque.manquants.iter();
    lignes.extend(manquants.map(|m| format!("{} : {}", m.chemin, m.raison_entiere())));
    lignes.extend(Some(autres(manque)).filter(|autres| !autres.is_empty()));
    lignes.join("\r\n")
}

impl Liaison {
    /// « Détails », à côté de l'avis gardé ; « Montrer la copie », si c'est celui d'une copie à renvoyer.
    pub(in crate::liaison) fn montrer_les_details(&mut self) {
        let Some(manque) = gardes::montre() else {
            return;
        };
        if let Some(numero) = manque.copie {
            return self.montrer_la_copie(numero);
        }
        let boite = Box::new(BoiteDetails(Rc::clone(&manque)));
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let details = ui.global::<Details>();
        details.set_avis(sans_delimiteurs(&manque.dit()).into());
        details.set_autres(autres(&manque).into());
        details.set_message(Default::default());
        details.set_lignes(ModelRc::new(Lignes(manque)));
        self.ouvrir_la_boite(GenreBoite::Details, boite);
    }

    fn copier_les_details(&mut self) {
        let mut dit = String::new();
        self.dans_la_boite(|boite: &mut BoiteDetails, _| {
            let copie = exterieur::avec(|e| e.copier_texte(en_texte(&boite.0).as_ref()));
            dit = copie.map_or_else(|e| e.to_string(), |()| COPIEE.to_owned());
            true
        });
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Details>().set_message(dit.into());
        }
    }
}

pub(in crate::liaison) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let details = ui.global::<Details>();
    details.on_copier(move || agir(numero, Liaison::copier_les_details));
}
