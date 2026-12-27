//! Ce qui va et vient entre le pilote de l'aperçu et ses ouvriers : la demande, ce qu'elle a lu et
//! la réponse.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;

use recif_apercu::Echec;
use recif_apercu::archives::ListeArchive;
use recif_apercu::dossier::FicheDossier;
use recif_apercu::modele3d::Maillage;
use recif_apercu::pdf::PdfOuvert;
use recif_apercu::programme::{FicheProgramme, Raccourci};
use recif_apercu::proprietes::Film;
use recif_apercu::texte::{MarkdownLu, TexteLu};
use recif_core::apercu::cadrage::{CadreDeLecture, Region};
use recif_core::apercu::{Genre, Info, Jeton};
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::animation::Suite;
use super::modele3d::Vue3d;
use super::son::{Pics, SonLu};

/// L'échelle de l'écran (pixels physiques par pixel logique) d'une demande : ses bits, pour
/// qu'elle se compare et se hache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Echelle(u32);

impl Echelle {
    pub const fn new(echelle: f32) -> Self {
        Self(echelle.to_bits())
    }

    pub fn valeur(self) -> f32 {
        f32::from_bits(self.0)
    }
}

/// Ce qu'une lecture a rendu et que les suivantes reprennent, porté par leurs demandes : le même,
/// c'est la même adresse (R299).
#[derive(Debug)]
pub struct Partage<T>(Arc<T>);

impl<T> Partage<T> {
    pub fn new(valeur: T) -> Self {
        Self(Arc::new(valeur))
    }
}

#[cfg(test)]
impl<T> Partage<T> {
    /// De quoi constater qu'il est rendu.
    pub fn temoin(&self) -> std::sync::Weak<T> {
        Arc::downgrade(&self.0)
    }
}

impl<T> Clone for Partage<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Deref for Partage<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> PartialEq for Partage<T> {
    fn eq(&self, autre: &Self) -> bool {
        Arc::ptr_eq(&self.0, &autre.0)
    }
}

impl<T> Eq for Partage<T> {}

impl<T> Hash for Partage<T> {
    fn hash<H: Hasher>(&self, etat: &mut H) {
        Arc::as_ptr(&self.0).hash(etat);
    }
}

/// Ce que lit une demande.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Quoi {
    /// Le contenu d'un fichier, pour un média de `cadre` pixels physiques à l'échelle
    /// `echelle` : une image s'y ajuste, une petite à `echelle` pixels par pixel réel.
    Contenu {
        cadre: CadreDeLecture,
        echelle: Echelle,
    },
    /// Les enfants directs d'un dossier et ses premières images.
    Parcours,
    /// Le même, avec la taille de son arbre (R395).
    Taille,
    /// La forme d'onde du son montré, décodé en entier.
    Onde,
    /// Au zoom, la partie visible de l'image montrée (`region`, en pixels réels), décodée à
    /// `sortie` pixels physiques.
    Region { region: Region, sortie: (u32, u32) },
    /// La page `numero` (depuis 0) du PDF montré, rendue à `taille` pixels physiques.
    Page {
        document: Partage<PdfOuvert>,
        numero: u32,
        taille: (u32, u32),
    },
    /// Une image du modèle 3D montré, dessinée depuis son maillage.
    Vue3d(Vue3d),
}

/// Les sortes de demandes : une réponse n'est montrée que si sa demande est encore la dernière
/// voulue de sa sorte (R298).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sorte {
    Contenu,
    /// La taille d'un dossier, qui suit ses enfants.
    Taille,
    /// L'onde d'un son, qui suit ses étiquettes.
    Onde,
    /// Ce que l'on regarde du contenu : la région d'une image zoomée.
    Vue,
    /// Une page d'un PDF, par son numéro.
    Page(u32),
    /// L'angle d'un modèle 3D.
    Angle,
}

impl Quoi {
    /// Vrai si la demande porte sur un dossier.
    pub fn vise_un_dossier(&self) -> bool {
        matches!(self, Quoi::Parcours | Quoi::Taille)
    }

    pub fn sorte(&self) -> Sorte {
        match self {
            Quoi::Contenu { .. } | Quoi::Parcours => Sorte::Contenu,
            Quoi::Taille => Sorte::Taille,
            Quoi::Onde => Sorte::Onde,
            Quoi::Region { .. } => Sorte::Vue,
            Quoi::Page { numero, .. } => Sorte::Page(*numero),
            Quoi::Vue3d(_) => Sorte::Angle,
        }
    }

    /// Faux pour une image d'un modèle, dont le fichier est déjà lâché.
    pub fn lit_le_fichier(&self) -> bool {
        !matches!(self, Quoi::Vue3d(_))
    }
}

/// Une lecture à faire sur un ouvrier.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DemandeApercu {
    /// La génération du sujet : la réponse d'un sujet quitté est jetée.
    pub generation: u64,
    /// Combien de fois le sujet a été relu parce qu'il a changé sur le disque (R314) : 0 pour
    /// sa première lecture.
    pub revision: u64,
    pub chemin: PathBuf,
    /// Venu d'un hôte distant.
    pub d_ailleurs: bool,
    /// Le genre du fichier ; `Autre` pour un dossier, que dit son `Quoi`.
    pub genre: Genre,
    pub quoi: Quoi,
    /// Les éléments cachés d'un dossier comptent, comme dans la liste.
    pub voir_caches: bool,
}

/// Ce qu'une lecture rend à montrer. Chaque tâche de lecteur ajoute sa variante. Les pixels
/// sont en RGBA prémultiplié, faits sur l'ouvrier : le fil de l'interface n'en fait qu'une
/// `slint::Image`, sans copie.
pub enum Lu {
    /// Rien de plus que la fiche : le nom, le pictogramme et les infos.
    Rien,
    /// Une image, décodée à `decodee` pixels pour le cadre demandé ; `taille_reelle`, ses
    /// pixels réels, telle qu'on la voit (orientation EXIF appliquée) ; `voulue`, la taille que
    /// le cadre lui donne, au-dessus de `decodee` pour un dessin que ses calques ont fait
    /// réduire (R379).
    Image {
        image: SharedPixelBuffer<Rgba8Pixel>,
        taille_reelle: (u32, u32),
        voulue: (u32, u32),
        decodee: (u32, u32),
    },
    /// À la place d'une image trop lourde pour l'aperçu (R342), sa vignette de Windows, faite
    /// pour le cadre `cadre` : elle s'y ajuste, sans zoom.
    Vignette {
        image: SharedPixelBuffer<Rgba8Pixel>,
        cadre: (u32, u32),
    },
    /// La région `region` de l'image montrée, décodée pour le zoom.
    Region {
        image: SharedPixelBuffer<Rgba8Pixel>,
        region: Region,
    },
    /// Un GIF animé (R267) : ses images composées, réduites au cadre demandé, et le délai de
    /// chacune ; `taille_reelle`, sa toile ; `voulue`, la taille que le cadre leur donne,
    /// au-dessus de la leur quand elles se réduisent pour tenir d'avance en mémoire ; `complete`
    /// faux quand seule la première peut se montrer ; `suite`, d'où viennent les autres quand il ne
    /// garde que la première (trop lourd pour toutes). Il commence à l'heure de sa réception et ne
    /// se zoome pas.
    Animation {
        images: Vec<SharedPixelBuffer<Rgba8Pixel>>,
        delais_ms: Vec<u32>,
        taille_reelle: (u32, u32),
        voulue: (u32, u32),
        complete: bool,
        suite: Option<Suite>,
    },
    /// Un texte ou du code (R269), partagé avec le modèle de ses lignes.
    Texte(Arc<TexteLu>),
    /// Un Markdown (R272), partagé avec le modèle de ses blocs.
    Markdown(Arc<MarkdownLu>),
    /// La fiche d'un dossier (R283).
    Dossier(FicheDossier),
    /// La fiche d'un programme (R285) ; aucune sans `VERSIONINFO`.
    Programme(Option<FicheProgramme>),
    /// Où mène un raccourci.
    Raccourci(Raccourci),
    /// La liste d'une archive (R281), partagée avec le modèle de ses lignes.
    Archive(Arc<ListeArchive>),
    /// Un PDF ouvert (R280), qui rendra ses pages.
    Pdf(Partage<PdfOuvert>),
    /// Une page du PDF montré, à la taille demandée.
    Page(SharedPixelBuffer<Rgba8Pixel>),
    /// Un modèle 3D (R287), dont chaque angle se dessine sans relire le fichier.
    Modele(Partage<Maillage>),
    /// Une image du modèle montré, à la taille du cadre demandé.
    Vue3d(SharedPixelBuffer<Rgba8Pixel>),
    /// Une vidéo (R278), telle que Windows la connaît : son lecteur est ailleurs (`video.rs`).
    Video(Film),
    /// Un document Office (R279), que son gestionnaire montrera (`office.rs`) ; `d_internet`, Windows l'a
    /// marqué comme venu d'Internet.
    Office { d_internet: bool },
    /// Un son (R273), sans son onde.
    Son(SonLu),
    /// L'onde du son montré : ses pics, de 0 à 255.
    Onde(Pics),
    /// L'échantillon d'une police (R282), un masque dessiné à la largeur du cadre demandé, à
    /// l'échelle `echelle` : l'interface le teinte, il ne se zoome pas.
    Police {
        masque: SharedPixelBuffer<Rgba8Pixel>,
        echelle: f32,
    },
}

/// Les pixels ne s'écrivent pas : leur taille seule ; ni les lignes : leur nombre.
impl fmt::Debug for Lu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Lu::Rien => write!(f, "Rien"),
            Lu::Image {
                taille_reelle,
                decodee,
                ..
            } => write!(
                f,
                "Image({} × {} décodée en {} × {})",
                taille_reelle.0, taille_reelle.1, decodee.0, decodee.1
            ),
            Lu::Vignette { image, .. } => {
                write!(f, "Vignette({} × {})", image.width(), image.height())
            }
            Lu::Region { image, region } => write!(
                f,
                "Region({region:?} en {} × {})",
                image.width(),
                image.height()
            ),
            Lu::Animation {
                images,
                taille_reelle,
                complete,
                suite,
                ..
            } => {
                let (l, h) = images.first().map_or((0, 0), |i| (i.width(), i.height()));
                let partielle = match (complete, suite) {
                    (false, _) => ", première seule",
                    (true, Some(_)) => ", la suite au fil de l'eau",
                    (true, None) => "",
                };
                write!(
                    f,
                    "Animation({} × {}, {} images en {l} × {h}{partielle})",
                    taille_reelle.0,
                    taille_reelle.1,
                    images.len()
                )
            }
            Lu::Texte(lu) => write!(
                f,
                "Texte({} lignes, {:?}, {:?}, {:?})",
                lu.lignes.len(),
                lu.coupe,
                lu.encodage,
                lu.langage
            ),
            Lu::Markdown(lu) => {
                write!(f, "Markdown({} blocs, {:?})", lu.blocs.len(), lu.coupe)
            }
            Lu::Dossier(fiche) => write!(f, "{fiche:?}"),
            Lu::Programme(fiche) => write!(f, "{fiche:?}"),
            Lu::Raccourci(raccourci) => write!(f, "{raccourci:?}"),
            Lu::Archive(liste) => write!(
                f,
                "Archive({}, {} éléments sur {:?})",
                liste.format,
                liste.entrees.len(),
                liste.total
            ),
            Lu::Pdf(document) => write!(f, "Pdf({document:?})"),
            Lu::Page(image) => write!(f, "Page({} × {})", image.width(), image.height()),
            Lu::Modele(maillage) => write!(f, "{maillage:?}"),
            Lu::Vue3d(image) => write!(f, "Vue3d({} × {})", image.width(), image.height()),
            Lu::Video(film) => write!(f, "Video({film:?})"),
            Lu::Office { d_internet: true } => write!(f, "Office(venu d'Internet)"),
            Lu::Office { d_internet: false } => write!(f, "Office"),
            Lu::Son(son) => write!(f, "{son:?}"),
            Lu::Onde(pics) => write!(f, "Onde({} colonnes)", pics.len()),
            Lu::Police { masque, echelle } => write!(
                f,
                "Police({} × {} à {echelle})",
                masque.width(),
                masque.height()
            ),
        }
    }
}

/// Ce qu'un ouvrier rapporte d'une lecture.
#[derive(Debug)]
pub struct ReponseApercu {
    pub demande: DemandeApercu,
    pub lu: Result<Lu, Echec>,
    /// Les infos que la lecture ajoute à celles que la liste savait.
    pub infos: Vec<Info>,
    /// Le temps de la lecture, sur l'ouvrier.
    pub duree_ms: u32,
}

/// Un lecteur : celui des genres (`lecteurs::lire`), ou celui d'un test.
pub type Lire = Arc<dyn Fn(&DemandeApercu, &Jeton) -> (Result<Lu, Echec>, Vec<Info>) + Send + Sync>;
