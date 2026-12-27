//! La vue à plat, dans la fenêtre : la bascule de son option, et ce que les opérations disent par leurs
//! chemins, rapporté aux noms d'une liste où deux sous-dossiers peuvent avoir chacun son « note.txt ».

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Instant;

use recif_core::disposition::Cote;
use recif_core::distant::LieuDistant;
use recif_core::distant::noms::en_liste;
use recif_core::entree::sous_dossier;

use super::Liaison;

impl Liaison {
    /// L'option « Vue à plat » : l'onglet actif s'y met, ou en sort.
    pub(super) fn basculer_la_vue_a_plat(&mut self) {
        self.regler_l_affichage(self.nav.actif(), |panneau| {
            panneau.mettre_a_plat(!panneau.a_plat());
        });
    }

    /// Choisit les éléments `chemins` à leur arrivée dans un seul panneau, l'actif s'il montre leur
    /// dossier, sinon celui d'en face (R611 ; l'utilisateur a pu aller ailleurs entre-temps), sauf
    /// s'il y a choisi lui-même depuis `lancee`. Une vue à plat qui les montre dans un sous-dossier
    /// passe après le panneau qui montre ce dossier même. Seul l'actif ouvre le champ de renommage.
    pub(super) fn choisir_a_l_arrivee(
        &mut self,
        chemins: &[PathBuf],
        renommer: bool,
        lancee: Instant,
    ) {
        let actif = self.nav.actif();
        let cotes = [actif, actif.autre()];
        let noms_de = |cote: Cote| -> Vec<OsString> {
            (self.nav.rangee(cote))
                .map_or_else(Vec::new, |rangee| rangee.panneau().noms_ici(chemins))
        };
        let trouves = cotes.map(|cote| (cote, noms_de(cote)));
        let ici =
            |(_, noms): &&(Cote, Vec<OsString>)| noms.iter().any(|nom| sous_dossier(nom).is_none());
        let dessous = |(_, noms): &&(Cote, Vec<OsString>)| !noms.is_empty();
        let choix = (trouves.iter().find(ici)).or_else(|| trouves.iter().find(dessous));
        let Some((cote, noms)) = choix.cloned() else {
            return;
        };
        if let Some(rangee) = self.nav.rangee_mut(cote) {
            let panneau = rangee.panneau_mut();
            panneau.choisir_a_l_arrivee(noms, renommer && cote == actif, lancee);
        }
        if let Some(ui) = self.ui.upgrade() {
            self.montrer_liste(&ui, cote);
        }
    }

    /// Comme [`Self::choisir_a_l_arrivee`], ce qui est apparu dans un même dossier d'un hôte distant.
    pub(super) fn choisir_ailleurs(
        &mut self,
        lieux: &[LieuDistant],
        renommer: bool,
        lancee: Instant,
    ) {
        let Some(dossier) = lieux.first().and_then(LieuDistant::parent) else {
            return;
        };
        let actif = self.nav.actif();
        let y_est = |cote: &Cote| {
            let rangee = self.nav.rangee(*cote);
            rangee.is_some_and(|r| r.panneau().lieu_distant() == Some(&dossier))
        };
        let Some(cote) = [actif, actif.autre()].into_iter().find(y_est) else {
            return;
        };
        let noms = lieux.iter().filter_map(|lieu| lieu.chemin.nom());
        let noms = noms.map(|nom| en_liste(&nom)).collect();
        if let Some(rangee) = self.nav.rangee_mut(cote) {
            let panneau = rangee.panneau_mut();
            panneau.choisir_a_l_arrivee(noms, renommer && cote == actif, lancee);
        }
    }
}
