//! Ce qu'un panneau dit à celui d'en face : son dossier entier, à comparer, et s'ils montrent le
//! même ; ce qu'un envoi de l'un à l'autre aurait d'impossible.

use std::ffi::OsString;
use std::path::PathBuf;

use recif_core::chemin::memes_composants;
use recif_core::depot::{EffetsDepot, Refus, refus_du_depot};
use recif_core::entree::Entree;

use super::Panneau;
use crate::ailleurs::meme_hote::est_le_meme_lieu;

impl Panneau {
    /// Le nombre de dossiers ouverts par l'onglet : le même tant qu'il reste dans son dossier,
    /// relu ou renommé.
    pub fn ouvertures(&self) -> u64 {
        self.ouvertures
    }

    /// Change avec ce qui est lu du dossier, ni avec le tri ni avec la recherche.
    pub fn version_du_dossier(&self) -> u64 {
        self.version_du_dossier
    }

    /// Vrai si le dossier est lu en entier, sans erreur ni lecture en cours, et son partage répond.
    pub fn est_lu(&self) -> bool {
        !self.lit_encore() && self.erreur.is_none() && !self.perimee()
    }

    /// Vrai si l'on peut envoyer dans ce dossier : il a été lu, sans erreur. Une relecture en cours
    /// (il vient de changer) ne l'empêche pas ; un dossier que l'onglet ne retrouve plus, si. « Partout »
    /// n'en est pas un, ni un dossier dont le partage ne répond plus.
    pub fn peut_recevoir(&self) -> bool {
        // Une vue à plat se lit longtemps, d'un dossier que ses premiers fichiers prouvent lisible.
        let vide = !self.a_plat() || self.dans_le_dossier(<[_]>::is_empty);
        let premiere_lecture = (self.chargement.as_ref()).is_some_and(|c| !c.relecture && vide);
        let lu =
            self.erreur.is_none() && !self.perimee() && !premiere_lecture && !self.suivi.attend();
        lu && self.dossier().is_some() || self.peut_recevoir_ailleurs()
    }

    /// Vrai d'un lieu distant qui s'est lu, même si sa dernière relecture a échoué : la demande dira la panne.
    pub fn peut_recevoir_ailleurs(&self) -> bool {
        self.lieu_distant().is_some() && self.message_d_ailleurs().is_none()
    }

    /// Toutes les entrées du dossier, même celles que la recherche cache ; `None` tant qu'il n'est
    /// pas lu ([`Self::est_lu`]), et pour une page.
    pub fn dossier_entier(&self) -> Option<Vec<Entree>> {
        if self.lieu_distant().is_some() {
            return self.est_lu().then(|| self.tout_ailleurs())?;
        }
        let lu = self.est_lu() && self.dossier_de_l_onglet().is_some();
        lu.then(|| self.dans_le_dossier(<[Entree]>::to_vec))
    }

    /// Vrai si les deux panneaux montrent le même dossier, même écrit autrement (la casse, `\\?\`,
    /// une jonction, la lettre d'un partage) : Windows en a dit le chemin réel et l'identité à la
    /// surveillance. De deux lieux distants, ce qu'on sait de leurs hôtes le dit.
    pub fn meme_dossier_que(&self, autre: &Self) -> bool {
        if let (Some(ici), Some(la)) = (self.lieu_distant(), autre.lieu_distant()) {
            return est_le_meme_lieu(ici, la);
        }
        let montres = (self.dossier_de_l_onglet()).zip(autre.dossier_de_l_onglet());
        let reels = self.suivi.chemin_reel().zip(autre.suivi.chemin_reel());
        let identites = self.suivi.identite().zip(autre.suivi.identite());
        montres.is_some_and(|(a, b)| memes_composants(a, b))
            || reels.is_some_and(|(a, b)| memes_composants(a, b))
            || identites.is_some_and(|(a, b)| a == b)
    }

    /// Vrai si F7 et F8 peuvent envoyer d'ici au dossier d'`autre`, qui n'est pas le même (R617). Les
    /// résultats de « Partout » viennent d'ailleurs, comme les éléments d'une page.
    pub fn peut_envoyer_a(&self, autre: &Self) -> bool {
        let d_un_dossier = self.dossier().is_some() || self.lieu_distant().is_some();
        autre.peut_recevoir() && !(d_un_dossier && self.meme_dossier_que(autre))
    }

    /// Pourquoi les éléments `noms` ne peuvent pas aller dans le dossier d'`autre` : l'un d'eux le
    /// contient, sous les chemins montrés ou sous les chemins réels.
    pub fn refus_vers(&self, noms: &[OsString], autre: &Self, effet: EffetsDepot) -> Option<Refus> {
        let depuis = |dossier: &std::path::Path| -> Vec<PathBuf> {
            noms.iter().map(|nom| dossier.join(nom)).collect()
        };
        let ici = self.base_des_noms()?;
        refus_du_depot(&depuis(ici), autre.dossier_de_l_onglet()?, effet).or_else(|| {
            let ici = match self.dossier() {
                Some(_) => self.suivi.chemin_reel()?,
                // Leurs noms sont déjà des chemins entiers.
                None => ici,
            };
            refus_du_depot(&depuis(ici), autre.suivi.chemin_reel()?, effet)
        })
    }
}

#[cfg(test)]
mod tests;
