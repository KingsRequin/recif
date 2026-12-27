//! Les raccourcis qui agissent de partout dans la fenêtre (`recif_core::raccourcis`), avant le champ ou le menu qui a le
//! clavier (R2867). Ceux de la liste passent par `clavier::touche`, après eux.

use recif_core::raccourcis::{Commande, Portee};
use recif_sys::clavier::touche_du_signe;
use recif_ui::{
    ApercuUi, CoteUi, FenetrePrincipale, GenreMenuUi, Panneaux, Raccourcis as Montres, ReglagesUi,
};
use slint::ComponentHandle;

use super::super::ailleurs::terminal::assistants_de;
use super::{Liaison, agir};
use crate::actions::Action;
use crate::clavier::Touche;
use crate::exterieur;
use crate::raccourcis::{self, Frappe, virtuelles};

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    poser(ui);
    let faible = ui.as_weak();
    ui.on_raccourci(move |texte, ctrl, maj, alt, champ, repetee| {
        let frappe = Frappe {
            texte: &texte,
            ctrl,
            maj,
            alt,
        };
        let portee = if champ {
            Portee::Partout
        } else {
            Portee::Liste
        };
        let commande = frappe.commande(&raccourcis::en_cours(), portee, touche_du_signe);
        let (Some(commande), Some(ui)) = (commande, faible.upgrade()) else {
            return false;
        };
        if !passe_avant(commande, champ, &ui) {
            return false;
        }
        // Tenue, elle reste prise, même sans effet.
        if !repetee || commande.se_repete() {
            faire(&ui, numero, commande);
        }
        true
    });
}

/// Les raccourcis que l'interface écrit elle-même (`app/ui/raccourcis.slint`), et ceux qu'un document Office rend.
fn poser(ui: &FenetrePrincipale) {
    exterieur::avec(|e| e.touches_de_l_apercu(virtuelles::de(Commande::Apercu)));
    let montres = ui.global::<Montres>();
    let texte = |commande| raccourcis::texte(commande).into();
    montres.set_nouvel_onglet(texte(Commande::NouvelOnglet));
    montres.set_fermer_onglet(texte(Commande::FermerOnglet));
    montres.set_taper_chemin(texte(Commande::TaperChemin));
    montres.set_rechercher(texte(Commande::Rechercher));
    montres.set_rechercher_partout(texte(Commande::RechercherPartout));
    montres.set_double_panneau(texte(Commande::DoublePanneau));
    montres.set_barre_laterale(texte(Commande::BarreLaterale));
    montres.set_apercu(texte(Commande::Apercu));
    montres.set_vue_details(texte(Commande::VueDetails));
    montres.set_vue_miniatures(texte(Commande::VueMiniatures));
    montres.set_vue_compacte(texte(Commande::VueCompacte));
    montres.set_reglages(texte(Commande::Reglages));
    montres.set_copier_en_face(texte(Commande::CopierEnFace));
    montres.set_deplacer_en_face(texte(Commande::DeplacerEnFace));
    montres.set_assistant_1(texte(Commande::Assistant1));
    montres.set_assistant_2(texte(Commande::Assistant2));
}

impl Liaison {
    /// Des raccourcis ont changé : tout ce qui les écrit les suit.
    pub(in crate::liaison) fn suivre_les_raccourcis(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            poser(&ui);
        }
        self.poser_les_reglages();
        self.montrer_les_panneaux();
    }
}

/// Vrai si elle passe avant le champ, le menu ou le texte de l'aperçu. « Actualiser » ne passe qu'avant un champ : rien
/// ne se relit sous un menu ouvert, et le texte de l'aperçu rend d'abord le clavier à la liste.
fn passe_avant(commande: Commande, champ: bool, ui: &FenetrePrincipale) -> bool {
    let menu = || ui.get_menu_ouvert() || ui.get_menu_genre() != GenreMenuUi::Aucun;
    match commande {
        Commande::Actualiser => champ && !menu(),
        _ => commande.portee() == Portee::Partout,
    }
}

/// Fait `commande` dans le panneau actif, comme le bouton qui la montre.
fn faire(ui: &FenetrePrincipale, numero: u64, commande: Commande) {
    let panneaux = ui.global::<Panneaux>();
    let cote = panneaux.get_actif();
    match commande {
        Commande::OngletSuivant => panneaux.invoke_onglet_suivant(cote),
        Commande::OngletPrecedent => panneaux.invoke_onglet_precedent(cote),
        Commande::NouvelOnglet => panneaux.invoke_nouvel_onglet(cote),
        Commande::RouvrirOnglet => panneaux.invoke_rouvrir_onglet(),
        Commande::FermerOnglet => {
            let onglets = match cote {
                CoteUi::Premier => panneaux.get_onglets_1(),
                CoteUi::Second => panneaux.get_onglets_2(),
            };
            panneaux.invoke_fermer_onglet(cote, onglets.actif);
        }
        Commande::TaperChemin => ui.invoke_taper_chemin(),
        Commande::Rechercher => panneaux.invoke_chercher(cote, false),
        Commande::RechercherPartout => panneaux.invoke_chercher(cote, true),
        Commande::BarreLaterale => ui.invoke_basculer_barre(),
        Commande::Apercu => ui.global::<ApercuUi>().invoke_basculer(),
        Commande::Reglages => ui.global::<ReglagesUi>().invoke_ouvrir(),
        Commande::Assistant1 | Commande::Assistant2 => {
            agir(numero, move |l| {
                if let Some(assistant) = assistants_de(l.nav.panneau()).par(commande) {
                    l.action(Action::d_un_assistant(assistant));
                }
            });
        }
        _ => {
            if let Some(touche) = Touche::de(commande) {
                agir(numero, move |l| l.touche(touche));
            }
        }
    }
}
