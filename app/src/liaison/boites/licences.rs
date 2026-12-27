//! La boîte des licences (`app/ui/boite-licences.slint`), ouverte depuis « À propos », qui revient quand elle se ferme.

use std::any::Any;
use std::rc::Rc;

use recif_ui::{FenetrePrincipale, GenreBoite, LicencesUi, LigneDeLicence};
use slint::{ComponentHandle, Model, ModelRc, ModelTracker};

use super::outil::BoiteDOutil;
use crate::exterieur::{self, Programme};
use crate::liaison::{Liaison, agir};
use crate::licences::Lisible;

/// Ce que la plupart des textes cités demandent.
const COLONNES: usize = 80;

const COPIE: &str = "Texte copié.";

struct BoiteLicences {
    markdown: &'static str,
    colonnes: usize,
}

impl BoiteDOutil for BoiteLicences {
    fn fermer(self: Box<Self>, liaison: &mut Liaison) {
        // Près d'un mégaoctet : il part avec la boîte.
        if let Some(ui) = liaison.ui.upgrade() {
            ui.global::<LicencesUi>().set_lignes(ModelRc::default());
        }
    }

    fn suivre(&mut self, _: &mut Liaison) -> bool {
        true
    }
}

/// Ses lignes, faites quand elles se voient.
struct Lignes(Rc<Lisible>);

impl Model for Lignes {
    type Data = LigneDeLicence;

    fn row_count(&self) -> usize {
        self.0.nombre()
    }

    fn row_data(&self, rang: usize) -> Option<LigneDeLicence> {
        let (texte, titre) = self.0.ligne(rang)?;
        let place = self.0.adresse(rang).unwrap_or_default();
        Some(LigneDeLicence {
            texte: texte.into(),
            titre,
            retrait: texte[..place.start].chars().count() as i32,
            adresse: texte[place].into(),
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

impl Liaison {
    pub(in crate::liaison) fn lire_les_licences(&mut self, markdown: &'static str) {
        let boite = BoiteLicences {
            markdown,
            colonnes: COLONNES,
        };
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<LicencesUi>().set_message(Default::default());
        }
        if self.ouvrir_la_boite(GenreBoite::Licences, Box::new(boite)) {
            self.dans_la_boite(|boite: &mut BoiteLicences, liaison| {
                liaison.montrer_les_licences(boite);
                true
            });
        }
    }

    fn montrer_les_licences(&self, boite: &BoiteLicences) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let lisible = Lisible::nouveau(boite.markdown, boite.colonnes);
        let lignes = ModelRc::new(Lignes(Rc::new(lisible)));
        ui.global::<LicencesUi>().set_lignes(lignes);
    }

    /// Tel que le fichier est écrit, entier.
    fn copier_les_licences(&mut self) {
        let mut dit = String::new();
        self.dans_la_boite(|boite: &mut BoiteLicences, _| {
            let texte = boite.markdown.lines().collect::<Vec<_>>().join("\r\n");
            let copie = exterieur::avec(|e| e.copier_texte(texte.as_ref()));
            dit = copie.map_or_else(|e| e.to_string(), |()| COPIE.to_owned());
            true
        });
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<LicencesUi>().set_message(dit.into());
        }
    }

    /// La boîte n'a que tant de colonnes : une fenêtre étroite recoupe les lignes.
    fn couper_les_licences(&mut self, colonnes: usize) {
        self.dans_la_boite(|boite: &mut BoiteLicences, liaison| {
            if boite.colonnes != colonnes {
                boite.colonnes = colonnes;
                liaison.montrer_les_licences(boite);
            }
            true
        });
    }
}

pub(in crate::liaison) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let licences = ui.global::<LicencesUi>();
    licences.on_copier(move || agir(numero, Liaison::copier_les_licences));
    licences.on_ouvrir(move |adresse| {
        agir(numero, move |liaison| {
            liaison.lancer_programme(Programme::Adresse(adresse.into()));
        });
    });
    licences.on_couper(move |colonnes| {
        let colonnes = usize::try_from(colonnes).unwrap_or_default().max(20);
        agir(numero, move |liaison| liaison.couper_les_licences(colonnes));
    });
}
