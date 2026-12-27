//! Les deux panneaux de la fenêtre, côté liaison : leur place et celle de l'aperçu (R603 à R606), à
//! côté de la barre latérale, dépliée ou en rail (R804, R805) ; le second qui s'ouvre et se referme
//! avec sa liste (R602, R613, R614), et celui qui est actif (R607 à R609).

use std::sync::Arc;

use recif_core::chrome::RectLogique;
use recif_core::disposition::{
    Arrangement, ChoixDeBarre, Cote, Demande, Disposition, MiseEnPage, mettre_en_page,
};
use recif_core::historique::Lieu;
use recif_sys::chrome::Sens;
use recif_ui::{
    AdresseUi, ComparaisonProfonde, EtatUi, FenetrePrincipale, ListeUi, OngletsUi, Panneaux, Rect,
};
use slint::ComponentHandle;

use super::vue::VuePanneau;
use super::{Liaison, Message, cote_ui};
use crate::navigation::decrit::Depart;
use crate::ouvriers::Retour;
use crate::panneau::Panneau;

/// Les onglets d'un panneau : son côté, s'il est l'actif, où ils sont et le rang du montré.
pub struct OngletsDuPanneau {
    pub cote: Cote,
    pub actif: bool,
    pub onglets: Vec<Lieu>,
    pub montre: usize,
}

/// Où sont les panneaux de la fenêtre, et ce qu'il faut pour en faire naître un second.
pub(super) struct Disposes {
    /// Par où rapportent les ouvriers du second et de la comparaison.
    pub(super) poster: Retour<Message>,
    /// L'arrangement demandé par Ctrl+F10 (R606).
    force: Option<Arrangement>,
    /// La barre latérale repliée ou dépliée par Ctrl+B (R805).
    barre: ChoixDeBarre,
    /// `None` tant que la taille de la fenêtre n'est pas connue.
    pub(super) page: Option<MiseEnPage>,
}

impl Disposes {
    pub(super) fn nouveaux(poster: Retour<Message>, depart: &Depart) -> Self {
        Self {
            poster,
            force: arrangement_de(depart),
            barre: ChoixDeBarre::default(),
            page: None,
        }
    }

    /// Ce que la fenêtre avait de forcé est oublié : elle resert sur `depart`.
    fn recommencer(&mut self, depart: &Depart) {
        self.force = arrangement_de(depart);
        self.barre = ChoixDeBarre::default();
    }

    pub(super) fn force(&self) -> Option<Arrangement> {
        self.force
    }

    fn disposition(&self) -> Disposition {
        self.page
            .map_or(Disposition::Simple, |page| page.disposition)
    }
}

/// L'arrangement forcé d'une fenêtre qui s'ouvre sur `depart`.
fn arrangement_de(depart: &Depart) -> Option<Arrangement> {
    match depart {
        Depart::Demarrage | Depart::Dossier(_) => None,
        Depart::Fenetre(decrite) => decrite.force,
    }
}

/// Donne à Slint la place de chaque panneau, du pont et du bandeau de la comparaison ; vide pour ce qui n'est pas là.
/// Quand un seul des deux se montre, ils ont la même place : passer de l'un à l'autre ne déplace rien.
fn poser_les_panneaux(ui: &FenetrePrincipale, page: &MiseEnPage) {
    let rect = |r: Option<RectLogique>| {
        let r = r.unwrap_or_default();
        Rect {
            x: r.x,
            y: r.y,
            largeur: r.largeur,
            hauteur: r.hauteur,
        }
    };
    let [un, deux] = match page.disposition {
        Disposition::UnSeul => [page.panneaux[0]; 2],
        Disposition::Simple | Disposition::Double(_) => page.panneaux,
    };
    let panneaux = ui.global::<Panneaux>();
    panneaux.set_double(matches!(page.disposition, Disposition::Double(_)));
    panneaux.set_empiles(page.disposition == Disposition::Double(Arrangement::Empiles));
    panneaux.set_second_ouvert(page.disposition != Disposition::Simple);
    panneaux.set_place_onglets_1(rect(un.map(|p| p.onglets)));
    panneaux.set_place_carte_1(rect(un.map(|p| p.carte)));
    panneaux.set_place_onglets_2(rect(deux.map(|p| p.onglets)));
    panneaux.set_place_carte_2(rect(deux.map(|p| p.carte)));
    panneaux.set_place_pont(rect(page.pont));
    ui.global::<ComparaisonProfonde>()
        .set_place(rect(page.bandeau));
}

impl Liaison {
    // ---- La place ----

    /// Place la barre latérale (R804), les panneaux et l'aperçu (R263, R603) dans la fenêtre telle
    /// qu'elle est : à chaque taille, au second panneau qui s'ouvre ou se referme, à Ctrl+F10, à
    /// Ctrl+B et à la bascule de l'aperçu. L'aperçu lit, ou cesse de lire, selon qu'il a une place.
    /// Rien tant que la taille n'est pas connue.
    pub(super) fn poser_la_mise_en_page(&mut self) {
        if let (Some(ui), Some((largeur, hauteur))) =
            (self.ui.upgrade(), self.panneau_apercu.taille())
        {
            let double = self.nav.double();
            let demande = Demande {
                largeur,
                hauteur,
                barre: self.disposes.barre.largeur(largeur, double),
                double,
                force: self.disposes.force,
                apercu_ouvert: self.panneau_apercu.est_ouvert(),
                bandeau: self.outils.profondeur.est_allumee() || self.a_des_reserves(),
            };
            let page = mettre_en_page(&demande);
            ui.set_largeur_cote(demande.barre);
            poser_les_panneaux(&ui, &page);
            self.disposes.page = Some(page);
            self.placer_l_apercu(&ui, &demande, &page);
        }
        self.suivre_la_visibilite();
        self.suivre_le_pont();
        self.suivre_la_session();
    }

    /// Vrai si le panneau de ce côté se voit : la fenêtre peut n'avoir la place que de l'actif.
    pub(super) fn se_montre(&self, cote: Cote) -> bool {
        match self.disposes.disposition() {
            Disposition::Double(_) => self.nav.rangee(cote).is_some(),
            Disposition::Simple | Disposition::UnSeul => cote == self.nav.actif(),
        }
    }

    /// Le panneau d'en face, seulement si les deux se voient : là où F7 et F8 enverront.
    pub(super) fn face_visible(&self) -> Option<&Panneau> {
        (self.nav.en_face()).filter(|_| self.se_montre(self.nav.actif().autre()))
    }

    /// Ctrl+F10 : les deux panneaux prennent l'autre arrangement ; un second appui rend
    /// l'automatique (R606). Rien quand deux panneaux ne se montrent pas, sauf ce retour.
    pub(super) fn basculer_la_disposition(&mut self) {
        self.fermer_les_menus();
        self.disposes.force = match (self.disposes.force, self.disposes.disposition()) {
            (None, Disposition::Double(arrangement)) => Some(arrangement.autre()),
            _ => None,
        };
        self.poser_la_mise_en_page();
    }

    /// Ctrl+B ou le bouton du haut de la barre latérale : elle se replie en rail, ou se déplie, dans
    /// cette fenêtre seulement (R805).
    pub(super) fn basculer_la_barre(&mut self) {
        let Some((largeur, _)) = self.panneau_apercu.taille() else {
            return;
        };
        self.fermer_les_menus();
        self.disposes.barre.inverser(largeur, self.nav.double());
        self.poser_la_mise_en_page();
    }

    /// Les panneaux changent de place : le menu d'actions et celui du chemin, qui resteraient à la
    /// leur, se ferment.
    pub(super) fn fermer_les_menus(&mut self) {
        if self.menu_actions.is_some() {
            self.fermer_menu_actions();
        }
        if self.nav.menu().is_some() {
            self.nav.fermer_menu();
            if let Some(ui) = self.ui.upgrade() {
                self.montrer_menu(&ui);
            }
        }
    }

    // ---- Le second panneau ----

    /// F10 : le second panneau s'ouvre, ou se referme (R613).
    pub(super) fn basculer_le_double(&mut self) {
        self.fermer_les_menus();
        if self.nav.double() {
            let actif = self.nav.actif();
            self.nav.fermer_le_second();
            self.redevenir_simple(actif);
            return;
        }
        self.nav.ouvrir_le_second();
        if let Some(ui) = self.ui.upgrade() {
            self.montrer_le_second(&ui);
        }
    }

    /// Le second panneau vient de s'ouvrir : sa liste naît, et tout se montre.
    pub(super) fn montrer_le_second(&mut self, ui: &FenetrePrincipale) {
        let poster = self.disposes.poster.clone();
        self.vues[Cote::Second.rang()] = Some(VuePanneau::nouvelle(
            ui,
            Cote::Second,
            Arc::new(move |reponse| poster(Message::Liste(Cote::Second, reponse))),
        ));
        self.le_dire_aux_listes();
        self.poser_la_mise_en_page();
        self.montrer_les_panneaux();
        // Ce que le second a annoncé pendant qu'il n'était pas là n'a pas été gardé.
        ui.invoke_annoncer_depots();
    }

    /// Il n'y a plus qu'un panneau ; `actif` l'était juste avant. Quitté, son clavier revient à la
    /// liste de celui qui reste.
    pub(super) fn redevenir_simple(&mut self, actif: Cote) {
        self.lacher_la_seconde_vue();
        self.fermer_les_menus();
        self.poser_la_mise_en_page();
        self.montrer();
        if let Some(ui) = self.ui.upgrade()
            && actif != self.nav.actif()
        {
            ui.invoke_rendre_le_clavier();
        }
    }

    /// Le second panneau n'est plus là : sa liste, ses ouvriers et ses images sont lâchés, et Slint
    /// ne tient plus ses modèles (R602).
    pub(super) fn lacher_la_seconde_vue(&mut self) {
        if self.vues[Cote::Second.rang()].take().is_none() {
            return;
        }
        self.annuler_le_rectangle();
        self.couper_la_comparaison();
        self.barre.oublier_le_dossier(Cote::Second);
        if let Some(ui) = self.ui.upgrade() {
            let panneaux = ui.global::<Panneaux>();
            panneaux.set_onglets_2(OngletsUi::default());
            panneaux.set_adresse_2(AdresseUi::default());
            panneaux.set_liste_2(ListeUi {
                entete: true,
                tri_croissant: true,
                ..ListeUi::default()
            });
            panneaux.set_etat_2(EtatUi::default());
        }
    }

    /// La fenêtre cachée resert, sa barre latérale à la largeur que la fenêtre lui donne : sur le
    /// dossier de `depart`, avec un seul panneau et sans disposition forcée, ou telle qu'il la décrit.
    pub(super) fn recommencer(&mut self, depart: &Depart, apercu_ouvert: bool) {
        let double = self.nav.double();
        self.disposes.recommencer(depart);
        self.lacher_la_seconde_vue();
        self.ouvrir_l_apercu(apercu_ouvert);
        self.faire(|nav| nav.repartir(depart));
        if let Some(ui) = self.ui.upgrade().filter(|_| self.nav.double()) {
            self.montrer_le_second(&ui);
        } else if double {
            self.poser_la_mise_en_page();
        }
        self.barre.relire();
    }

    // ---- Le panneau actif ----

    /// Un geste dans le panneau de ce côté : il devient l'actif, le nom en cours validé d'abord, et
    /// le clavier va à sa liste. Faux si le nom est refusé : on reste où l'on est (R609). Rien si le
    /// panneau est déjà l'actif.
    pub(super) fn activer_cote(&mut self, cote: Cote) -> bool {
        if cote == self.nav.actif() {
            return true;
        }
        if !self.quitter_le_renommage() {
            return false;
        }
        self.passer_a(cote);
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_rendre_le_clavier();
        }
        true
    }

    /// Le focus est arrivé, par un clic, dans la recherche ou la saisie d'un chemin de ce côté : son
    /// panneau devient l'actif, et le champ garde le clavier. Le nom en cours se valide avant ;
    /// refusé, son champ reprend le focus et rien ne change.
    pub(super) fn prendre_par_le_champ(&mut self, cote: Cote) {
        if self.valider_a_l_arrivee() {
            self.passer_a(cote);
        }
    }

    /// Le panneau de ce côté devient l'actif. Aucune des deux listes ne se relit ni ne se refait :
    /// seul change ce qui n'est qu'à l'actif (barre du bas, avis, menus, aperçu, titre).
    pub(super) fn passer_a(&mut self, cote: Cote) {
        let quitte = self.nav.actif();
        self.nav.activer_cote(cote);
        let Some(ui) = self.ui.upgrade().filter(|_| self.nav.actif() != quitte) else {
            return;
        };
        ui.global::<Panneaux>().set_actif(cote_ui(cote));
        if self.menu_actions.is_some() {
            self.fermer_menu_actions();
        }
        self.montrer_adresse(&ui, quitte);
        self.montrer_menu(&ui);
        self.montrer_titre(&ui);
        self.montrer_etat(&ui, cote);
        self.suivre_la_session();
    }

    /// Un bouton Précédent ou Suivant de la souris, au `point` du client en pixels physiques : il
    /// vise le panneau qui est là, et l'active (R608) ; l'actif sans point, ou hors des panneaux.
    /// Sans effet derrière la vue en grand.
    pub(super) fn geste(&mut self, sens: Sens, point: Option<(i32, i32)>) {
        if self.apercu.en_grand() {
            return;
        }
        let vise = || {
            let echelle = self.ui.upgrade()?.window().scale_factor();
            self.disposes.page?.cote_au_point(echelle, point?)
        };
        let cote = vise().unwrap_or(self.nav.actif());
        if self.activer_cote(cote) {
            self.faire(|nav| nav.geste(sens));
        }
    }

    /// Les onglets de chaque panneau, montré ou non.
    pub(super) fn onglets_des_panneaux(&self) -> Vec<OngletsDuPanneau> {
        let panneau = |cote| {
            let rangee = self.nav.rangee(cote)?;
            Some(OngletsDuPanneau {
                cote,
                actif: cote == self.nav.actif(),
                onglets: rangee.panneaux().map(Panneau::lieu).collect(),
                montre: rangee.onglet_actif(),
            })
        };
        Cote::TOUS.into_iter().filter_map(panneau).collect()
    }
}
