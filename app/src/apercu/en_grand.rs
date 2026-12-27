//! La vue en grand (R286), côté pilote : le contenu s'y lit et s'y pose à la taille de la
//! fenêtre, connue d'avance comme celle de la carte (R332). Passer d'une vue à l'autre change le
//! cadre : une relecture, et une seule, si la taille du décodage change ; l'image montrée reste
//! en attendant, à ses pixels (R380).

use recif_core::apercu::cadrage::Vue;

use super::Apercu;

impl Apercu {
    /// Vrai si la vue en grand est ouverte.
    pub fn en_grand(&self) -> bool {
        self.etat.en_grand
    }

    /// La vue en grand s'ouvre sur le sujet montré.
    pub fn ouvrir_en_grand(&mut self) {
        self.passer_en_grand(true);
    }

    /// Le panneau reprend le sujet montré, qu'il se voie ou non : la liaison dit d'abord à
    /// l'aperçu s'il ne se voit plus ([`Apercu::voir`]), pour ne rien relire.
    pub fn fermer_en_grand(&mut self) {
        self.passer_en_grand(false);
    }

    /// Chaque vue s'ouvre à l'ajusté : un zoom n'a de sens que dans son cadre. Sa zone, Slint
    /// l'annonce une fois posée ; d'ici là, le contenu se centre dans son cadre.
    fn passer_en_grand(&mut self, oui: bool) {
        if self.etat.en_grand == oui {
            return;
        }
        self.etat.en_grand = oui;
        self.etat.zone = (0.0, 0.0);
        self.etat.vue_image = Vue::default();
        self.etat.region = None;
        self.etat.modele.changer_de_vue();
        if self.a_relire_pour_le_cadre() {
            self.demander();
        }
        self.suivre_la_vue();
        self.poser_les_pages();
        self.suivre_le_modele();
        self.suivre_les_illustrations();
    }
}
