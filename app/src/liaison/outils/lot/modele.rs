//! La liste de la boîte : une ligne par élément du lot, faite quand elle se voit.

use std::cell::{Ref, RefCell};

use recif_ui::LigneDuLot;
use slint::{Model, ModelNotify, ModelTracker};

use super::prevision::Prevision;

#[derive(Default)]
pub struct ModeleDuLot {
    prevision: RefCell<Prevision>,
    notify: ModelNotify,
}

impl ModeleDuLot {
    pub fn prevision(&self) -> Ref<'_, Prevision> {
        self.prevision.borrow()
    }

    pub fn poser(&self, prevision: Prevision) {
        self.prevision.replace(prevision);
        self.notify.reset();
    }
}

impl Model for ModeleDuLot {
    type Data = LigneDuLot;

    fn row_count(&self) -> usize {
        self.prevision().combien()
    }

    fn row_data(&self, rang: usize) -> Option<LigneDuLot> {
        self.prevision().ligne(rang)
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}
