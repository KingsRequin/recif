//! Ce que l'opération fait savoir : son avancée, puis son bilan.

use std::ffi::OsStr;
use std::io;
use std::path::PathBuf;

use recif_core::annulation::Faite;
use recif_core::citation::citer;
use recif_core::distant::BilanDistant;

use super::{BilanDArchive, Empreinte};

/// Ce que l'opération fait savoir à son rappel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Avancee {
    /// Où en est l'opération : les unités de travail de Windows (`UpdateProgress`), ou à défaut
    /// le nombre d'éléments demandés déjà faits. Seul le rapport `fait / total` compte.
    Progression { fait: u32, total: u32 },
    /// L'opération est finie : toujours le dernier message.
    Fin(Box<Bilan>),
}

/// Le bilan d'une opération finie.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bilan {
    /// Ce qui a été réellement fait et peut se défaire ; jamais un effacement définitif.
    pub faite: Option<Faite>,
    /// L'opération a été arrêtée (par Récif ou par « Annuler » dans la fenêtre de Windows) ;
    /// un échec n'est pas un arrêt.
    pub annulee: bool,
    /// Un message par élément qui a échoué.
    pub erreurs: Vec<String>,
    /// Ce qui est apparu (copies, déplacés, créés, renommés, restaurés), pour le choisir à son
    /// arrivée.
    pub crees: Vec<PathBuf>,
    /// Ce qu'une mise à la corbeille a effacé pour de bon (Windows ne pouvait pas l'y mettre) :
    /// ce n'est pas dans `faite`, donc pas proposé à Ctrl+Z.
    pub effaces: Vec<PathBuf>,
    /// Les sources d'une copie ou d'un déplacement qui n'existaient plus à leur mise en file
    /// (une source de glisser qui a repris ses fichiers) ; chacune a aussi son erreur.
    pub disparues: Vec<PathBuf>,
    /// Où un élément est arrivé sur un autre sans qu'on sache s'il l'a remplacé : même date, même
    /// taille, un lien ou un élément illisible.
    pub douteux: Vec<PathBuf>,
    /// Les fichiers qu'un « Remplacer » arrêté ou raté a fait disparaître : Windows écrase l'ancien
    /// avant d'écrire le nouveau, puis retire ce qu'il a écrit.
    pub perdus: Vec<PathBuf>,
    /// Après un arrêt ou une fin incomplète, les éléments demandés qui sont encore, en entier ou en
    /// partie, là d'où ils devaient partir (voir [`super::departs`]) : un dossier compte même si
    /// `faite` le dit arrivé, car entre deux volumes Windows l'annonce avant son contenu. De même pour
    /// chaque élément que `faite` dit déplacé depuis un dossier fondu dans un autre.
    pub restes: Vec<PathBuf>,
    /// Les dossiers qui n'ont pas fini de partir, chacun `(départ, arrivée)` : au départ, c'est encore eux, et non celui qu'un
    /// autre programme y aurait mis depuis. `faite` les dit déplacés, ou ils se fondaient dans un dossier que Récif avait refait.
    pub en_deux: Vec<(PathBuf, PathBuf)>,
    /// D'un renommage en lot, les éléments restés entre leurs deux noms, chacun `(origine, chemin actuel)` : ni
    /// l'un ni l'autre n'a pu leur être donné. Ils ne sont ni dans `faite`, ni dans `restes`.
    pub provisoires: Vec<(PathBuf, PathBuf)>,
    /// Les chemins dont un élément est parti, déplacé ou effacé, et où il y a de nouveau quelque chose : un autre y est
    /// venu pendant l'opération, même si tout a réussi (voir `trace::repris`).
    pub repris: Vec<PathBuf>,
    /// Les dossiers, au fond d'un élément demandé, où un autre s'est fondu : à part de `crees`, ils ne se choisissent pas.
    pub fusions: Vec<PathBuf>,
    /// Au moins un élément, même au fond d'un dossier, a vraiment quitté l'endroit d'où il partait
    /// (déplacement, mise à la corbeille, restauration) : l'opération a avancé, même si elle n'a fini
    /// aucun des éléments demandés.
    pub avance: bool,
    /// Combien d'éléments ont été laissés de côté sans erreur (« Ignorer » dans une boîte de
    /// Windows), même au fond d'un dossier copié ou déplacé.
    pub sautes: usize,
    /// Combien d'éléments à déplacer étaient déjà dans le dossier visé : ils y restent, sans erreur.
    pub deja_la: usize,
    /// Combien d'éléments demandés ont fini sans que Windows en dise rien, ou dits effacés et encore
    /// là : on ne sait pas s'ils sont faits.
    pub tus: usize,
    /// Combien de liens vers un dossier (symboliques ou jonctions), au fond d'un dossier copié, n'y sont que des dossiers
    /// vides : Windows ne copie ni le lien, ni sa cible.
    pub liens_non_copies: usize,
    /// De même au fond d'un dossier déplacé vers un autre disque, d'où le lien est parti. Sa cible est intacte.
    pub liens_perdus: usize,
    /// Ce qu'une restauration a ramené est sur un volume sans corbeille : la défaire l'effacerait pour de bon.
    pub sans_retour: bool,
    /// Rien n'a été tenté : une cible n'est plus l'élément qu'on attendait (`Options::temoins`).
    pub autre_element: bool,
    /// Ce qu'un Ctrl+Z a laissé en place, parce que cela a changé depuis (`Options::empreintes`).
    pub modifies: Vec<PathBuf>,
    /// Ce qui est apparu, tel que l'opération l'a laissé, pour `Options::empreintes` le jour où elle se défait ; `None` : on n'a
    /// pas pu le savoir.
    pub empreintes: Vec<(PathBuf, Option<Empreinte>)>,
    /// Ce qu'une archive a de plus à dire.
    pub archive: Option<BilanDArchive>,
    /// Ce qu'une demande distante a de plus à dire.
    pub distant: Option<BilanDistant>,
}

/// Vrai si `erreur` dit « dossier non vide » (`ERROR_DIR_NOT_EMPTY`) : le cas normal d'un
/// dossier recréé où un élément est arrivé.
pub(super) fn dossier_non_vide(erreur: &io::Error) -> bool {
    const ERROR_DIR_NOT_EMPTY: i32 = 145;
    erreur.raw_os_error() == Some(ERROR_DIR_NOT_EMPTY)
}

/// L'erreur d'un dossier, dit `dossier`, qui `contient` (ou « contient encore ») `nom`, que Windows change.
pub(super) fn nom_change_contenu(dossier: &str, contient: &str, nom: &OsStr) -> String {
    format!(
        "{} {contient} {}, que Windows ne sait pas nommer",
        citer(dossier),
        citer(&nom.to_string_lossy())
    )
}

/// Ce que le bilan dit d'une panique du moteur.
pub(super) fn erreur_interne(message: &str) -> String {
    format!("Erreur interne de Récif, l'opération est arrêtée : {message}")
}
