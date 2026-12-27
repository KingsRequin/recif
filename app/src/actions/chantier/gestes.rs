//! Les gestes que Ctrl+Z défait à leur place parmi les opérations, sans en être (ils ne touchent pas au disque), et
//! le renommage en lot.

use std::path::{Path, PathBuf};
use std::time::Instant;

use recif_core::annulation::{Entree, Inverse};
use recif_core::etiquettes::Retrait;
use recif_core::noms_suivis::Deplacements;
use recif_core::pages::GesteDePage;
use recif_sys::operations::Demande;

use super::{Chantier, Nature, Origine, Suite};

const AUTRE_CHOSE_DEPUIS: &str =
    "Autre chose a été fait depuis : Ctrl+Z défait d'abord le plus récent.";

impl Chantier {
    /// Renomme ces éléments ensemble, chaque couple étant `(avant, après)` en chemins complets : une seule opération,
    /// un seul Ctrl+Z. Deux peuvent échanger leurs noms (R1713).
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn renommer_en_lot(
        &mut self,
        origine: impl Into<Origine>,
        paires: Vec<(PathBuf, PathBuf)>,
    ) -> Vec<Suite> {
        if paires.is_empty() {
            return Vec::new();
        }
        let origine = origine.into();
        let demande = Demande::RenommerEnLot { paires };
        self.suivre(|chantier| {
            chantier.lancer(origine, demande, Nature::Renommage, Instant::now());
            Vec::new()
        })
    }

    /// Vrai si un renommage en lot en cours change le nom de `chemin`, ou d'un dossier qui le contient : d'ici à sa
    /// fin, ce qu'on y voit bouger n'est qu'une étape.
    pub fn un_lot_deplace(&self, chemin: &Path) -> bool {
        let en_cours = self.operations.iter().filter(|o| o.partie);
        let mut lots = en_cours.filter_map(|o| match &*o.demande {
            Demande::RenommerEnLot { paires }
            | Demande::Inverse(Inverse::RenommerEnLot { paires }) => Some(paires),
            _ => None,
        });
        lots.any(|paires| Deplacements::de(paires).concerne(chemin))
    }

    /// Le rang de ce que Ctrl+Z défera.
    #[cfg(test)]
    pub fn dernier_rang(&self) -> Option<u64> {
        self.journal.dernier_rang()
    }

    /// Vrai si l'opération de ce `rang` peut encore se défaire.
    pub fn peut_defaire(&self, rang: u64) -> bool {
        self.journal.contient(rang)
    }

    /// « Annuler », dans l'avis de l'opération de ce `rang` : Ctrl+Z, s'il défait bien celle-là ; rien si elle
    /// est déjà défaite.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn annuler_l_operation(&mut self, fenetre: u64, rang: u64) -> Vec<Suite> {
        if !self.peut_defaire(rang) {
            return Vec::new();
        }
        if self.occupe() || self.journal.est_la_derniere(rang) {
            return self.annuler(fenetre);
        }
        vec![Suite::Avis {
            fenetre,
            texte: AUTRE_CHOSE_DEPUIS.to_owned(),
        }]
    }

    /// Un geste fait sur une page, que Ctrl+Z défera à son tour. Il ne passe par aucune opération.
    pub fn noter_sur_la_page(&mut self, geste: GesteDePage) {
        let rang = self.numeroter();
        self.journal.noter_de_la_page(rang, geste);
    }

    /// Des étiquettes posées ou retirées, que Ctrl+Z rendra à leur tour, comme un geste fait sur une page.
    pub fn noter_sur_les_etiquettes(&mut self, retrait: Retrait) {
        let rang = self.numeroter();
        self.journal.rendre(rang, Entree::Etiquettes(retrait));
    }

    /// L'historique est effacé : aucun retrait n'y revient par Ctrl+Z.
    pub fn oublier_les_recents(&mut self) {
        let rang = self.numeroter();
        self.journal.oublier_les_recents(rang);
    }

    /// Le geste d'une [`Suite::DefaireSurLaPage`] n'a pas pu se défaire : il reprend son `rang`.
    pub fn rendre_a_la_page(&mut self, rang: u64, geste: GesteDePage) {
        self.journal.rendre(rang, Entree::Page(geste));
    }

    /// Celui d'une [`Suite::DefaireSurLesEtiquettes`], de même.
    pub fn rendre_aux_etiquettes(&mut self, rang: u64, retrait: Retrait) {
        self.journal.rendre(rang, Entree::Etiquettes(retrait));
    }

    /// Rend ce que `retrait` a retiré, et lui seul, s'il n'est pas déjà rendu.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn annuler_sur_les_etiquettes(&mut self, fenetre: u64, retrait: Retrait) -> Vec<Suite> {
        let rang = self.journal.retirer_des_etiquettes(&retrait);
        let suite = rang.map(|rang| Suite::DefaireSurLesEtiquettes {
            fenetre,
            rang,
            retrait,
        });
        suite.into_iter().collect()
    }

    /// Défait `geste`, et lui seul, s'il n'est pas déjà défait. Sans disque, il n'attend aucune opération.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn annuler_sur_la_page(&mut self, fenetre: u64, geste: GesteDePage) -> Vec<Suite> {
        let rang = self.journal.retirer_de_la_page(&geste);
        let suite = rang.map(|rang| Suite::DefaireSurLaPage {
            fenetre,
            rang,
            geste,
        });
        suite.into_iter().collect()
    }
}
