//! Le texte de l'aperçu se choisit et se copie (R294), côté liaison : les gestes de la souris et les touches que
//! donne Slint, ce qui se dessine, la copie, et le lien sous le pointeur. Le choix lui-même est dans
//! `crate::apercu::choix`.
//!
//! Le texte n'a pas d'élément à lui qui prenne le focus : les touches arrivent toutes à la fenêtre, qui les lui
//! propose d'abord tant qu'il « a le clavier », depuis un clic dedans jusqu'à un geste ailleurs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use recif_core::apercu::choix_texte::Rangee;
use recif_core::apercu::texte::Coupe;
use recif_core::raccourcis::{Commande, Portee, Raccourcis};
use recif_sys::clavier::touche_du_signe;
use recif_ui::{ApercuUi, ChoixVue, FenetrePrincipale, PointDuTexte};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Weak};

use super::{Liaison, agir};
use crate::apercu::choix::Point;
use crate::apercu::horloge;
use crate::apercu::texte::TexteMontre;
use crate::clavier;
use crate::exterieur;
use crate::raccourcis::{Frappe, en_cours};

/// Ce qu'une touche fait au texte qui a le clavier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToucheDuTexte {
    Tout,
    Copier,
    /// Échap : plus rien n'est choisi.
    Quitter,
    /// Couper, copier ou déplacer en face agiraient sur le fichier, quand c'est du texte qui est choisi ; supprimer, même
    /// sans choix, quand le clavier est au texte (R2867) : rien.
    Rien,
    /// Elle est à la liste, et le clavier avec.
    ALaListe,
}

/// La touche du texte que fait `frappe`, `choisi` disant s'il y a un choix ; `None` pour
/// une touche dont personne ne fait rien (Ctrl seul), et pour Ctrl+C sans choix : elle copie le fichier.
fn touche_du_texte(frappe: Frappe, choisi: bool, raccourcis: &Raccourcis) -> Option<ToucheDuTexte> {
    let Frappe {
        texte,
        ctrl,
        maj,
        alt,
    } = frappe;
    let lettre = |l: char| ctrl && !maj && !alt && texte.chars().eq([l]);
    let est = |k: Key| !alt && texte.chars().eq([char::from(k)]);
    if lettre('a') || lettre('A') {
        return Some(ToucheDuTexte::Tout);
    }
    if lettre('c') || lettre('C') {
        return choisi.then_some(ToucheDuTexte::Copier);
    }
    if choisi && est(Key::Escape) {
        return Some(ToucheDuTexte::Quitter);
    }
    let au_fichier = match frappe.commande(raccourcis, Portee::Liste, touche_du_signe) {
        Some(Commande::Supprimer | Commande::SupprimerDefinitivement) => true,
        Some(Commande::CopierEnFace | Commande::DeplacerEnFace) => choisi,
        _ => choisi && (lettre('x') || lettre('X')),
    };
    if au_fichier {
        return Some(ToucheDuTexte::Rien);
    }
    clavier::touche(frappe, false, raccourcis, touche_du_signe).map(|_| ToucheDuTexte::ALaListe)
}

/// Le lien sous un point de la fenêtre. Seul Slint sait où il s'écrit, et il ne le dit qu'à un clic : le texte
/// cesse de prendre la souris, le temps d'un relâché au même point.
#[derive(Default)]
struct Sonde {
    /// Le point à sonder, et vrai si c'est pour ouvrir le lien.
    attendue: Cell<Option<(LogicalPosition, bool)>>,
    en_cours: Cell<bool>,
    lien: RefCell<Option<String>>,
}

impl Sonde {
    /// Sonde `ou` au tour suivant de la boucle : Slint ne reçoit rien pendant qu'il traite un geste.
    fn demander(self: &Rc<Self>, ui: &Weak<FenetrePrincipale>, numero: u64, ou: LogicalPosition) {
        let avant = self.attendue.replace(Some((ou, false)));
        if let Some((clic, true)) = avant {
            self.attendue.set(Some((clic, true)));
        }
        if avant.is_none() {
            let (sonde, ui) = (Rc::clone(self), ui.clone());
            slint::Timer::single_shot(Duration::ZERO, move || sonde.sonder(&ui, numero));
        }
    }

    fn ouvrir(self: &Rc<Self>, ui: &Weak<FenetrePrincipale>, numero: u64, ou: LogicalPosition) {
        self.demander(ui, numero, ou);
        self.attendue.set(Some((ou, true)));
    }

    /// Le bouton s'enfonce : le relâché d'une sonde lui ferait lâcher le texte.
    fn renoncer(&self) {
        self.attendue.take();
    }

    fn sonder(&self, ui: &Weak<FenetrePrincipale>, numero: u64) {
        let (Some((position, ouvrir)), Some(ui)) = (self.attendue.take(), ui.upgrade()) else {
            return;
        };
        let apercu = ui.global::<ApercuUi>();
        self.en_cours.set(true);
        self.lien.take();
        apercu.set_sonde(true);
        let button = PointerEventButton::Left;
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        apercu.set_sonde(false);
        let lien = self.lien.take();
        apercu.set_sur_un_lien(lien.is_some());
        // Le texte reprend la souris, et sa forme de pointeur.
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        self.en_cours.set(false);
        if ouvrir {
            agir(numero, move |liaison| {
                // La fenêtre s'est cachée depuis le clic, ou montre un autre texte : le lien est oublié.
                if std::mem::take(&mut liaison.panneau_apercu.lien_clique)
                    && let Some(lien) = lien
                {
                    liaison.suivre_le_lien(lien);
                }
            });
        }
    }
}

fn point(ici: &PointDuTexte) -> Point {
    let bloc = usize::try_from(ici.bloc_decale).ok();
    Point {
        y: ici.y,
        colonne: ici.colonne,
        decale: bloc.map(|bloc| (bloc, ici.decalage)),
        h_ligne: ici.h_ligne,
        en_grand: ici.grand,
    }
}

/// Les rappels du texte de l'aperçu de `ui`, pour la fenêtre `numero`.
pub(super) fn brancher_le_choix(ui: &FenetrePrincipale, numero: u64) {
    let apercu = ui.global::<ApercuUi>();
    apercu.on_ranger_texte(move |grand, rang, rangee| {
        let place = Rangee {
            hauteur: rangee.hauteur,
            lignes: rangee.lignes,
        };
        agir(numero, move |liaison| {
            let choix = &mut liaison.panneau_apercu.choix;
            choix.ranger(grand, rang as usize, rangee.y, place);
        });
    });
    let sonde = Rc::new(Sonde::default());
    apercu.on_appuyer_texte({
        let sonde = Rc::clone(&sonde);
        move |ici, maj| {
            sonde.renoncer();
            agir(numero, move |liaison| {
                liaison.panneau_apercu.lien_clique = false;
                liaison.appuyer_dans_le_texte(point(&ici), maj);
            });
        }
    });
    apercu.on_glisser_texte(move |ici| {
        agir(numero, move |liaison| {
            liaison.panneau_apercu.choix.glisser(point(&ici));
            liaison.montrer_le_choix();
        });
    });
    apercu.on_tout_le_texte(move || agir(numero, Liaison::choisir_tout_le_texte));
    apercu.on_copier_le_texte(move || agir(numero, Liaison::copier_le_texte));
    apercu.on_quitter_le_texte(move || agir(numero, Liaison::quitter_le_texte));
    apercu.on_ouvrir_menu_texte({
        let sonde = Rc::clone(&sonde);
        move |ou| {
            sonde.renoncer();
            agir(numero, move |liaison| liaison.ouvrir_le_menu_du_texte(ou));
        }
    });
    apercu.on_lien({
        let sonde = Rc::clone(&sonde);
        move |lien| {
            sonde.lien.replace(Some(lien.into()));
        }
    });
    apercu.on_relacher_texte({
        let (ui, sonde) = (ui.as_weak(), Rc::clone(&sonde));
        move |ici, glisse, ou| {
            let (ui, sonde) = (ui.clone(), Rc::clone(&sonde));
            agir(numero, move |liaison| {
                let choix = &mut liaison.panneau_apercu.choix;
                if choix.relacher() && !glisse && choix.a_un_lien(point(&ici)) {
                    liaison.panneau_apercu.lien_clique = true;
                    sonde.ouvrir(&ui, numero, LogicalPosition::new(ou.x, ou.y));
                }
            });
        }
    });
    apercu.on_survoler_texte({
        let ui = ui.as_weak();
        move |ici, ou| {
            // La sonde remet la souris où elle est.
            if sonde.en_cours.get() {
                return;
            }
            let (ui, sonde) = (ui.clone(), Rc::clone(&sonde));
            agir(numero, move |liaison| {
                if liaison.panneau_apercu.choix.a_un_lien(point(&ici)) {
                    sonde.demander(&ui, numero, LogicalPosition::new(ou.x, ou.y));
                } else if let Some(ui) = ui.upgrade() {
                    ui.global::<ApercuUi>().set_sur_un_lien(false);
                }
            });
        }
    });

    // Une touche se décide tout de suite (Slint attend la réponse), d'après ce que la fenêtre montre.
    let ui = ui.as_weak();
    apercu.on_touche_texte(move |texte, ctrl, maj, alt, repetee| {
        let Some(ui) = ui.upgrade() else {
            return false;
        };
        let apercu = ui.global::<ApercuUi>();
        let en_grand = apercu.get_en_grand();
        if !apercu.get_texte_a_le_clavier() && !en_grand {
            return false;
        }
        let choisi = apercu.get_texte_choisi();
        let frappe = Frappe {
            texte: &texte,
            ctrl,
            maj,
            alt,
        };
        let geste: fn(&mut Liaison) = match touche_du_texte(frappe, choisi, &en_cours()) {
            Some(ToucheDuTexte::Tout) => Liaison::choisir_tout_le_texte,
            Some(ToucheDuTexte::Copier) => Liaison::copier_le_texte,
            Some(ToucheDuTexte::Rien) => return true,
            // En grand, tout le reste est à la vue : Échap la ferme.
            _ if en_grand => return false,
            Some(ToucheDuTexte::Quitter) => Liaison::quitter_le_texte,
            Some(ToucheDuTexte::ALaListe) => {
                agir(numero, Liaison::quitter_le_texte);
                return false;
            }
            None => return false,
        };
        if !repetee {
            agir(numero, geste);
        }
        true
    });
}

impl Liaison {
    /// L'aperçu montre un autre texte, ou aucun ; `relu`, celui du même fichier, qui a changé.
    pub(super) fn changer_le_texte(&mut self, texte: Option<&TexteMontre>, relu: bool) {
        let reste = self.panneau_apercu.choix.poser(texte, relu);
        self.panneau_apercu.lien_clique = false;
        self.montrer_le_choix();
        if reste {
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            let apercu = ui.global::<ApercuUi>();
            apercu.set_menu_texte(false);
            apercu.set_sur_un_lien(false);
        }
    }

    fn appuyer_dans_le_texte(&mut self, ici: Point, maj: bool) {
        if !self.prendre_le_clavier_au_texte() {
            return;
        }
        let quand = horloge::maintenant();
        self.panneau_apercu.choix.appuyer(ici, maj, quand);
        self.montrer_le_choix();
    }

    /// Le texte prend le clavier, où qu'il soit ; faux si un nom refusé le garde.
    fn prendre_le_clavier_au_texte(&mut self) -> bool {
        if !self.quitter_le_renommage() {
            return false;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_clavier_au_texte();
        }
        self.panneau_apercu.choix.prendre_le_clavier();
        true
    }

    fn choisir_tout_le_texte(&mut self) {
        self.panneau_apercu.choix.tout();
        self.montrer_le_choix();
    }

    /// Le clavier revient à la liste, et rien n'est plus choisi.
    pub(in crate::liaison) fn quitter_le_texte(&mut self) {
        let avait_le_clavier = self.panneau_apercu.choix.a_le_clavier();
        if self.panneau_apercu.choix.lacher() || avait_le_clavier {
            self.montrer_le_choix();
        }
    }

    fn ouvrir_le_menu_du_texte(&mut self, ou: LogicalPosition) {
        if !self.panneau_apercu.choix.est_possible() || !self.prendre_le_clavier_au_texte() {
            return;
        }
        self.montrer_le_choix();
        if let Some(ui) = self.ui.upgrade() {
            let apercu = ui.global::<ApercuUi>();
            apercu.set_place_menu_texte(ou);
            apercu.set_menu_texte(true);
        }
    }

    /// Copie ce qui est choisi, tel que le fichier l'écrit ; l'avis dit si la fin du fichier y manque.
    fn copier_le_texte(&mut self) {
        let Some(copie) = self.panneau_apercu.choix.copie() else {
            return;
        };
        let avis = match exterieur::avec(|e| e.copier_texte(copie.texte.as_ref())) {
            Ok(()) if copie.coupe != Coupe::Aucune => {
                format!(
                    "Texte copié, coupé comme l'aperçu : {}.",
                    copie.coupe.phrase()
                )
            }
            Ok(()) if copie.bloc_coupe => {
                "Texte copié ; un bloc trop long y est coupé, comme dans l'aperçu.".to_owned()
            }
            Ok(()) => "Texte copié.".to_owned(),
            Err(e) => e.to_string(),
        };
        self.dire(avis);
    }

    /// Slint dessine ce qui est choisi, et sait à qui est le clavier.
    fn montrer_le_choix(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let choix = &self.panneau_apercu.choix;
        let apercu = ui.global::<ApercuUi>();
        let choisi = !choix.choix().est_vide();
        let (debut, fin) = choix.choix().bornes();
        apercu.set_choix(if choisi {
            ChoixVue {
                ligne: debut.ligne as i32,
                colonne: debut.colonne as i32,
                ligne_fin: fin.ligne as i32,
                colonne_fin: fin.colonne as i32,
            }
        } else {
            ChoixVue {
                ligne: -1,
                ..ChoixVue::default()
            }
        });
        let (bloc, colonnes) = choix.code_de_l_ancre().unzip();
        apercu.set_bloc_ancre(bloc.map_or(-1, |bloc| bloc as i32));
        apercu.set_colonnes_ancre(colonnes.unwrap_or_default() as i32);
        apercu.set_texte_choisi(choisi);
        apercu.set_texte_a_le_clavier(choix.a_le_clavier());
    }
}
