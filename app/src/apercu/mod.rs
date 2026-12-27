//! Le pilote de l'aperçu, sans interface : il suit le sujet que la liaison tire de la sélection
//! (R262), montre tout de suite ce que la liste en sait, et fait lire le reste par deux fils
//! « recif-apercu », les PDF par un troisième et leur processus (`files.rs`, `processus.rs`, R423),
//! la dernière demande d'abord (R260). Chaque sujet ouvre une génération :
//! les lectures d'avant voient leur jeton périmé et s'arrêtent, et leurs réponses sont jetées,
//! comme celles qu'une demande plus récente de la même sorte a remplacées (R298). Le même
//! élément qui change sur le disque garde sa génération et se relit, une lecture à la fois
//! (R307, R314). Tant que l'aperçu ne se voit pas, rien ne se lit (R296).
//!
//! Ce qui va et vient avec les ouvriers est dans `demandes.rs`, sa ligne au journal dans
//! `journal.rs`, les demandes voulues dans `voulues.rs`, l'aiguillage des lecteurs dans
//! `lecteurs.rs` (celui des images dans `image.rs`, des GIF animés dans `animation.rs`, des SVG
//! dans `vectoriel.rs`, des textes dans `texte.rs`, des dossiers dans `dossier.rs`, des
//! programmes et des raccourcis dans `programme.rs`, des archives dans `archive.rs`, des polices
//! dans `police.rs`, des PDF dans `pages.rs`, des modèles 3D et de leurs angles dans
//! `modele3d.rs`), les vignettes et les icônes de Windows dans `illustrations.rs`,
//! l'image d'un jeu dans `jeu.rs`, où mène un
//! lien dans `lien.rs`, le cadre du média et le zoom dans `cadrage.rs`, la vue en grand dans
//! `en_grand.rs`, ce qui est montré dans `etat.rs`, ce qu'en fait le panneau dans `modele.rs` et
//! `mosaique.rs`, l'horloge des animations dans `horloge.rs` (R297), la vidéo et la lecture dans
//! `video.rs`, un son dans `son.rs`, la fenêtre enfant qui la porte dans `enfants.rs` (R277), et
//! le lecteur, un autre processus, dans `mpv.rs` (R437) ; un document Office dans `office.rs`, et
//! son gestionnaire, sur un autre fil, dans `hotes.rs` (R279) ; ce qu'il lâche avant une
//! opération, dans `lacher.rs` (R477) ; une lecture qui dure, dans `lenteur.rs` (R820).

mod animation;
pub mod archive;
mod attentes;
mod cadrage;
pub mod choix;
mod demandes;
mod dossier;
mod en_grand;
pub mod enfants;
mod etat;
mod files;
pub mod horloge;
pub mod hotes;
mod illustrations;
mod image;
pub mod jeu;
mod journal;
mod lacher;
mod lecteurs;
pub mod lenteur;
pub mod lien;
pub mod modele;
pub mod modele3d;
pub mod mosaique;
pub mod mpv;
pub mod office;
mod pages;
mod police;
pub mod processus;
mod programme;
mod relecture;
pub mod son;
pub mod texte;
mod vectoriel;
mod video;
mod voulues;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use recif_apercu::modele3d::Teintes;
use recif_apercu::pdf::Atelier;
use recif_apercu::pdf::atelier::{ARGUMENT, Besoin};
use recif_core::apercu::cadrage::Vue;
use recif_core::apercu::{Genre, Info, Sujet, infos_de_plusieurs, infos_immediates};
use recif_core::etiquettes::Couleur;
use recif_sys::images::ServiceImages;

use crate::caches;
use crate::incidents::signaler;
use crate::ouvriers::{Retour, nouvelle_generation};
use crate::pixels::{ImagePrete, preparer};
use demandes::{Echelle, Sorte};
use files::Files;
use jeu::{ImagesDuJeu, JeuIllustre};
use modele3d::ModeleMontre;
use pages::PagesMontrees;
use relecture::identite;
use voulues::Voulues;

pub use animation::Tir;
pub use demandes::{DemandeApercu, Lire, Lu, Quoi, ReponseApercu};
pub use etat::{EtatApercu, RegionLue, Visibilite};
pub use lacher::touches_par;

/// Les fils qui demandent à Windows les vignettes et les icônes, pour la même raison : un partage
/// absent en tient un une vingtaine de secondes, et rien ne l'interrompt (R400).
const FILS_IMAGES: usize = 2;

/// L'aperçu d'une fenêtre.
pub struct Apercu {
    etat: EtatApercu,
    /// Le type de la colonne de la liste, donné avec le sujet.
    type_lisible: String,
    /// Les infos que la lecture du contenu a ajoutées.
    lues: Vec<Info>,
    /// La taille du dossier montré, une fois connue (R395).
    taille_du_dossier: Option<String>,
    /// Voir [`Apercu::mener_a`].
    cible: Option<String>,
    /// La génération du sujet, partagée avec les jetons des lectures (R260).
    courante: Arc<AtomicU64>,
    /// Combien de fois le sujet a été relu (R314).
    revision: u64,
    /// Le sujet a changé sur le disque pendant une lecture : une relecture partira à sa
    /// réponse (R314).
    a_relire: bool,
    voulues: Voulues,
    travaux: Files,
    /// Ce que Windows dessine pour l'aperçu (R397).
    images: ServiceImages,
    /// Voir [`Apercu::voir`].
    visibilite: Visibilite,
    /// Les opérations en cours pour lesquelles il a lâché ce qu'il lisait (R477).
    suspensions: Vec<lacher::Suspension>,
    /// Les couleurs où se dessine un modèle 3D, une fois l'interface connue.
    teintes: Option<Teintes>,
    /// Les ouvriers des GIF qu'on ne montre plus, ou plus en mouvement, tant qu'ils ne sont pas partis.
    partantes: Vec<animation::Partante>,
    ecran: animation::Ecran,
    /// Ce que lisait mpv, tant que son processus n'est pas parti.
    lecteur_en: Option<PathBuf>,
    /// Depuis quand le média attend de quoi montrer.
    attente: Option<lenteur::Attente>,
}

impl Apercu {
    /// L'aperçu, avec les lecteurs des genres ; ses ouvriers rapportent par `retour`, les images
    /// de Windows par `retour_images`.
    pub fn nouveau(retour: Retour<ReponseApercu>, retour_images: Retour<ImagePrete>) -> Self {
        let atelier = Arc::new(Atelier::nouveau(
            processus::lanceur(std::env::current_exe, &[ARGUMENT]),
            Box::new(|incident| signaler(incident)),
        ));
        Self::avec_lecteur(
            retour,
            lecteurs::tous(Arc::clone(&atelier)),
            ServiceImages::nouveau(FILS_IMAGES, preparer(retour_images)),
            atelier,
        )
    }

    /// L'aperçu, avec le lecteur `lire`, le service `images` et le processus des PDF dont il se
    /// sert (ceux d'un essai dans les tests).
    pub fn avec_lecteur(
        retour: Retour<ReponseApercu>,
        lire: Lire,
        images: ServiceImages,
        atelier: Arc<Atelier>,
    ) -> Self {
        let courante = Arc::new(AtomicU64::new(0));
        let travaux = Files::lancer(&courante, lire, atelier, retour);
        Self {
            etat: EtatApercu::default(),
            type_lisible: String::new(),
            lues: Vec::new(),
            taille_du_dossier: None,
            cible: None,
            courante,
            revision: 0,
            a_relire: false,
            voulues: Voulues::default(),
            travaux,
            images,
            visibilite: Visibilite::Vu,
            suspensions: Vec::new(),
            teintes: None,
            partantes: Vec::new(),
            ecran: animation::Ecran::default(),
            lecteur_en: None,
            attente: None,
        }
    }

    /// L'aperçu se voit ou non. Tant qu'il ne se voit pas, aucune lecture ne part ; en se cachant,
    /// il change de génération (les lectures en cours s'arrêtent), oublie ce qu'il montrait et ses
    /// demandes voulues ; une image garde son zoom, un PDF sa page. Revenu, il lit son sujet, même
    /// inchangé (`montrer` sort tôt pour un même sujet). La même visibilité deux fois de suite ne
    /// fait rien : un changement de place qui le garde visible ne relance rien (R296).
    pub fn voir(&mut self, visibilite: Visibilite) {
        let avant = self.est_visible();
        self.visibilite = visibilite;
        if self.est_visible() == avant {
            // Fermé, il a pu perdre sa fenêtre aussi.
            self.suivre_les_pdf();
            return;
        }
        self.suivre_les_illustrations();
        if self.est_visible() {
            self.suivre_les_pdf();
            self.demander();
            return;
        }
        self.courante
            .store(nouvelle_generation(), Ordering::Release);
        self.suivre_les_pdf();
        self.revision = 0;
        self.a_relire = false;
        self.poser_le_contenu(None);
        self.etat.region = None;
        self.etat.defilement = None;
        self.etat.pages.lacher();
        self.etat.modele.lacher();
        self.etat.onde = None;
        self.lues.clear();
        self.taille_du_dossier = None;
        self.refaire_les_infos();
        self.voulues.oublier();
        self.travaux.remplacer(Vec::new());
    }

    fn est_visible(&self) -> bool {
        self.visibilite == Visibilite::Vu
    }

    /// L'onglet montre des conteneurs, ou non. Vrai si cela change.
    pub fn suivre_les_conteneurs(&mut self, sans_apercu: bool) -> bool {
        std::mem::replace(&mut self.etat.sans_apercu, sans_apercu) != sans_apercu
    }

    /// Montre `sujet`, dont `type_lisible` est le type dans la colonne de la liste, et, s'il est un jeu, ses images :
    /// - le même sujet ne relance rien ; seuls son type ([`Apercu::retyper`]) et ses images ont pu changer ;
    /// - le même élément (chemin, dossier ou non, genre) dont la taille ou la date ont changé sur le disque refait
    ///   ses infos et se relit ; ce qui est montré reste, la génération aussi : rien n'est annulé (R307, R314) ;
    /// - des tailles de dossiers, qui arrivent après eux, ne refont que les infos ;
    /// - un autre sujet ouvre une génération (les lectures en cours sont annulées), montre
    ///   aussitôt les infos que la liste sait, en haut de leur défilement, remet l'image à
    ///   l'ajusté et remplace la demande.
    pub fn montrer(&mut self, sujet: Sujet, jeu: Option<ImagesDuJeu>, type_lisible: &str) {
        JeuIllustre::suivre(&mut self.etat.jeu, jeu);
        if sujet == self.etat.sujet {
            self.retyper(type_lisible);
            self.suivre_les_illustrations();
            return;
        }
        if sujet.ne_differe_que_de_tailles_de_dossiers(&self.etat.sujet) {
            self.etat.sujet = sujet;
            type_lisible.clone_into(&mut self.type_lisible);
            self.refaire_les_infos();
            self.suivre_la_taille_du_dossier();
            self.suivre_les_illustrations();
            return;
        }
        let meme_element = identite(&sujet).is_some_and(|i| identite(&self.etat.sujet) == Some(i));
        self.etat.sujet = sujet;
        type_lisible.clone_into(&mut self.type_lisible);
        if meme_element {
            self.refaire_les_infos();
            self.suivre_les_illustrations();
            self.relire();
            return;
        }
        self.courante
            .store(nouvelle_generation(), Ordering::Release);
        self.etat.numero_du_sujet = self.etat.numero_du_sujet.wrapping_add(1);
        self.revision = 0;
        self.a_relire = false;
        self.poser_le_contenu(None);
        self.etat.vue_image = Vue::default();
        self.etat.region = None;
        self.etat.defilement = None;
        self.etat.pages = PagesMontrees::default();
        self.etat.modele = ModeleMontre::default();
        self.etat.onde = None;
        self.etat.sans_image = false;
        self.lues.clear();
        self.taille_du_dossier = None;
        self.refaire_les_infos();
        self.suivre_les_illustrations();
        self.voulues.oublier();
        self.suivre_les_pdf();
        self.demander();
    }

    /// Le type du sujet montré, tel que la colonne de la liste l'écrit : il peut arriver après
    /// le sujet (Windows nomme le type d'une extension). La ligne Type le prend, sans relire
    /// (R308).
    pub fn retyper(&mut self, type_lisible: &str) {
        if type_lisible != self.type_lisible {
            type_lisible.clone_into(&mut self.type_lisible);
            self.refaire_les_infos();
        }
    }

    /// L'étiquette du sujet montré : elle arrive après lui, et change sans qu'il se relise.
    pub fn etiqueter(&mut self, etiquette: Option<Couleur>) {
        self.etat.etiquette = etiquette;
    }

    /// Où mène le lien montré, chez un hôte distant : la dernière ligne de ses infos.
    pub fn mener_a(&mut self, cible: Option<&str>) {
        if self.cible.as_deref() != cible {
            self.cible = cible.map(str::to_owned);
            self.refaire_les_infos();
        }
    }

    /// Une réponse d'ouvrier : vrai si elle est montrée ; faux si elle est jetée, périmée (un
    /// autre sujet a oublié sa demande) ou remplacée (sa demande n'est plus la dernière voulue
    /// de sa sorte, R298), et dans ces deux cas elle pourra être redemandée. Faux aussi pour
    /// une lecture en échec quand un bon contenu est montré (une relecture, R314, ou une image
    /// relue pour un autre cadre) : il reste, avec ses infos lues (un fichier en cours
    /// d'écriture, tronqué, ouvert sans partage ou incomplet), et les infos du disque continuent
    /// de suivre. Une relecture retenue pendant la lecture part maintenant (R314). Une région
    /// en échec laisse l'image telle quelle.
    pub fn recevoir(&mut self, reponse: ReponseApercu) -> bool {
        self.travaux.recu(&reponse.demande);
        if !self.voulues.est_voulue(&reponse.demande) {
            return false;
        }
        self.voulues.repondue(&reponse.demande);
        match reponse.demande.quoi.sorte() {
            Sorte::Contenu => self.recevoir_le_contenu(reponse),
            Sorte::Taille => self.recevoir_la_taille(reponse),
            Sorte::Onde => self.recevoir_l_onde(reponse),
            Sorte::Vue => self.recevoir_la_region(reponse),
            Sorte::Page(_) => self.recevoir_la_page(reponse),
            Sorte::Angle => {
                self.recevoir_la_vue_3d(reponse);
                true
            }
        }
    }

    fn recevoir_le_contenu(&mut self, reponse: ReponseApercu) -> bool {
        let garder = reponse.lu.is_err() && matches!(self.etat.lu, Some(Ok(_)));
        if !garder {
            self.lues = reponse.infos;
            self.refaire_les_infos();
            self.prendre_le_contenu(reponse.demande.revision, reponse.lu);
            self.suivre_le_dossier();
            self.suivre_le_son();
        }
        self.relire_si_retenu();
        // Un document gardé rend de nouveau ses pages, que la lecture suspendait.
        self.suivre_les_pages();
        !garder
    }

    pub fn etat(&self) -> &EtatApercu {
        &self.etat
    }

    /// Veut la lecture du sujet montré, et donne aux travaux ce qui reste à faire ; rien tant
    /// que l'aperçu ne se voit pas (R296).
    fn demander(&mut self) {
        if !self.est_visible() {
            return;
        }
        if let Some(demande) = self.demande_du_sujet() {
            self.voulues.vouloir(demande);
        }
        self.faire_lire();
    }

    /// La lecture que demande le sujet montré : le contenu d'un fichier, pour le cadre que son
    /// genre laisse au média (connu avant la lecture, R332), la fiche d'un dossier ; rien sans
    /// élément seul (le résumé de plusieurs se fait sans lecture, R284), pour un élément absent, ni
    /// pour une image tant que l'aperçu n'a pas de place.
    fn demande_du_sujet(&self) -> Option<DemandeApercu> {
        let quoi = match &self.etat.sujet {
            Sujet::Fichier { genre, .. } => {
                let cadre = self.etat.cadre_de_lecture();
                if image::depend_du_cadre(*genre) && (cadre.voulu.0 == 0 || cadre.voulu.1 == 0) {
                    return None;
                }
                Quoi::Contenu {
                    cadre,
                    echelle: Echelle::new(self.etat.echelle),
                }
            }
            Sujet::Dossier(_) => Quoi::Parcours,
            Sujet::Rien | Sujet::Plusieurs(_) | Sujet::Absent { .. } => return None,
        };
        self.demande(quoi)
    }

    /// La demande de `quoi` pour le sujet montré, à sa génération et à sa révision ; aucune
    /// sans élément seul.
    fn demande(&self, quoi: Quoi) -> Option<DemandeApercu> {
        let (element, genre) = match &self.etat.sujet {
            Sujet::Fichier { element, genre } => (element, self.etat.genre().unwrap_or(*genre)),
            Sujet::Dossier(element) => (element, Genre::Autre),
            Sujet::Rien | Sujet::Plusieurs(_) | Sujet::Absent { .. } => return None,
        };
        Some(DemandeApercu {
            generation: self.courante.load(Ordering::Relaxed),
            revision: self.revision,
            chemin: element.chemin.clone(),
            d_ailleurs: element.ailleurs.is_some(),
            genre,
            quoi,
            voir_caches: caches::montres(),
        })
    }

    /// Les infos montrées : celles lues d'abord (dessin A : les dimensions et la prise de vue
    /// d'une photo en tête), puis celles que la liste sait d'un élément seul. Ces dernières,
    /// connues tout de suite, restent ainsi à leur place, en bas, quand la lecture arrive.
    fn refaire_les_infos(&mut self) {
        let immediates = match &self.etat.sujet {
            Sujet::Fichier { element, .. }
            | Sujet::Dossier(element)
            | Sujet::Absent { element, .. } => infos_immediates(element, &self.type_lisible),
            Sujet::Plusieurs(plusieurs) => infos_de_plusieurs(plusieurs),
            Sujet::Rien => Vec::new(),
        };
        let cible = (self.cible.as_ref()).map(|cible| Info::chemin("Cible", cible.clone()));
        let infos = self.lues.iter().cloned().chain(immediates);
        self.etat.infos = infos.chain(cible).collect();
    }
}

impl Drop for Apercu {
    /// La fenêtre s'en va : les lectures en cours voient leur jeton périmé. Les fils finissent
    /// la leur, puis s'arrêtent avec les travaux ; le processus des PDF finit tout de suite.
    fn drop(&mut self) {
        self.courante
            .store(nouvelle_generation(), Ordering::Release);
        self.travaux.besoin(Besoin::Aucun);
    }
}

#[cfg(test)]
mod tests;
