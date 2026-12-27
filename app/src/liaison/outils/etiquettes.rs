//! Les étiquettes de couleur : leur sous-menu, et ce qu'elles changent à l'écran (R1718 à R1722).

use std::path::PathBuf;

use recif_core::disposition::Cote;
use recif_core::etiquettes::{Cible, Couleur, Retrait};
use recif_core::format::elements;
use recif_sys::etiquettes::cible_de;
use recif_ui::{EtiquetteDuMenu, EtiquettesDuMenu, FenetrePrincipale};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::actions::chantier::{Suite, agir_au_chantier};
use crate::actions::{Action, Contexte};
use crate::etiquettes::{self, PAS_ENCORE_LUES, PasEncoreLues, Recherche};
use crate::incidents::{signaler, sur_la_boucle};
use crate::liaison::actions::rafraichir_les_actions;
use crate::liaison::avis::GesteDit;
use crate::liaison::{Liaison, a_chaque_fenetre, agir};
use crate::liste::EtiquetteDuChoix;
use crate::ouvriers;

mod bandes;

const UN_ELEMENT: &str = "Choisis d'abord un élément";
const DISPARUS: &str =
    "Rien à étiqueter : ces éléments ne sont plus là, ou ne se laissent pas lire.";
/// Ce que dit le sous-menu à la place d'une couleur : ôter l'étiquette.
const AUCUNE: &str = "Aucune";
/// Ce que coche le sous-menu quand les éléments choisis n'ont pas tous la même étiquette, ou qu'elle se cherche
/// encore.
const SANS_COCHE: i32 = -1;
const DEJA_CHANGEES: &str = "Rien à annuler : ces étiquettes ont changé depuis.";

/// Ce que l'outil retient d'une fenêtre.
#[derive(Default)]
pub(in crate::liaison) struct Etat {
    /// Combien de gestes attendent que leurs éléments se lisent.
    en_lecture: usize,
    /// Où en sont les couleurs de chaque panneau.
    suivis: [bandes::Suivi; 2],
}

pub(super) fn refus(c: &Contexte) -> Option<&'static str> {
    (c.choisis == 0).then_some(UN_ELEMENT)
}

/// Remplit le sous-menu (`EtiquettesDuMenu`), à l'ouverture du menu puis à chaque changement.
pub(in crate::liaison) fn remplir_le_menu(liaison: &Liaison) {
    let (Some(ui), Some(vue)) = (liaison.ui.upgrade(), liaison.vue(liaison.nav.actif())) else {
        return;
    };
    let menu = ui.global::<EtiquettesDuMenu>();
    if menu.get_etiquettes().row_count() == 0 {
        let ligne = |numero, nom: &str| EtiquetteDuMenu {
            numero,
            nom: nom.into(),
        };
        let couleurs = Couleur::TOUS.iter().map(|c| ligne(c.numero(), c.libelle()));
        let lignes: Vec<_> = couleurs.chain([ligne(0, AUCUNE)]).collect();
        menu.set_etiquettes(ModelRc::new(VecModel::from(lignes)));
    }
    let cherche = liaison.outils.etiquettes.suivis[liaison.nav.actif().rang()].cherche();
    let contenu = liaison.nav.panneau().contenu();
    menu.set_cochee(match vue.liste.etiquette_du_choix(&contenu.selection) {
        EtiquetteDuChoix::Commune(Some(couleur)) => couleur.numero(),
        // Une couleur qui se cherche encore n'est pas « Aucune ».
        EtiquetteDuChoix::Commune(None) if !cherche => 0,
        EtiquetteDuChoix::Commune(None) | EtiquetteDuChoix::Melange => SANS_COCHE,
    });
}

/// Donne aux éléments choisis l'étiquette de ce `numero` (`Couleur::numero`), ou ôte la leur s'il n'est celui d'aucune.
/// Un ouvrier les lit d'abord.
fn etiqueter_le_choix(liaison: &mut Liaison, numero: i32) {
    if !liaison.peut_agir(Action::Etiqueter) {
        return;
    }
    let couleur = Couleur::du_numero(numero);
    let chemins = liaison.chemins_choisis();
    let fenetre = liaison.numero;
    let remplaces = etiquettes::chercher_parmi(chemins.clone());
    let lire = move || {
        let cibles = lire_les_cibles(chemins);
        let remplaces = remplaces.and_then(Recherche::lire);
        sur_la_boucle(
            || "les étiquettes à poser",
            move || {
                agir(fenetre, move |liaison| {
                    liaison.outils.etiquettes.en_lecture -= 1;
                    if let Some(releve) = remplaces {
                        etiquettes::rattacher(&releve);
                    }
                    poser(liaison, &cibles, couleur);
                });
            },
        );
    };
    match ouvriers::lancer("recif-etiquettes", lire) {
        Ok(()) => liaison.outils.etiquettes.en_lecture += 1,
        Err(e) => {
            signaler(format_args!(
                "Aucune étiquette posée, leur ouvrier n'a pas pu naître : {e}"
            ));
            liaison.dire(DISPARUS.to_owned());
        }
    }
}

fn lire_les_cibles(chemins: Vec<PathBuf>) -> Vec<Cible> {
    let lues = chemins.iter().filter_map(|chemin| cible_de(chemin).ok());
    lues.collect()
}

/// Pose les étiquettes, que Ctrl+Z et l'« Annuler » de l'avis rendront.
fn poser(liaison: &mut Liaison, cibles: &[Cible], couleur: Option<Couleur>) {
    if cibles.is_empty() {
        return liaison.dire(DISPARUS.to_owned());
    }
    let Ok(retrait) = etiquettes::poser(cibles, couleur) else {
        return liaison.dire(PAS_ENCORE_LUES.to_owned());
    };
    if retrait.combien() == 0 {
        return;
    }
    let note = retrait.clone();
    agir_au_chantier(move |c| {
        c.noter_sur_les_etiquettes(note);
        Vec::new()
    });
    let combien = elements(retrait.combien());
    let mut avis = match couleur {
        Some(couleur) => format!(
            "Étiquette « {} » posée sur {combien}.",
            couleur.libelle().to_lowercase()
        ),
        None => format!("Étiquette ôtée de {combien}."),
    };
    if let Some(texte) = etiquettes::non_retenu() {
        avis = format!("{avis} {texte}");
    }
    liaison.dire(avis);
    liaison.offrir_un_bouton(GesteDit::Etiquettes(retrait));
    rafraichir_les_actions();
}

/// Ctrl+Z, ou « Annuler » dans l'avis, rend ce qu'un geste a changé. Tant que les étiquettes ne se changent pas, il
/// revient au journal, à son `rang`.
pub(in crate::liaison) fn defaire(fenetre: u64, rang: u64, retrait: Retrait) {
    let rendu = etiquettes::rendre(&retrait);
    if rendu.is_ok() {
        let geste = GesteDit::Etiquettes(retrait.clone());
        a_chaque_fenetre(move |liaison| {
            let avis = liaison.avis.as_ref();
            if avis.is_some_and(|avis| avis.geste.as_ref() == Some(&geste)) {
                liaison.oublier_l_avis();
            }
        });
    }
    let avis = match rendu {
        Ok(true) => etiquettes::non_retenu(),
        Ok(false) => Some(DEJA_CHANGEES),
        Err(PasEncoreLues) => {
            agir_au_chantier(move |c| {
                c.rendre_aux_etiquettes(rang, retrait);
                Vec::new()
            });
            Some(PAS_ENCORE_LUES)
        }
    };
    if let Some(texte) = avis {
        let texte = texte.to_owned();
        agir_au_chantier(move |_| vec![Suite::Avis { fenetre, texte }]);
    }
    rafraichir_les_actions();
}

/// La liste de ce côté, actif ou non, ou ce qui y est choisi, a pu changer.
pub(super) fn suivre(liaison: &mut Liaison, cote: Cote) {
    liaison.suivre_les_etiquettes(cote);
}

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let menu = ui.global::<EtiquettesDuMenu>();
    menu.on_choisir(move |couleur| {
        agir(numero, move |liaison| {
            liaison.fermer_menu_actions();
            etiqueter_le_choix(liaison, couleur);
        });
    });
    etiquettes::prevenir_par(|| a_chaque_fenetre(Liaison::des_etiquettes_ont_change));
}

/// Ce que l'outil attend encore d'un ouvrier.
pub(super) fn attente(liaison: &Liaison) -> Option<&'static str> {
    let etat = &liaison.outils.etiquettes;
    if etat.en_lecture > 0 {
        return Some("lecture des éléments à étiqueter");
    }
    cherche(liaison).then_some("recherche des étiquettes")
}

/// Une recherche est partie dans le premier panneau, là où il est.
#[cfg(test)]
pub(in crate::liaison) fn a_cherche(liaison: &Liaison) -> bool {
    liaison.outils.etiquettes.suivis[0].est_partie()
}

/// Les couleurs d'un panneau se cherchent.
pub(in crate::liaison) fn cherche(liaison: &Liaison) -> bool {
    let suivis = &liaison.outils.etiquettes.suivis;
    suivis.iter().any(bandes::Suivi::cherche)
}
