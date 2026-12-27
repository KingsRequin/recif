//! La liste et sa place : où se pose chaque élément, quelles cellules le montrent, et comment la vue
//! le suit (R800, R801). Slint annonce sa vue et pose ce qu'on lui donne : la hauteur du contenu
//! d'abord, puis les cellules, puis le défilement.

use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use recif_core::grille::{Forme, Grille, cote_de_l_image};
use recif_core::groupes::groupes;
use recif_core::vues::GenreVue;
use recif_ui::{LigneUi, PointeurUi, VueUi};

use super::Liste;
use super::modele::Donnees;
use super::repere::Repere;
use super::reserve::{Reserve, garder_en_place, suivre_l_element};
use super::survol::Survol;
use super::vignettes::Format;
use super::vue::{modifier_la_vue, poser_le_survol};
use crate::contenu::{Defilement, Ecart};
use crate::panneau::Panneau;

/// En Détails, les lignes demandées au-delà de la vue, au-dessus et au-dessous : leurs images et leurs
/// comptes sont prêts quand le défilement les amène.
const MARGE: usize = 20;

impl Liste {
    /// La place des éléments.
    pub fn grille(&self) -> Rc<Grille> {
        self.modele.donnees.borrow().grille.clone()
    }

    /// Les lignes de tous les éléments, vus ou non (rendu hors écran).
    pub fn lignes(&self) -> Vec<LigneUi> {
        let donnees = self.modele.donnees.borrow();
        let nombre = donnees.source.borrow().entrees().len();
        (0..nombre).filter_map(|i| donnees.ligne(i)).collect()
    }

    /// Montre le panneau de l'onglet actif. Un autre onglet, une autre vue, ou des entrées changées d'un
    /// bloc, refont toutes les cellules ; sinon, une autre taille de miniatures comprise, chacune garde
    /// son élément (survol, clic en cours), et se remet à jour (sélection, curseur). Rend le défilement
    /// où placer la vue, s'il change : celui de l'onglet qui revient (0 pour un autre dossier), celui qui
    /// garde en place le premier élément visible quand d'autres arrivent ou partent avant lui, ou le
    /// repère quand les éléments ont changé de place depuis que ce défilement a été pris (R813).
    pub fn montrer(&mut self, panneau: &Panneau) -> Option<f32> {
        let source = panneau.partage();
        let (autre, tout, ecarts, haut) = {
            let mut d = self.modele.donnees.borrow_mut();
            let autre = !Rc::ptr_eq(&d.source, &source);
            if autre {
                d.source = source;
            }
            d.poser_dossier(panneau.base_des_noms(), panneau.lieu_distant());
            let mut contenu = d.source.borrow_mut();
            let ecarts = contenu.prendre_ecarts();
            let tout = autre || ecarts.contains(&Ecart::Tout);
            let haut = contenu.defilement.haut;
            let a_revoir = contenu.prendre_les_disques_a_revoir();
            drop(contenu);
            d.revoir_les_images_de(&a_revoir);
            (autre, tout, ecarts, haut)
        };
        let ancienne = self.forme();
        let autre_vue = panneau.vue().genre != self.vue.genre;
        self.vue = panneau.vue();
        self.tri = panneau.tri_montre();
        let autre_forme = self.forme() != ancienne;
        if tout || !ecarts.is_empty() {
            self.repere = None;
        }
        let avant = self.grille();
        self.replacer();
        let placer = if tout || autre_vue {
            // Les images de cette vue se demandent tout de suite.
            self.tir.stop();
            let haut = self.reposer().unwrap_or(haut);
            self.a_montrer = None;
            self.poser_le_haut(haut);
            self.refaire_les_cellules(!autre && !autre_vue);
            self.dire_le_survol();
            Some(haut)
        } else {
            let place = if autre_forme {
                self.a_montrer = None;
                self.reposer().unwrap_or(self.haut)
            } else {
                garder_en_place(self.haut, &avant, &self.grille(), &ecarts)
            };
            let bouge = place != self.haut;
            self.poser_le_haut(place);
            self.a_montrer = (self.a_montrer).and_then(|rang| suivre_l_element(rang, &ecarts));
            {
                let mut d = self.modele.donnees.borrow_mut();
                d.reserve.rejouer(&ecarts);
                d.survol.rejouer(&ecarts);
            }
            if autre_forme {
                self.attendre_la_taille();
            }
            self.suivre(true);
            bouge.then_some(place)
        };
        self.demander();
        placer
    }

    /// Toutes les cellules repartent de rien. Celle où un bouton est tenu reste à Slint si `garder` : la
    /// détruire perdrait la souris, et le rectangle qu'elle tire.
    fn refaire_les_cellules(&self, garder: bool) {
        let gardees = {
            let mut d = self.modele.donnees.borrow_mut();
            let plage = d.grille.visibles(self.haut, self.hauteur);
            let gardees = if garder && d.reserve.tenu().is_some() {
                d.reserve.vider();
                Some(d.reserve.taille())
            } else {
                d.reserve = Reserve::default();
                None
            };
            d.reserve.suivre(plage);
            d.survol = Survol::default();
            let survole = self.sous_le_pointeur(&d);
            d.survol.passer(survole, false);
            gardees.map(|avant| (avant, d.reserve.taille() - avant))
        };
        let notify = &self.modele.notify;
        match gardees {
            None => notify.reset(),
            Some((avant, neuves)) => {
                if neuves > 0 {
                    notify.row_added(avant, neuves);
                }
                (0..avant).for_each(|i| notify.row_changed(i));
            }
        }
    }

    /// La vue a défilé ou changé de taille : l'onglet garde son défilement, et les cellules passent
    /// à ce qui se voit. Rend le défilement où placer la vue, si une autre largeur a changé les éléments
    /// de rangée (R813).
    pub fn vue_changee(&mut self, vue: &VueUi) -> Option<f32> {
        // Une fenêtre neuve apprend sa largeur : le défilement de l'onglet vaut encore pour une autre.
        if self.mesuree || vue.largeur <= 0.0 {
            self.poser_le_haut(vue.haut);
        }
        let (connue, ancien) = (self.mesuree, self.modele.donnees.borrow().format);
        let replacees = self.mesurer(vue);
        let format = self.modele.donnees.borrow().format;
        // Une vue plus étroite qu'une miniature la rétrécit ; un autre écran a une autre échelle.
        if connue && format != ancien && format.a_ses_pixels {
            self.attendre_la_taille();
        }
        let haut = self.reposer().unwrap_or(vue.haut);
        self.poser_le_haut(haut);
        self.suivre(replacees);
        self.demander();
        (self.haut != vue.haut).then_some(self.haut)
    }

    /// Le défilement qui garde en place ce que l'onglet montrait, les éléments déjà à leur nouvelle
    /// place. `None` s'ils n'en ont pas changé depuis, ou si elle n'est pas encore connue.
    fn reposer(&mut self) -> Option<f32> {
        let mut repere = {
            let d = self.modele.donnees.borrow();
            let contenu = d.source.borrow();
            let Defilement {
                haut,
                forme,
                hauteur,
            } = contenu.defilement;
            let ancienne = forme.filter(|&forme| self.mesuree && forme != self.forme())?;
            let entrees = contenu.entrees();
            if entrees.is_empty() {
                return None;
            }
            let curseur = contenu.curseur();
            (self.repere)
                .filter(|repere| repere.vaut_encore(haut, curseur))
                .unwrap_or_else(|| {
                    let groupes = groupes(entrees, &self.tri);
                    let grille = Grille::nouvelle(ancienne, entrees.len(), &groupes);
                    Repere::nouveau(&grille, haut, hauteur.min(self.hauteur), curseur)
                })
        };
        let haut = repere.reposer(&self.grille(), self.hauteur);
        self.repere = Some(repere);
        Some(haut)
    }

    /// Le défilement qui montre l'élément de ce rang tout entier, dans la vue telle qu'elle est.
    pub fn ramener(&mut self, rang: usize, vue: &VueUi) -> f32 {
        let replacees = self.mesurer(vue);
        let haut = self.grille().ramener(rang, vue.haut, vue.hauteur);
        self.a_montrer = Some(rang);
        self.poser_le_haut(haut);
        if replacees {
            self.suivre(true);
        }
        haut
    }

    /// Le même, revu à la première image : la fenêtre qui naît ne connaît sa vraie hauteur
    /// qu'alors. `None` si l'élément se voit déjà, ou s'il n'y en a pas à montrer.
    pub fn revoir(&mut self, vue: &VueUi) -> Option<f32> {
        let rang = self.a_montrer?;
        let haut = self.ramener(rang, vue);
        self.a_montrer = None;
        (haut != vue.haut).then_some(haut)
    }

    /// Vrai s'il faut défiler pour que l'élément de ce rang se voie tout entier (celui du champ de
    /// renommage, que la liaison y ramène, R151) ; jamais dans une vue plus basse que lui, où il ne
    /// tiendrait pas.
    pub fn a_ramener(&self, rang: usize) -> bool {
        let grille = self.grille();
        self.hauteur >= grille.place(rang).hauteur
            && grille.ramener(rang, self.haut, self.hauteur) != self.haut
    }

    /// Un bouton de la souris est tenu sur cette cellule, ou sur aucune.
    pub fn tenir(&mut self, emplacement: Option<usize>) {
        (self.modele.donnees.borrow_mut().reserve).tenir(emplacement);
        self.survoler();
    }

    /// Le pointeur a bougé dans la vue, y est entré ou l'a quittée.
    pub fn pointeur_bouge(&mut self, pointeur: &PointeurUi) {
        self.pointeur = pointeur.dedans.then_some((pointeur.x, pointeur.y));
        self.survoler();
    }

    /// Le voile passe à l'élément qui est sous le pointeur, et son infobulle avec lui.
    pub(super) fn survoler(&mut self) {
        let changees: Vec<usize> = {
            let mut d = self.modele.donnees.borrow_mut();
            let survole = self.sous_le_pointeur(&d);
            let rangs = d.survol.passer(survole, true);
            (rangs.into_iter())
                .filter_map(|rang| d.reserve.emplacement(rang))
                .collect()
        };
        for i in changees {
            self.modele.notify.row_changed(i);
        }
        self.dire_le_survol();
    }

    /// Dit à Slint quel élément est survolé, pour son infobulle, sauf si un bouton est tenu. Dans les
    /// Détails, où le nom a sa colonne, seulement un résultat de « Partout », dont le chemin s'abrège, un élément
    /// étiqueté, dont la couleur s'y nomme, et un élément comparé en profondeur.
    pub(super) fn dire_le_survol(&mut self) {
        let survole = {
            let d = self.modele.donnees.borrow();
            let source = d.source.borrow();
            let rang = d.survol.rang().filter(|_| d.reserve.tenu().is_none());
            rang.and_then(|rang| {
                let entree = source.entrees().get(rang)?;
                let a_dire = Path::new(&entree.nom).is_absolute()
                    || d.etiquettes.contains_key(&entree.nom)
                    || !d.differences.de(&entree.nom).phrase().is_empty();
                if self.vue.genre == GenreVue::Details && !a_dire {
                    return None;
                }
                Some((rang, d.infobulle(rang)?))
            })
        };
        if survole == self.survol_dit {
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            poser_le_survol(&ui, self.cote, survole.as_ref());
        }
        self.survol_dit = survole;
    }

    /// L'élément sous le pointeur ; tant qu'un bouton est tenu, celui où il l'est.
    fn sous_le_pointeur(&self, d: &Donnees) -> Option<usize> {
        if self.sans_survol {
            return None;
        }
        if let Some(tenu) = d.reserve.tenu() {
            return d.reserve.rang(tenu);
        }
        let (x, y) = (self.pointeur).filter(|(_, y)| (0.0..self.hauteur).contains(y))?;
        d.grille.rang_au_point(x, y + self.haut)
    }

    /// La hauteur de la vue.
    pub fn hauteur(&self) -> f32 {
        self.hauteur
    }

    /// Les éléments visibles, et avec leurs marges : 20 lignes en Détails, une demi-vue ailleurs (R803).
    pub(super) fn plage_large(&self, d: &Donnees) -> (Range<usize>, Range<usize>) {
        let vue = d.grille.visibles(self.haut, self.hauteur);
        let large = if self.vue.genre == GenreVue::Details {
            vue.start.saturating_sub(MARGE)..(vue.end + MARGE).min(d.grille.nombre())
        } else {
            let marge = self.hauteur / 2.0;
            let debut = (self.haut - marge).max(0.0);
            let fin = self.haut + self.hauteur + marge;
            d.grille.visibles(debut, fin - debut)
        };
        (vue, large)
    }

    /// Le défilement de la vue, que l'onglet retient avec elle.
    fn poser_le_haut(&mut self, haut: f32) {
        self.haut = haut;
        let d = self.modele.donnees.borrow();
        let retenu = &mut d.source.borrow_mut().defilement;
        retenu.haut = haut;
        if self.mesuree {
            retenu.forme = Some(self.forme());
            retenu.hauteur = self.hauteur;
        }
    }

    /// Ce que la vue demande à sa grille.
    fn forme(&self) -> Forme {
        match self.vue.genre {
            GenreVue::Details => Forme::details(self.largeur),
            GenreVue::Miniatures => Forme::miniatures(self.largeur, self.vue.mini),
            GenreVue::Compacte => Forme::compacte(self.largeur),
            GenreVue::Fiches => Forme::fiches(self.largeur),
            GenreVue::Jeux => Forme::jeux(self.largeur),
        }
    }

    /// La taille de la vue et l'échelle de son écran ; vrai si les éléments ont changé de place, et leurs
    /// cellules à refaire. Sans largeur (un panneau caché), ils la gardent.
    fn mesurer(&mut self, vue: &VueUi) -> bool {
        self.hauteur = vue.hauteur;
        self.mesuree |= vue.largeur > 0.0;
        let largeur = if vue.largeur > 0.0 {
            vue.largeur
        } else {
            self.largeur
        };
        let change = (largeur, vue.echelle) != (self.largeur, self.echelle);
        if change {
            self.largeur = largeur;
            self.echelle = vue.echelle;
            self.replacer();
        }
        change
    }

    /// Recalcule la place des éléments et des en-têtes de leurs groupes, et le format de leurs images ;
    /// pose la hauteur du tout, la largeur d'un élément et le côté des images s'ils changent.
    fn replacer(&self) {
        let (hauteur, largeur) = {
            let mut d = self.modele.donnees.borrow_mut();
            d.format = Format::de(self.vue, self.largeur, self.echelle);
            let grille = {
                let source = d.source.borrow();
                let groupes = groupes(source.entrees(), &self.tri);
                let grille = Grille::nouvelle(self.forme(), source.entrees().len(), &groupes);
                // Un groupe peut en remplacer un autre à la même place.
                self.poser_les_entetes(&grille, &groupes);
                grille
            };
            if *d.grille == grille {
                return;
            }
            d.grille = Rc::new(grille);
            (d.grille.hauteur(), d.grille.place(0).largeur)
        };
        let cote_image = cote_de_l_image(self.largeur, self.vue.mini);
        if let Some(ui) = self.ui.upgrade() {
            modifier_la_vue(&ui, self.cote, |vue| {
                vue.hauteur_contenu = hauteur;
                vue.largeur_d_un_element = largeur;
                vue.cote_image = cote_image;
            });
        }
    }

    /// Les cellules passent aux éléments qui se voient, et le survol à celui sous le pointeur ; avec
    /// `toutes`, celles qui gardent leur élément se refont aussi. Chacune ne se refait qu'une fois.
    fn suivre(&mut self, toutes: bool) {
        let (avant, changees, apres) = {
            let mut donnees = self.modele.donnees.borrow_mut();
            let survole = self.sous_le_pointeur(&donnees);
            let d = &mut *donnees;
            let avant = d.reserve.taille();
            let plage = d.grille.visibles(self.haut, self.hauteur);
            let mut changees = d.reserve.suivre(plage);
            for rang in d.survol.passer(survole, false) {
                changees.extend(d.reserve.emplacement(rang));
            }
            if toutes {
                changees = (0..avant).collect();
            }
            changees.retain(|&i| i < avant);
            changees.sort_unstable();
            changees.dedup();
            (avant, changees, d.reserve.taille())
        };
        if apres > avant {
            self.modele.notify.row_added(avant, apres - avant);
        }
        for i in changees {
            self.modele.notify.row_changed(i);
        }
        self.dire_le_survol();
    }
}
