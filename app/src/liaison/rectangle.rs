//! Le rectangle de sélection tiré à la souris (R831 à R835) : la souris est à l'élément ou au fond d'où
//! il part (`prise.slint`, `fond-liste.slint`), qui dit chaque étape du geste. Ici, il se rejoue à chaque
//! mouvement, défilement ou changement de la liste, toujours à partir du choix d'avant l'appui.

use std::cell::RefCell;
use std::rc::Rc;

use recif_core::depot::TIC_DE_DEFILEMENT;
use recif_core::disposition::Cote;
use recif_core::rectangle::{ModeRectangle, Rectangle, Touche, pas_au_bord};
use recif_ui::{EtapeUi, Panneaux, TirageUi, TraceUi};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, Timer, TimerMode};

use super::{Liaison, agir, cote_ui};
use crate::contenu::Contenu;
use crate::fenetre::rect_ui;

/// En pixels : un défilement plus court est au bout de la liste.
const NEGLIGEABLE: f32 = 0.05;

/// Un rectangle en cours.
pub(super) struct Tirage {
    cote: Cote,
    /// Ce que montrait le panneau au départ : un autre onglet l'annule.
    contenu: Rc<RefCell<Contenu>>,
    /// Dans le repère du contenu.
    rectangle: Rectangle,
    /// Le pointeur, dans la fenêtre.
    pointeur: (f32, f32),
    /// Ce qu'il touchait la dernière fois ; `None` si la liste a changé depuis.
    touche: Option<Touche>,
    /// Armé tant que le pointeur au bord fait défiler la liste (R834).
    tic: Timer,
}

impl Liaison {
    /// Une étape du geste dans la liste de ce côté.
    pub(super) fn tirer(&mut self, cote: Cote, tirage: &TirageUi) {
        let point = (tirage.x, tirage.y);
        match tirage.etape {
            EtapeUi::Appui => {
                if self.activer_cote(cote) {
                    self.quitter_le_renommage();
                }
            }
            EtapeUi::Depart => {
                let mode = ModeRectangle::des_touches(tirage.ctrl, tirage.maj);
                self.commencer_le_rectangle(cote, point, mode);
            }
            EtapeUi::Suite => {
                if let Some(tirage) = &mut self.tirage {
                    tirage.pointeur = point;
                }
                self.rejouer_le_rectangle();
            }
            EtapeUi::Molette => self.defiler_sous_le_rectangle(-tirage.y),
            EtapeUi::Fin => self.finir_le_rectangle(),
            // Avec Ctrl ou Maj, un clic sur le fond ne change rien.
            EtapeUi::Clic => {
                if !tirage.ctrl && !tirage.maj && self.activer_cote(cote) {
                    self.faire(|nav| nav.panneau_mut().vider_le_choix());
                }
            }
        }
    }

    /// Le pointeur a dépassé le seuil depuis `point`. L'appui a déjà pris le panneau et validé le nom en
    /// cours ; refusé, il l'est encore ici, et rien ne part. Ni sous un menu ou la boîte, ni sur une
    /// erreur, ni si le dossier a changé depuis l'appui.
    fn commencer_le_rectangle(&mut self, cote: Cote, point: (f32, f32), mode: ModeRectangle) {
        let Some(ui) = self.ui.upgrade().filter(|ui| !ui.get_interrompt()) else {
            return;
        };
        if !self.activer_cote(cote) || !self.quitter_le_renommage() {
            return;
        }
        let contenu = self.nav.panneau().partage();
        let vue = ui.invoke_vue_de_la_liste(cote_ui(cote));
        let depart = (point.0 - vue.x, point.1 - vue.y + vue.haut);
        self.tirage = Some(Tirage {
            cote,
            contenu,
            rectangle: Rectangle::commencer(depart, mode),
            pointeur: point,
            touche: None,
            tic: Timer::default(),
        });
        if let Some(vue) = self.vue_mut(cote) {
            vue.liste.laisser_survoler(false);
        }
        self.rejouer_le_rectangle();
    }

    /// Le rectangle va du départ au pointeur, dans la liste telle qu'elle est ; le choix, la barre d'état
    /// et la minuterie du bord le suivent. Un autre dossier, un autre onglet ou une erreur l'annule.
    pub(super) fn rejouer_le_rectangle(&mut self) {
        let (Some(tirage), Some(ui)) = (&mut self.tirage, self.ui.upgrade()) else {
            return;
        };
        let cote = tirage.cote;
        let panneau = (self.nav.rangee_mut(cote))
            .map(|rangee| rangee.panneau_mut())
            .filter(|panneau| {
                Rc::ptr_eq(&tirage.contenu, &panneau.partage())
                    && panneau.erreur_montree().is_none()
                    && panneau.contenu().retient_un_choix()
            });
        let (Some(panneau), Some(vue)) = (panneau, &self.vues[cote.rang()]) else {
            self.annuler_le_rectangle();
            return;
        };
        let place = ui.invoke_vue_de_la_liste(cote_ui(cote));
        let (x, y) = (tirage.pointeur.0 - place.x, tirage.pointeur.1 - place.y);
        // Ce qui ne se voit pas ne se touche pas : la liste défile vers le pointeur sorti de la vue.
        let dans_la_vue = y.max(0.0).min(place.hauteur);
        tirage.rectangle.aller((x, dans_la_vue + place.haut));
        let grille = vue.liste.grille();
        let touche = tirage.rectangle.touche(&grille);
        let change = tirage.touche.as_ref() != Some(&touche);
        if change {
            panneau.tirer(&touche, tirage.rectangle.mode());
            // Seuls les éléments pris ou laissés changent ; tous, si le curseur vient d'ailleurs ou y
            // retourne.
            let ancienne = tirage.touche.replace(touche.clone());
            let bouts = (ancienne.as_ref().and_then(|t| t.bouts)).zip(touche.bouts);
            vue.liste.rafraichir_les_rangs(|rang| {
                let (Some(((_, avant), (_, apres))), Some(ancienne)) = (bouts, &ancienne) else {
                    return true;
                };
                rang == avant || rang == apres || ancienne.contient(rang) != touche.contient(rang)
            });
        }
        let pas = pas_au_bord(y, place.hauteur);
        let reste = grille.borner(place.haut + pas, place.hauteur) - place.haut;
        if reste.abs() < NEGLIGEABLE {
            tirage.tic.stop();
        } else if !tirage.tic.running() {
            let numero = self.numero;
            (tirage.tic).start(TimerMode::Repeated, TIC_DE_DEFILEMENT, move || {
                agir(numero, Liaison::defiler_au_bord);
            });
        }
        let panneaux = ui.global::<Panneaux>();
        panneaux.set_trace(TraceUi {
            cote: cote_ui(cote),
            place: rect_ui(tirage.rectangle.zone()),
        });
        panneaux.set_rectangle_en_cours(true);
        if change {
            self.montrer_etat(&ui, cote);
        }
    }

    /// Un rectangle tiré du premier élément de la liste active, défilée jusqu'en bas, à cette part de la
    /// hauteur de la vue : il touche presque tout le dossier (la mesure de l'essai de défilement).
    pub(super) fn tirer_depuis_le_debut(&mut self, part: f32) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let cote = self.nav.actif();
        let mut vue = ui.invoke_vue_de_la_liste(cote_ui(cote));
        if self.tirage.is_none() {
            vue.haut = self.rangees().0.borner(f32::MAX, vue.hauteur);
            ui.invoke_placer_liste(cote_ui(cote), vue.haut);
            self.vue_changee(cote);
            self.nav.panneau().retenir_le_choix();
            let debut = (vue.x, vue.y - vue.haut);
            self.commencer_le_rectangle(cote, debut, ModeRectangle::Remplacer);
        }
        if let Some(tirage) = &mut self.tirage {
            tirage.pointeur = (vue.x + vue.largeur, vue.y + vue.hauteur * part);
        }
        self.rejouer_le_rectangle();
    }

    /// Un tic de la minuterie du bord.
    fn defiler_au_bord(&mut self) {
        if let (Some(tirage), Some(ui)) = (&self.tirage, self.ui.upgrade()) {
            let vue = ui.invoke_vue_de_la_liste(cote_ui(tirage.cote));
            self.defiler_sous_le_rectangle(pas_au_bord(tirage.pointeur.1 - vue.y, vue.hauteur));
        }
    }

    /// La liste défile de `pas` vers le bas, le départ avec elle, et le rectangle se rejoue
    /// ([`Liaison::vue_changee`]).
    fn defiler_sous_le_rectangle(&mut self, pas: f32) {
        let (Some(tirage), Some(ui)) = (&self.tirage, self.ui.upgrade()) else {
            return;
        };
        let cote = tirage.cote;
        let vue = ui.invoke_vue_de_la_liste(cote_ui(cote));
        // Celle de ce côté : l'actif a pu changer pendant le geste.
        let Some(grille) = self.vue(cote).map(|vue| vue.liste.grille()) else {
            return;
        };
        ui.invoke_placer_liste(cote_ui(cote), grille.borner(vue.haut + pas, vue.hauteur));
        self.vue_changee(cote);
    }

    /// Les éléments de ce côté ont changé, et sa liste, à `haut` avant eux, a pu défiler pour garder en
    /// place ce qui se voyait : le départ reste où il est à l'écran.
    pub(super) fn suivre_la_liste(&mut self, cote: Cote, haut: f32) {
        let apres = self.vue(cote).map_or(haut, |vue| vue.liste.haut());
        if let Some(tirage) = self.tirage.as_mut().filter(|tirage| tirage.cote == cote) {
            tirage.rectangle.decaler_le_depart(apres - haut);
            tirage.touche = None;
            self.rejouer_le_rectangle();
        }
    }

    /// Le bouton est relâché, ou le clavier perdu : le choix reste, et ce qui l'attendait le suit (R833).
    pub(super) fn finir_le_rectangle(&mut self) {
        if let Some(tirage) = self.tirage.take() {
            tirage.contenu.borrow_mut().oublier_le_choix_retenu();
            self.apres_le_rectangle(tirage.cote);
        }
    }

    /// Échap, un menu, la boîte, un autre dossier : le choix d'avant l'appui revient (R835).
    pub(super) fn annuler_le_rectangle(&mut self) {
        if let Some(tirage) = self.tirage.take() {
            tirage.contenu.borrow_mut().rendre_le_choix_retenu();
            if let Some(vue) = self.vue(tirage.cote) {
                vue.liste.redessiner();
            }
            self.apres_le_rectangle(tirage.cote);
        }
    }

    fn apres_le_rectangle(&mut self, cote: Cote) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Panneaux>().set_rectangle_en_cours(false);
            self.montrer_etat(&ui, cote);
        }
    }

    /// L'onglet ou le rectangle que la souris emmène ne va pas plus loin.
    pub(super) fn annuler_le_geste(&mut self) {
        self.annuler_l_onglet();
        self.annuler_le_rectangle();
    }

    /// La fenêtre perd le clavier, et peut ne jamais savoir le bouton relâché : l'onglet revient à sa
    /// place, le rectangle s'arrête là, l'appui en cours ne donnera plus rien, et le survol revient. Slint
    /// n'en saurait rien non plus : l'élément pressé garderait la souris, et le clic d'après.
    pub(super) fn lacher_la_souris(&mut self) {
        self.annuler_l_onglet();
        self.finir_le_rectangle();
        if let Some(ui) = self.ui.upgrade() {
            ui.window().dispatch_event(WindowEvent::PointerExited);
        }
        for cote in Cote::TOUS {
            if let Some(rangee) = self.nav.rangee(cote) {
                rangee.panneau().oublier_le_choix_retenu();
            }
            if let Some(vue) = self.vue_mut(cote) {
                vue.liste.tenir(None);
            }
        }
        self.rendre_le_survol();
    }

    /// Un bouton de la souris se presse sur une cellule de la liste (son emplacement) ou sur le fond
    /// (−2), avant tout ce que l'appui fait, ou se relâche (−1), après tout.
    pub(super) fn tenir(&mut self, cote: Cote, ou: i32) {
        if let Some(rangee) = self.nav.rangee(cote) {
            if ou == -1 {
                rangee.panneau().oublier_le_choix_retenu();
            } else {
                rangee.panneau().retenir_le_choix();
            }
        }
        let couvert = self.couvert();
        if let Some(vue) = self.vue_mut(cote) {
            vue.liste.tenir(usize::try_from(ou).ok());
            vue.liste.laisser_survoler(ou != -2 && !couvert);
        }
    }

    /// Un menu ou la boîte s'ouvre sur les panneaux, ou se ferme.
    pub(super) fn recouvrir_les_listes(&mut self, oui: bool) {
        if oui {
            self.annuler_le_geste();
        }
        self.rendre_le_survol();
    }

    /// Les listes survolent ce qui est sous le pointeur, sauf couvertes d'un menu ou de la boîte.
    fn rendre_le_survol(&mut self) {
        let couvert = self.couvert();
        for vue in self.vues.iter_mut().flatten() {
            vue.liste.laisser_survoler(!couvert);
        }
    }

    fn couvert(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.get_interrompt())
    }
}
