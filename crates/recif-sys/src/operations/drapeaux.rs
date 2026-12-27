//! Ce que Récif demande à `IFileOperation` selon la sorte d'opération.

use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NO_UI, FOF_NOCONFIRMATION,
    FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION, FOF_SILENT, FOF_WANTNUKEWARNING, FOFX_ADDUNDORECORD,
    FOFX_NOCOPYHOOKS, FOFX_RECYCLEONDELETE, FOFX_SHOWELEVATIONPROMPT, SHELLSTATEA,
    SHGetSetSettings, SSF_NOCONFIRMRECYCLE,
};

use super::recolte::Sorte;
use super::{Demande, Options, essai_sans_fenetre};

/// Le réglage de Windows « Afficher la confirmation de suppression » (propriétés de la
/// corbeille), que l'explorateur suit avant une mise à la corbeille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmationCorbeille {
    /// Case cochée : Windows demande avant chaque mise à la corbeille.
    Demandee,
    /// Case décochée (le réglage d'origine de Windows) : aucune question, sauf avant d'effacer
    /// pour de bon ce qui ne peut pas aller à la corbeille.
    Omise,
}

impl ConfirmationCorbeille {
    /// Le réglage de l'utilisateur (`SHGetSetSettings`, `SSF_NOCONFIRMRECYCLE`). Lu sur le fil
    /// de l'opération, jamais sur celui de l'interface.
    pub fn de_windows() -> Self {
        let mut etat = SHELLSTATEA::default();
        // SAFETY: `etat` est une structure valide, que Windows remplit (lecture : `bset` faux).
        unsafe { SHGetSetSettings(Some(&mut etat), SSF_NOCONFIRMRECYCLE, false) };
        Self::depuis_l_etat(&etat)
    }

    /// Le réglage que dit `etat`. Une valeur absente du registre est complétée par Windows
    /// avec ses défauts ; un état que rien n'a rempli (champ à zéro) donne `Demandee` : dans le
    /// doute Windows demande, et la lecture reste muette, sans avis ni erreur (R250).
    pub(super) fn depuis_l_etat(etat: &SHELLSTATEA) -> Self {
        // `fNoConfirmRecycle` est le troisième bit du premier champ de bits de `SHELLSTATE`.
        if etat._bitfield1 & (1 << 2) != 0 {
            Self::Omise
        } else {
            Self::Demandee
        }
    }
}

/// Les drapeaux de l'opération pour `IFileOperation::SetOperationFlags`.
///
/// - Base : `FOFX_ADDUNDORECORD` (le Ctrl+Z de l'explorateur la connaît aussi, sauf une
///   restauration et un lot), `FOFX_SHOWELEVATIONPROMPT`, `FOF_NOCONFIRMMKDIR`, et `FOF_SILENT` : la
///   fenêtre de progression de Windows prenait le premier plan, et des touches s'y perdaient.
///   Récif montre la sienne ; les questions de Windows restent.
/// - Corbeille : `FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING`, et
///   `FOF_NOCONFIRMATION` si le réglage de Windows ne demande pas de confirmation, comme
///   l'explorateur : `FOF_WANTNUKEWARNING` garde la question avant d'effacer pour de bon ce
///   qui ne peut pas aller à la corbeille. `Options::corbeille_ou_rien` : jamais de confirmation, et le
///   puits refuse lui-même cet effacement ; la question reste un filet, si Windows annonce la corbeille
///   puis efface quand même.
/// - Supprimer : `FOF_NOCONFIRMATION` (Récif a déjà demandé), sans `FOF_ALLOWUNDO`.
/// - Copier, déplacer, renommer : `FOF_ALLOWUNDO` ; les conflits vont à la boîte de Windows.
///   Une copie dans le dossier d'origine n'en est pas un : Récif la nomme lui-même (`arrivees`).
/// - Créer : `FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION`.
/// - Un inverse prend les drapeaux de ce qu'il fait (corbeille, ou déplacement), sauf une
///   restauration : ni `FOF_ALLOWUNDO` ni `FOFX_ADDUNDORECORD`, car le Ctrl+Z de l'explorateur
///   remettrait le fichier `$R…` dans la corbeille sans sa fiche, invisible.
/// - Renommer en lot, et son inverse : ni l'un ni l'autre non plus. L'explorateur en déferait la dernière
///   opération seule, et rendrait des noms provisoires.
/// - `FOFX_NOCOPYHOOKS`, sauf `Options::avec_extensions` : les extensions de copie
///   (`Directory\shellex\CopyHookHandlers`) sont des objets d'appartement que le shell garde et appelle
///   depuis tous les fils ; deux opérations à la fois sur des dossiers y faisaient planter Récif (R934).
/// - `FOF_NO_CONNECTED_ELEMENTS`, toujours : Windows emporterait le dossier « page_files » avec « page.html », et l'inverse, sans
///   que Ctrl+Z le sache. L'explorateur, lui, les garde ensemble (R2146).
/// - Essais seulement (`Options::sans_fenetre`, compté sous `cfg(test)` ou `garde-essais`) :
///   `FOF_NO_UI | FOF_RENAMEONCOLLISION` (sans ce dernier pour `Options::remplacer`) à la place de
///   la base, et sans
///   `FOF_WANTNUKEWARNING`, qui ouvrirait une fenêtre.
pub fn drapeaux(
    demande: &Demande,
    options: &Options,
    confirmation: ConfirmationCorbeille,
) -> FILEOPERATION_FLAGS {
    let extensions = match options.avec_extensions {
        true => FILEOPERATION_FLAGS(0),
        false => FOFX_NOCOPYHOOKS,
    };
    let propres = drapeaux_de_la_sorte(Sorte::de(demande), options, confirmation);
    FOF_NO_CONNECTED_ELEMENTS | extensions | propres
}

fn drapeaux_de_la_sorte(
    sorte: Sorte,
    options: &Options,
    confirmation: ConfirmationCorbeille,
) -> FILEOPERATION_FLAGS {
    let propres = match sorte {
        Sorte::Corbeille => {
            let demande = confirmation == ConfirmationCorbeille::Demandee;
            let sans_question = match demande && !options.corbeille_ou_rien {
                true => FILEOPERATION_FLAGS(0),
                false => FOF_NOCONFIRMATION,
            };
            FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING | sans_question
        }
        Sorte::Suppression => FOF_NOCONFIRMATION,
        Sorte::Copie | Sorte::Deplacement | Sorte::Renommage => FOF_ALLOWUNDO,
        Sorte::Creation => FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION,
        Sorte::Restauration | Sorte::RenommageEnLot => FILEOPERATION_FLAGS(0),
    };
    if essai_sans_fenetre(options) {
        let conflit = match options.remplacer {
            true => FILEOPERATION_FLAGS(0),
            false => FOF_RENAMEONCOLLISION,
        };
        return FOF_NO_UI | conflit | FILEOPERATION_FLAGS(propres.0 & !FOF_WANTNUKEWARNING.0);
    }
    let pour_l_explorateur = match sorte {
        Sorte::Restauration | Sorte::RenommageEnLot => FILEOPERATION_FLAGS(0),
        _ => FOFX_ADDUNDORECORD,
    };
    FOFX_SHOWELEVATIONPROMPT | FOF_NOCONFIRMMKDIR | FOF_SILENT | pour_l_explorateur | propres
}
