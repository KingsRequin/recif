//! L'aperçu d'une fenêtre, côté liaison : le sujet tiré de la sélection de l'onglet montré
//! (R262), le type que la liste en connaît, les réponses de ses lectures, notées au journal
//! (R289, `apercu/reponses.rs`), et le panneau qui le montre, avec les gestes sur l'image (R266),
//! les pages d'un PDF et le tir d'un GIF animé (R267). Sa place et sa visibilité sont dans
//! `apercu/place.rs`, la vue en grand dans `en_grand.rs`, les liens suivis dans `apercu/lien.rs`, le choix
//! dans le texte dans `apercu/choix.rs`,
//! la vidéo dans `apercu/video.rs`, Office dans `apercu/office.rs`, un modèle 3D dans
//! `apercu/modele3d.rs`, ce que l'aperçu lâche avant une opération dans `apercu/lacher.rs`, un élément distant dans
//! `apercu/ailleurs.rs`.

use std::path::Path;

use recif_core::apercu::place::PlaceApercu;
use recif_core::apercu::{Sujet, plusieurs_a_jour, sujet_de};
use recif_core::etiquettes::Couleur;
use recif_ui::{ApercuUi, FenetrePrincipale, Rect};
use slint::ComponentHandle;

use super::ailleurs::terminal::{chez_un_serveur, refus_du_terminal};
use super::reglages::assistant_de;
use super::{Liaison, agir};
use crate::actions::Action;
use crate::apercu::choix::ChoixDuTexte;
use crate::apercu::enfants::Enfants;
use crate::apercu::modele::{self, Barre, Cadrage, Feuilles, Son, Vue};
use crate::apercu::mosaique::{self, Mosaique};
use crate::apercu::{Tir, Visibilite, horloge, texte};
use crate::liste::EtiquetteDuChoix;

mod ailleurs;
mod choix;
mod lacher;
mod lien;
mod modele3d;
mod office;
mod place;
mod reponses;
mod video;

use ailleurs::DAilleurs;
pub(crate) use lacher::{lacher_avant, reprendre_apres};
use lien::LienSuivi;
pub use video::finir;

/// D'où vient le sujet montré : l'onglet, les versions de sa liste et de ses fiches, et la révision de son choix.
/// Le sujet ne se recalcule que si l'un d'eux a changé (R262, R307), et un résumé de plusieurs
/// dont seule la liste a changé ne recompte pas ses familles (R315) : après Ctrl+A sur 10 000
/// éléments, ni un message de la barre ni une salve ne reparcourent la liste.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SourceDuSujet {
    onglet: u64,
    version: u64,
    fiches: u64,
    choix: u64,
}

/// Le panneau d'aperçu de la fenêtre.
pub(super) struct PanneauApercu {
    /// D'où vient le sujet montré (`None` avant le premier).
    source: Option<SourceDuSujet>,
    /// Ouvert par la bascule ou Alt+P (R264).
    ouvert: bool,
    /// La taille de la fenêtre, en pixels logiques, dès qu'elle est connue ; et la place que
    /// l'aperçu en tire (R263), cachée d'ici là.
    taille: Option<(f32, f32)>,
    place: PlaceApercu,
    /// La fenêtre n'est ni réduite ni cachée (R296).
    fenetre_visible: bool,
    /// Ce que le panneau montre, le cadrage de son image, les pages de son PDF, sa mosaïque et son
    /// onde : chacun ne se repose que s'il a changé.
    montree: Option<Vue>,
    cadrage: Option<Cadrage>,
    feuilles: Feuilles,
    mosaique: Mosaique,
    son: Son,
    /// Ce qui est choisi dans le texte montré (R294).
    choix: ChoixDuTexte,
    /// La barre de la vidéo ou du son, qui change dix fois par seconde.
    barre: Option<Barre>,
    /// Les fenêtres où la vidéo et les documents se dessinent, la zone du média, et si quelque
    /// chose passe devant lui.
    enfants: Enfants,
    zone: Rect,
    recouvert: bool,
    /// La fenêtre avait le clavier quand Excel, qui le prend, a été demandé.
    clavier_a_garder: bool,
    /// Ce que des opérations attendent qu'il lâche (R477).
    attendus: Vec<lacher::Attendu>,
    /// Le tir qui fait avancer l'animation montrée (R267) ou montre le pictogramme d'une image en
    /// retard (R400), ou donne son heure à la vidéo, armé seulement tant qu'il en faut un.
    tir: Tir,
    /// Le lien, ou le raccourci, cliqué dont un ouvrier cherche la cible ; un autre clic le
    /// remplace.
    lien: Option<LienSuivi>,
    /// Un clic simple attend de savoir s'il est sur un lien.
    lien_clique: bool,
    /// Ce qui se lit d'un élément distant.
    ailleurs: DAilleurs,
}

impl PanneauApercu {
    pub(super) fn nouveau(ouvert: bool) -> Self {
        Self {
            source: None,
            ouvert,
            taille: None,
            place: PlaceApercu::Cachee,
            fenetre_visible: true,
            montree: None,
            cadrage: None,
            feuilles: Feuilles::default(),
            mosaique: Mosaique::default(),
            son: Son::default(),
            choix: ChoixDuTexte::default(),
            barre: None,
            enfants: Enfants::default(),
            zone: Rect::default(),
            recouvert: false,
            clavier_a_garder: false,
            attendus: Vec::new(),
            tir: Tir::default(),
            lien: None,
            lien_clique: false,
            ailleurs: DAilleurs::default(),
        }
    }

    /// La taille de la fenêtre, en pixels logiques, dès qu'elle est connue.
    pub(super) fn taille(&self) -> Option<(f32, f32)> {
        self.taille
    }

    /// Ouvert par la bascule, qu'il ait la place de se montrer ou non.
    pub(super) fn est_ouvert(&self) -> bool {
        self.ouvert
    }

    /// Vrai tant que la cible d'un lien cliqué se cherche.
    pub(super) fn cherche_un_lien(&self) -> bool {
        self.lien.is_some() || self.lien_clique
    }

    /// Vrai tant que le contenu d'un élément distant est en route.
    pub(super) fn attend_un_hote(&self) -> bool {
        self.ailleurs.attend()
    }

    /// Le lien dont la cible se cherche n'aura pas de suite.
    pub(super) fn oublier_le_lien(&mut self) {
        self.lien = None;
        self.lien_clique = false;
    }

    pub(super) fn fenetre_visible(&self) -> bool {
        self.fenetre_visible
    }

    /// Vu s'il est ouvert et à sa place, ou en grand, dans une fenêtre qui se voit (R296).
    pub(super) fn visibilite(&self, en_grand: bool) -> Visibilite {
        if !self.fenetre_visible {
            Visibilite::FenetreCachee
        } else if en_grand || (self.ouvert && self.place != PlaceApercu::Cachee) {
            Visibilite::Vu
        } else {
            Visibilite::Ferme
        }
    }
}

/// Les rappels du panneau d'aperçu de `ui`, pour la fenêtre `numero`.
pub(super) fn brancher_l_apercu(ui: &FenetrePrincipale, numero: u64) {
    let apercu = ui.global::<ApercuUi>();
    apercu.on_basculer(move || agir(numero, Liaison::basculer_apercu));
    apercu.on_voir(move || agir(numero, Liaison::demander_l_element_distant));
    apercu.on_ouvrir(move || agir(numero, |liaison| liaison.action(Action::Ouvrir)));
    apercu.on_ouvrir_l_assistant(move |assistant| {
        let action = Action::d_un_assistant(assistant_de(assistant));
        agir(numero, move |liaison| liaison.action(action));
    });
    apercu.on_aller_a_la_cible(move || agir(numero, Liaison::aller_a_la_cible));
    apercu.on_zone_media(move |zone| {
        agir(numero, move |liaison| liaison.poser_la_zone_du_media(zone));
    });
    apercu.on_molette(move |crans, en_largeur, x, y| {
        agir(numero, move |liaison| {
            if liaison.defiler_le_document(crans, en_largeur, x, y) {
                return;
            }
            liaison.apercu.molette(crans, (x, y));
            liaison.peindre_l_apercu();
        });
    });
    apercu.on_glisser_image(move |dx, dy| {
        agir(numero, move |liaison| {
            liaison.apercu.glisser((dx, dy));
            liaison.peindre_l_apercu();
        });
    });
    apercu.on_defiler_pages(move |pas| {
        agir(numero, move |liaison| {
            liaison.apercu.defiler_les_pages(pas);
            liaison.peindre_l_apercu();
        });
    });
    apercu.on_remettre_image(move || {
        agir(numero, |liaison| {
            liaison.apercu.remettre();
            liaison.peindre_l_apercu();
        });
    });
    choix::brancher_le_choix(ui, numero);
    modele3d::brancher_le_modele(ui, numero);
    video::brancher_la_lecture(ui, numero);
    ui.on_etendue_changee(move || agir(numero, Liaison::suivre_l_etendue));
}

impl Liaison {
    /// Donne à l'aperçu le sujet de la sélection de l'onglet montré, s'il a pu changer. L'élément d'une page
    /// se lit quand son disque le dit présent : la liste change alors de version.
    pub(super) fn montrer_apercu(&mut self) {
        let onglet = self.nav.numero_onglet();
        let panneau = self.nav.panneau();
        let change = (self.apercu).suivre_les_conteneurs(panneau.docker().is_some());
        let (sujet, jeu) = {
            let contenu = panneau.contenu();
            let source = SourceDuSujet {
                onglet,
                version: contenu.version(),
                fiches: contenu.version_des_fiches(),
                choix: contenu.selection.revision(),
            };
            let avant = self.panneau_apercu.source.replace(source);
            if avant == Some(source) && !change {
                return;
            }
            let meme_choix = avant.is_some_and(|a| a.onglet == onglet && a.choix == source.choix);
            let (entrees, choix) = (contenu.entrees(), &contenu.selection);
            // Un élément distant n'a pas de chemin à lire (`Element::ailleurs`) : sa base ne sert à rien.
            let base = panneau.base_des_noms().unwrap_or(Path::new(""));
            let sujet = match &self.apercu.etat().sujet {
                Sujet::Plusieurs(ancien) if meme_choix => {
                    Sujet::Plusieurs(plusieurs_a_jour(base, entrees, choix, ancien))
                }
                _ => sujet_de(base, entrees, choix),
            };
            let jeu = contenu.images_du_jeu(&sujet);
            (contenu.sujet_a_montrer(sujet), jeu)
        };
        let sujet = self.suivre_l_element_distant(sujet);
        let type_lisible = self.type_du_sujet(&sujet);
        self.apercu.montrer(sujet, jeu, &type_lisible);
        self.apercu.mener_a(self.panneau_apercu.ailleurs.cible());
        self.apercu.etiqueter(self.etiquette_du_sujet());
        self.suivre_la_vue_en_grand();
        self.peindre_l_apercu();
    }

    /// La liste a appris le nom d'un type (Windows l'a donné) : la ligne Type de l'aperçu le
    /// prend, sans relire (R308).
    pub(super) fn retyper_l_apercu(&mut self) {
        let type_lisible = self.type_du_sujet(&self.apercu.etat().sujet);
        self.apercu.retyper(&type_lisible);
        self.peindre_l_apercu();
    }

    /// Les étiquettes de la liste ont pu changer : la ligne de celle du sujet les suit, sans relire.
    pub(super) fn etiqueter_l_apercu(&mut self) {
        let etiquette = self.etiquette_du_sujet();
        if etiquette != self.apercu.etat().etiquette {
            self.apercu.etiqueter(etiquette);
            self.peindre_l_apercu();
        }
    }

    /// L'étiquette que la liste montre du seul élément choisi.
    fn etiquette_du_sujet(&self) -> Option<Couleur> {
        let contenu = self.nav.panneau().contenu();
        let vue = self.vue(self.nav.actif())?;
        if contenu.selection.bilan().0 != 1 {
            return None;
        }
        match vue.liste.etiquette_du_choix(&contenu.selection) {
            EtiquetteDuChoix::Commune(couleur) => couleur,
            EtiquetteDuChoix::Melange => None,
        }
    }

    /// Pose dans le panneau ce que l'aperçu montre et le cadrage de son image, s'ils ont
    /// changé. Une animation y prend l'image que donne l'horloge de l'aperçu (R297), une image de
    /// Windows en retard son pictogramme (R400), une lecture qui dure le dit (R820), et le tir est
    /// réarmé pour la suite, ou arrêté : sans rien à faire venir, rien ne tourne (R296). La vidéo et
    /// le document reçoivent leurs ordres, et leur fenêtre enfant sa place.
    pub(super) fn peindre_l_apercu(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            self.apercu.teindre(modele3d::teintes_du_modele(&ui));
        }
        let maintenant = horloge::maintenant();
        let animation = self.apercu.avancer_animation(maintenant);
        let illustrations = self.apercu.avancer_les_illustrations(maintenant);
        let lecture = self.apercu.avancer_la_lecture(maintenant);
        let video = self.conduire_la_lecture(maintenant);
        let document = self.conduire_les_documents(maintenant);
        let delais = [animation, illustrations, lecture, video, document];
        let delai = delais.into_iter().flatten().min();
        let numero = self.numero;
        self.panneau_apercu
            .tir
            .armer(delai, move || agir(numero, Liaison::peindre_l_apercu));
        let mut vue = modele::vue(self.apercu.etat());
        if vue.est_dossier {
            // Un élément distant ne dit pas chez quel hôte il est.
            vue.refus = refus_du_terminal(self.nav.panneau());
            vue.chez_un_serveur = chez_un_serveur(self.nav.panneau());
        }
        self.panneau_apercu.ailleurs.completer(&mut vue);
        let cadrage = modele::cadrage(self.apercu.etat());
        let ui = self.ui.upgrade();
        if self.panneau_apercu.montree.as_ref() != Some(&vue) {
            let avant = self.panneau_apercu.montree.replace(vue.clone());
            if let Some(ui) = &ui {
                // Les lignes ne se reposent que pour un autre texte : des infos qui changent les
                // laissent, et leur défilement avec.
                if avant.as_ref().is_none_or(|avant| avant.texte != vue.texte) {
                    let relu = avant.is_some_and(|avant| avant.sujet == vue.sujet);
                    self.changer_le_texte(vue.texte.as_ref(), relu);
                    texte::montrer(ui, vue.texte.as_ref());
                }
                modele::montrer(ui, &vue);
            }
        }
        if self.panneau_apercu.cadrage.as_ref() != Some(&cadrage) {
            if let Some(ui) = &ui {
                modele::poser_le_cadrage(ui, &cadrage);
            }
            self.panneau_apercu.cadrage = Some(cadrage);
        }
        let feuilles = modele::feuilles(self.apercu.etat());
        if self.panneau_apercu.feuilles != feuilles {
            if let Some(ui) = &ui {
                modele::poser_les_feuilles(ui, &feuilles);
            }
            self.panneau_apercu.feuilles = feuilles;
        }
        let mosaique = mosaique::mosaique(self.apercu.etat());
        if self.panneau_apercu.mosaique != mosaique {
            if let Some(ui) = &ui {
                mosaique::poser(ui, &mosaique);
            }
            self.panneau_apercu.mosaique = mosaique;
        }
        let son = modele::son(self.apercu.etat());
        if self.panneau_apercu.son != son {
            if let Some(ui) = &ui {
                modele::poser_le_son(ui, &son);
            }
            self.panneau_apercu.son = son;
        }
        self.peindre_la_barre();
        self.poser_l_enfant();
        self.poser_le_document();
        // Une animation arrêtée a peut-être fini de lâcher son fichier.
        self.verifier_les_attendus();
    }

    /// Le type d'un élément seul, tel que la colonne de la liste l'écrit (vide tant que
    /// Windows ne l'a pas donné).
    fn type_du_sujet(&self, sujet: &Sujet) -> String {
        match sujet {
            Sujet::Fichier { element, .. }
            | Sujet::Dossier(element)
            | Sujet::Absent { element, .. } => {
                self.vue(self.nav.actif()).map_or_else(String::new, |vue| {
                    vue.liste.type_de(&element.nom, element.est_dossier)
                })
            }
            Sujet::Rien | Sujet::Plusieurs(_) => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ferme_ou_sans_fenetre_ne_se_confondent_pas() {
        let mut panneau = PanneauApercu::nouveau(true);
        assert_eq!(panneau.visibilite(false), Visibilite::Ferme, "sans place");
        assert_eq!(panneau.visibilite(true), Visibilite::Vu);
        panneau.place = PlaceApercu::Droite(300.0);
        assert_eq!(panneau.visibilite(false), Visibilite::Vu);
        panneau.ouvert = false;
        assert_eq!(panneau.visibilite(false), Visibilite::Ferme);
        panneau.fenetre_visible = false;
        for en_grand in [false, true] {
            assert_eq!(panneau.visibilite(en_grand), Visibilite::FenetreCachee);
        }
    }
}
