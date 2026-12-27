//! La page Jeux d'une fenêtre, par les vrais rappels : des jeux inventés, qu'aucun essai ne lance.

mod apercu;
mod boutons;
mod gestes;
mod lancer;
mod noms;
mod reglages;

use recif_ui::ActionUi;

use super::*;
use crate::exterieur::Programme;
use crate::liaison::essais::noms_des_fiches;

/// La page Jeux, dans la barre latérale.
const PAGE_JEUX: i32 = 1;

impl Essai {
    pub(super) fn dossier_du_jeu(&self, id: &str) -> PathBuf {
        self.banc.chemin(&format!(r"f\jeu {id}"))
    }

    /// Ces jeux sont sur ce PC, chacun dans son vrai dossier ; la prochaine recherche les trouvera.
    pub(super) fn installer(&self, ids: &[&str]) {
        let jeux: Vec<_> = (ids.iter())
            .map(|id| (*id, self.dossier_du_jeu(id)))
            .collect();
        for (_, dossier) in &jeux {
            fs::create_dir_all(dossier).unwrap();
        }
        self.fictif.jeux.installer(&jeux, Presence::Presente);
    }

    /// Le premier panneau sur la page Jeux : ces jeux trouvés, nommés « Phare » et leur numéro, et ces dossiers ajoutés
    /// à la main.
    fn aux_jeux(ids: &[&str], ajoutes: &[&str]) -> Self {
        let e = Self::neuf();
        e.installer(ids);
        let ajoutes: Vec<_> = (ajoutes.iter())
            .map(|nom| Element::nouveau(e.banc.chemin(nom), true))
            .collect();
        pages::changer(|p| p.ajouter(&IdPage::jeux(), ajoutes)).unwrap();
        e.choix_du_menu(PAGE_JEUX, ActionUi::OuvrirLaPage);
        e.oublier();
        e
    }

    fn montres(&self) -> Vec<String> {
        noms_des_fiches(self.numero)
    }

    /// Le dossier de chaque jeu qui serait parti.
    fn partis_vers(&self) -> Vec<PathBuf> {
        let partis = self.fictif.lances.take().into_iter();
        let dossier = |quoi| match quoi {
            Programme::Jeu(jeu) => jeu.dossier,
            autre => panic!("{autre:?}"),
        };
        partis.map(dossier).collect()
    }

    /// La première cellule montre un jeu.
    fn premiere_cellule_montree(&self) -> bool {
        let liste = self.ui.global::<Panneaux>().get_liste_1();
        slint::Model::row_data(&liste.cellules, 0).is_some_and(|c| c.montree)
    }

    /// Le libellé d'une action dans le menu ouvert, et si elle se choisit.
    fn au_menu(&self, action: ActionUi) -> Option<(String, bool)> {
        let lignes = self.ui.get_menu_actions();
        let sienne = slint::Model::iter(&lignes).find(|l| l.action == action && !l.separateur);
        sienne.map(|l| (l.libelle.into(), l.active))
    }
}

/// Un menu ouvert au clavier se cale sur la jaquette, même quand la première cellule, cachée, n'a plus de largeur.
#[test]
fn le_bord_des_jaquettes_ne_depend_pas_d_une_cellule_cachee() {
    let ids = Vec::from_iter((1..=40).map(|i| i.to_string()));
    let e = Essai::aux_jeux(&Vec::from_iter(ids.iter().map(String::as_str)), &[]);
    // Assez basse pour qu'une rangée parte avant que la suivante n'arrive.
    e.ui.window().set_size(PhysicalSize::new(1600, 840));
    e.tourner();
    let bord = || e.ui.invoke_vue_de_la_liste(UN).retrait_du_menu;
    let attendu = bord();
    assert!(attendu > 0.0 && e.premiere_cellule_montree());
    let mut cachee = false;
    for pas in 1..40 {
        e.ui.invoke_placer_liste(UN, pas as f32 * 40.0);
        e.tourner();
        cachee |= !e.premiere_cellule_montree();
        assert_eq!(bord(), attendu, "au pas {pas}");
    }
    assert!(cachee, "la première cellule s'est toujours montrée");
}
