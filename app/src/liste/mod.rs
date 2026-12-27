//! La liste d'un panneau : ce que Slint en montre (le modèle des cellules, `modele.rs`), quelle
//! cellule montre quel élément (`reserve.rs`), leur place et le défilement (`place.rs`), les calculs
//! qui ne touchent ni à Slint ni au disque (`calcul.rs`), et ici les images, comptes et types
//! que rapportent les ouvriers pour les lignes qui se voient ; ce qui leur est demandé est dans
//! `demandes.rs`, ce que chaque vue veut de ses images dans `vignettes.rs`, et laquelle montre un élément
//! dans `images.rs`. Les miniatures d'un téléphone viennent de lui (`ailleurs.rs`).
//!
//! Le modèle lit les entrées dans le contenu de l'onglet montré, sans les recopier ; une ligne ne se
//! construit que pour une cellule, c'est-à-dire quand elle se voit.

mod ailleurs;
mod attentes;
mod calcul;
mod carte_jeu;
mod demandes;
mod en_face;
mod entetes;
mod etiquettes;
mod image_glissee;
mod images;
mod largeurs;
mod memoire;
mod modele;
mod place;
mod rectangle;
mod repere;
mod reserve;
mod survol;
mod vignettes;
mod vue;

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use recif_core::disposition::Cote;
use recif_core::entree::Entree;
use recif_core::famille::{famille_de, picto_de, pictos_des_familles};
use recif_core::tri::Tri;
use recif_core::vues::{GenreVue, Vue};
use recif_sys::glisser::ImageDuGlisser;
use recif_sys::images::ServiceImages;
use recif_sys::liste::compter_elements;
use recif_sys::types::nom_de_type_windows;
use recif_ui::{Balise, EnteteUi, FenetrePrincipale, Pictos, PictosFins};
use slint::{ComponentHandle, ModelNotify, ModelRc, Timer, VecModel};

use crate::ailleurs::vignettes::{Rendue, Vignettes};
use crate::contenu::Contenu;
use crate::ouvriers::{Retour, Travaux};
use crate::pixels::{ImagePrete, Pixels, preparer};

pub use calcul::{appliquer, est_nom_court, genre_image, message};
pub use en_face::Differences;
pub use etiquettes::{EtiquetteDuChoix, Etiquettes};
pub use modele::{famille_filtree, famille_ui};
pub use vue::{genre_de, modifier_la_vue, vue_de, vue_ui};

use ailleurs::VignettesDAilleurs;
use calcul::{cle_du_compte, extension};
use demandes::Demandes;
use image_glissee::{Couleurs, Signe, dessiner};
use memoire::SURCOUT;
use modele::{Donnees, ModeleListe};
use repere::Repere;

/// La taille de vue supposée tant que Slint ne l'a pas annoncée.
const LARGEUR_PAR_DEFAUT: f32 = 1920.0;
const HAUTEUR_PAR_DEFAUT: f32 = 1080.0;
/// Les fils qui calculent les images, comptent les dossiers, lisent les noms des types.
const FILS_IMAGES: usize = 3;
const FILS_COMPTES: usize = 2;
const FILS_TYPES: usize = 1;

/// Un dossier de la liste à compter.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DemandeCompte {
    cle: u64,
    chemin: PathBuf,
    voir_caches: bool,
}

/// Ce que les ouvriers de la liste rapportent à sa fenêtre.
#[derive(Debug)]
pub enum ReponseListe {
    Image(ImagePrete),
    /// Le nombre d'éléments d'un dossier de la liste (`None` : illisible).
    Compte {
        demande: DemandeCompte,
        compte: Option<u64>,
    },
    /// Le nom que Windows donne au type d'une extension (`None` : il n'en donne pas).
    Type {
        extension: String,
        nom: Option<String>,
    },
    /// La taille des miniatures ne bouge plus : leurs images se demandent. Vient de la liste elle-même.
    TailleStable,
    /// Un téléphone ne défile plus : ses miniatures se demandent. Vient aussi de la liste.
    DefilementFini,
    /// Il n'est plus joint, et les miniatures de cette génération ne viendront pas.
    VignettesPerdues(u64),
}

/// La liste d'un panneau : son modèle, la place de ses éléments dans la vue, et les demandes
/// d'images, de comptes et de types pour les lignes qui se voient.
pub struct Liste {
    ui: slint::Weak<FenetrePrincipale>,
    cote: Cote,
    modele: Rc<ModeleListe>,
    images: ServiceImages,
    comptes: Travaux<DemandeCompte>,
    types: Travaux<String>,
    demandes: Demandes,
    d_ailleurs: VignettesDAilleurs,
    /// Par où ses ouvriers et son minuteur rapportent.
    poste: Retour<ReponseListe>,
    /// Armé tant que la taille des miniatures change (voir [`Liste::attendre_la_taille`]).
    tir: Timer,
    /// La vue qui se dessine, et la taille de ses miniatures.
    vue: Vue,
    /// Comment ses éléments se rangent, et les en-têtes des groupes.
    tri: Tri,
    entetes: Rc<VecModel<EnteteUi>>,
    /// La vue : son défilement et sa taille, en pixels logiques.
    haut: f32,
    largeur: f32,
    hauteur: f32,
    /// L'échelle de son écran.
    echelle: f32,
    /// Slint a annoncé la largeur : d'ici là, la place des éléments est supposée.
    mesuree: bool,
    /// Ce qui est resté en place au dernier changement de vue ou de largeur.
    repere: Option<Repere>,
    /// Le pointeur, dans la vue ; `None` ailleurs.
    pointeur: Option<(f32, f32)>,
    /// Le pointeur n'y survole rien (voir [`Liste::laisser_survoler`]).
    sans_survol: bool,
    /// L'élément à montrer, tant que la vue n'a pas été dessinée depuis.
    a_montrer: Option<usize>,
    /// L'élément survolé, tel que Slint l'a (`Panneaux.survol-1`) ; `None` : aucun.
    survol_dit: Option<(usize, String)>,
}

impl Liste {
    /// La liste du panneau `cote` de la fenêtre `ui` ; ses ouvriers rapportent par `poste`.
    pub fn nouvelle(ui: &FenetrePrincipale, cote: Cote, poste: Retour<ReponseListe>) -> Self {
        let (pictos, fins) = (ui.global::<Pictos>(), ui.global::<PictosFins>());
        let pictos = pictos_des_familles()
            .iter()
            .map(|&nom| (nom, pictos.invoke_de(nom.into())))
            .collect();
        let fins = pictos_des_familles()
            .iter()
            .map(|&nom| (nom, fins.invoke_de(nom.into())))
            .collect();
        let modele = Rc::new(ModeleListe {
            donnees: RefCell::new(Donnees::new(pictos, fins)),
            notify: ModelNotify::default(),
        });
        let entetes = Rc::new(VecModel::default());
        modifier_la_vue(ui, cote, |vue| {
            vue.cellules = ModelRc::from(modele.clone());
            vue.entetes = ModelRc::from(entetes.clone());
            vue.hauteur_contenu = 0.0;
        });
        let images = {
            let poste = poste.clone();
            preparer(Arc::new(move |prete| poste(ReponseListe::Image(prete))))
        };
        let comptes = {
            let poste = poste.clone();
            Travaux::lancer(
                "recif-comptes",
                FILS_COMPTES,
                move |demande: DemandeCompte| {
                    let compte = compter_elements(&demande.chemin, demande.voir_caches).ok();
                    poste(ReponseListe::Compte { demande, compte });
                },
            )
        };
        let d_ailleurs: Retour<Rendue> = {
            let poste = poste.clone();
            Arc::new(move |rendue| {
                poste(match rendue {
                    Rendue::Image(prete) => ReponseListe::Image(prete),
                    Rendue::Perdues(generation) => ReponseListe::VignettesPerdues(generation),
                });
            })
        };
        let types = {
            let poste = poste.clone();
            Travaux::lancer("recif-types", FILS_TYPES, move |extension: String| {
                let nom = nom_de_type_windows(&extension);
                poste(ReponseListe::Type { extension, nom });
            })
        };
        Self {
            ui: ui.as_weak(),
            cote,
            modele,
            images: ServiceImages::nouveau(FILS_IMAGES, images),
            comptes,
            types,
            demandes: Demandes::default(),
            d_ailleurs: VignettesDAilleurs::nouvelles(Vignettes::nouvelles(d_ailleurs)),
            poste,
            tir: Timer::default(),
            vue: Vue::default(),
            tri: Tri::default(),
            entetes,
            haut: 0.0,
            largeur: LARGEUR_PAR_DEFAUT,
            hauteur: HAUTEUR_PAR_DEFAUT,
            echelle: ui.window().scale_factor(),
            mesuree: false,
            repere: None,
            pointeur: None,
            sans_survol: false,
            a_montrer: None,
            survol_dit: None,
        }
    }

    /// Toutes les fenêtres sont cachées depuis 5 minutes (conception, 6.9) : les images,
    /// comptes et types gardés sont oubliés, avec les demandes pas encore faites. Les ouvriers
    /// finissent celle en cours, puis attendent. Tout se redemande quand les lignes se revoient.
    /// Les entrées du dossier, la sélection et le défilement restent : ils sont à l'onglet.
    pub fn vider(&mut self) {
        self.tir.stop();
        self.arreter_les_vignettes_d_ailleurs();
        self.oublier_les_demandes();
        self.comptes.remplacer(Vec::new());
        self.types.remplacer(Vec::new());
        self.modele.donnees.borrow_mut().vider();
    }

    /// Refait les lignes visibles, sans rien redemander : l'état coupé des fichiers a changé.
    pub fn redessiner(&self) {
        self.rafraichir(|_, _, _| true);
    }

    /// Le type de l'élément `nom`, tel que sa colonne l'écrit : celui de la table, sinon celui
    /// de Windows (vide tant qu'il est lu).
    pub fn type_de(&self, nom: &OsStr, est_dossier: bool) -> String {
        self.modele.donnees.borrow().type_de(nom, est_dossier)
    }

    /// Ce qui suit la souris quand `nombre` éléments glissent, l'icône que montre la ligne de `rang`,
    /// à l'échelle de l'écran de `ui`. Rien ne se lit : une vignette pas encore arrivée laisse son pictogramme. Sans
    /// ligne, le pictogramme du fichier `sinon` : sans image du tout, Windows montrerait un carré blanc.
    pub fn image_du_glisser(
        &self,
        ui: &FenetrePrincipale,
        rang: Option<usize>,
        sinon: &Path,
        nombre: usize,
    ) -> Option<ImageDuGlisser> {
        let donnees = self.modele.donnees.borrow();
        let source = donnees.source.borrow();
        let entree = rang.and_then(|rang| source.entrees().get(rang));
        let balise = ui.global::<Balise>();
        let picto = |nom: &str, est_dossier| {
            let famille = famille_ui(famille_de(nom, est_dossier));
            Signe::Picto(picto_de(nom, est_dossier), balise.invoke_couleur(famille))
        };
        let image = entree.and_then(|entree| donnees.image_de(&source, entree));
        let signe = match (image, entree) {
            (Some(image), _) => Signe::Image(image.clone()),
            (None, Some(entree)) => picto(&entree.nom_affiche(), entree.est_dossier),
            (None, None) => {
                let nom = sinon.file_name().unwrap_or(sinon.as_os_str());
                picto(&nom.to_string_lossy(), false)
            }
        };
        let echelle = ui.window().scale_factor();
        dessiner(&signe, nombre, echelle, &Couleurs::de(&balise))
    }

    /// Une réponse d'ouvrier : l'image, le compte ou le type arrivé, et seules les lignes qu'il
    /// touche se refont. Une image arrivée pour une ligne sortie de la vue est gardée quand
    /// même : sa clé désigne le fichier, elle resservira.
    pub fn recevoir(&mut self, reponse: ReponseListe) {
        match reponse {
            ReponseListe::Image(r) => {
                self.demandes.en_attente.remove(&r.cle);
                self.noter_une_miniature();
                let poids = r.pixels.as_ref().map_or(0, Pixels::poids) + SURCOUT;
                let image = r.pixels.as_ref().map(Pixels::image);
                {
                    let mut d = self.modele.donnees.borrow_mut();
                    let gardees = if d.images.debordera(poids) {
                        let (_, large) = self.plage_large(&d);
                        d.images_a_garder(large)
                    } else {
                        HashSet::new()
                    };
                    d.ranger_l_image(r.cle, image, poids, &gardees);
                }
                self.rafraichir(|d, source, e| d.est_une_image_de(source, e, r.cle));
                // Un jeu en a peut-être une autre.
                if r.pixels.is_none() && self.vue.genre == GenreVue::Jeux && self.a_demande() {
                    self.demander();
                }
            }
            ReponseListe::Compte { demande, compte } => {
                self.comptes.recu(&demande);
                {
                    let mut d = self.modele.donnees.borrow_mut();
                    let (_, large) = self.plage_large(&d);
                    let gardes = d.comptes_a_garder(large);
                    (d.comptes).ranger(demande.cle, compte, SURCOUT, |c| gardes.contains(&c));
                }
                self.rafraichir(|d, _, e| {
                    e.est_dossier && cle_du_compte(d.empreinte, e) == demande.cle
                });
            }
            ReponseListe::Type {
                extension: ext,
                nom,
            } => {
                self.types.recu(&ext);
                self.modele
                    .donnees
                    .borrow_mut()
                    .types
                    .insert(ext.clone(), nom);
                self.rafraichir(|_, _, e| {
                    !e.est_dossier && extension(e.nom_seul()).as_ref() == Some(&ext)
                });
            }
            ReponseListe::TailleStable => self.demander(),
            ReponseListe::DefilementFini => self.demander_les_vignettes_d_ailleurs(),
            ReponseListe::VignettesPerdues(generation) => {
                self.perdre_les_vignettes_d_ailleurs(generation);
            }
        }
    }

    /// Refait les cellules dont `touchee` désigne l'élément ; les autres lignes se construiront à leur
    /// arrivée dans la vue.
    fn rafraichir(&self, touchee: impl Fn(&Donnees, &Contenu, &Entree) -> bool) {
        let a_refaire: Vec<usize> = {
            let d = self.modele.donnees.borrow();
            let source = d.source.borrow();
            let entrees = source.entrees();
            let montree = |i: &usize| {
                let entree = d.reserve.rang(*i).and_then(|rang| entrees.get(rang));
                entree.is_some_and(|e| touchee(&d, &source, e))
            };
            (0..d.reserve.taille()).filter(montree).collect()
        };
        for i in a_refaire {
            self.modele.notify.row_changed(i);
        }
    }
}
