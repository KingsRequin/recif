//! Ce qui revient des ouvriers de l'aperçu, côté liaison : ses lectures et les images de Windows.

use crate::apercu::ReponseApercu;
use crate::exterieur::{self, Exterieur};
use crate::journal;
use crate::liaison::Liaison;
use crate::pixels::ImagePrete;

impl Liaison {
    /// Une lecture de l'aperçu est revenue : notée au journal, puis montrée si elle est encore
    /// voulue.
    pub(in crate::liaison) fn recevoir_apercu(&mut self, reponse: ReponseApercu) {
        let reelle = exterieur::avec(|e| matches!(e, Exterieur::Reel));
        if let Some(ligne) = reponse.ligne_du_journal(reelle) {
            journal::info(ligne);
        }
        if self.apercu.recevoir(reponse) {
            self.peindre_l_apercu();
        }
        self.verifier_les_attendus();
    }

    /// Une image de Windows pour l'aperçu est revenue.
    pub(in crate::liaison) fn recevoir_l_image(&mut self, prete: ImagePrete) {
        if self.apercu.recevoir_image(prete) {
            self.peindre_l_apercu();
        }
    }
}
