//! Ce que l'hôte demande à la fenêtre, et ce qu'il lui remet.

use std::path::PathBuf;
use std::rc::Rc;

use recif_core::depot::{Defilement, EffetsDepot};
use recif_core::disposition::Cote;
use recif_core::distant::LieuDistant;
use recif_core::pages::IdPage;
use recif_sys::depot::DepotAsynchrone;
use recif_ui::CibleUi;

use crate::actions::chantier::{NomVoulu, Origine};
use crate::liaison::ailleurs::rapporter::Distants;
use crate::liaison::depot::decision::Pointeur;
use crate::liaison::depot::ordre::Rangement;
use crate::liaison::depot::zones::Visee;

/// Une fenêtre prête à recevoir un dépôt : sa boîte de confirmation n'était pas ouverte, ses
/// menus sont fermés, et son renommage en cours s'est validé (`renommage` : à lancer avant).
#[derive(Debug, PartialEq)]
#[cfg_attr(test, derive(Default))]
pub(in crate::liaison) struct Preparation {
    /// La fenêtre, et si le glissé est parti des fiches d'une de ses pages.
    pub origine: Origine,
    pub renommage: Option<NomVoulu>,
}

/// Un dépôt de fichiers que l'hôte remet à la fenêtre, fait après le retour de `Drop`.
pub(in crate::liaison::depot) struct Remise {
    pub sources: Vec<PathBuf>,
    pub dossier: PathBuf,
    /// L'effet du dépôt ; au bouton droit, celui que son menu met en gras.
    pub effet: EffetsDepot,
    /// Au bouton droit : les effets que son menu propose, et le point du dépôt (pixels
    /// physiques du client), où il s'ouvre.
    pub menu: Option<(Vec<EffetsDepot>, (i32, i32))>,
    /// La source attend la fin du dépôt pour lâcher ses fichiers.
    pub asynchrone: Option<DepotAsynchrone>,
    /// Le glissé vient d'un autre programme.
    pub d_ailleurs: bool,
}

/// Des fichiers de ce PC que l'hôte remet à la fenêtre pour un lieu distant.
pub(in crate::liaison::depot) struct Envoi {
    pub sources: Vec<PathBuf>,
    pub vers: LieuDistant,
    /// Voir [`Remise::asynchrone`].
    pub asynchrone: Option<DepotAsynchrone>,
    /// Voir [`Remise::d_ailleurs`].
    pub d_ailleurs: bool,
}

/// La fenêtre vue par l'hôte. La vraie (`reelle.rs`) la retrouve par son numéro ; les
/// essais ont la leur.
pub(in crate::liaison::depot) trait Fenetre {
    /// Ce que vise `p` pour les fichiers `sources` (aucun : d'autres données) ; `None` si la
    /// fenêtre n'est plus là ou travaille (elle n'est pas attendue).
    fn viser(&self, p: Pointeur, sources: &[PathBuf]) -> Option<Visee>;
    /// Pose l'aspect de la cible, par la boucle d'événements.
    fn poser_l_aspect(&self, aspect: CibleUi);
    /// Un pas de défilement de la liste de ce côté dans le sens `sens`. Faux si la fenêtre ou ce
    /// panneau n'existe plus : le défilement s'arrête.
    fn defiler(&self, cote: Cote, sens: Defilement) -> bool;
    /// Prépare le dépôt ; `None` s'il n'a pas lieu (la boîte de confirmation est ouverte, ou
    /// le nom saisi est refusé).
    fn preparer(&self) -> Option<Preparation>;
    /// Après le retour de `Drop` : le renommage validé, puis le dépôt au chantier, ou son menu
    /// au bouton droit.
    fn remettre(&self, preparation: Preparation, remise: Remise);
    /// Après le retour de `Drop` : le renommage validé, puis `distants` se copient dans `dossier`.
    fn rapporter(&self, preparation: Preparation, distants: Rc<Distants>, dossier: PathBuf);
    /// Après le retour de `Drop` : le renommage validé, puis cet envoi se prépare.
    fn envoyer(&self, preparation: Preparation, envoi: Envoi);
    /// Après le retour de `Drop` : le renommage validé, puis le nouvel ordre de la page.
    fn ranger(&self, preparation: Preparation, rangement: Rangement);
    /// Après le retour de `Drop` : le renommage validé, puis `sources` s'ajoutent à la page.
    fn ajouter(&self, preparation: Preparation, page: IdPage, sources: Vec<PathBuf>);
    /// Le dépôt n'a pas lieu : le renommage validé par son geste se fait quand même, et
    /// `avis` dit pourquoi.
    fn refuser(&self, preparation: Preparation, avis: &'static str);
}
